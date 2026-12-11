//! What a source choice offers: the sources a portal request may pick from,
//! and the chooser request that describes them.
//!
//! Both the built-in picker and an external chooser start from the same
//! [`SourceChoice`] list, so what the portal can stream is decided in one
//! place. This file reads compositor state and runs on the compositor thread.

use smithay::output::Output;

use super::protocol::{
    App, CursorMode, OutputInfo, Remember, Request, Selection, SourceKind, VirtualDisplay,
    WindowInfo, PROTOCOL_VERSION, REQUEST_TYPE,
};
use super::PickerPrompt;
use crate::{
    capture::{output_capture_rect, output_capture_size},
    screencast::{
        restore::{MonitorIdentity, RestoreTarget},
        stream_rate::output_refresh_mhz,
        CastRegion, ScreencastSource, SourceChoice,
    },
    state::{output_heads::output_serial, Tide},
};

/// The portal's source type bits (`AvailableSourceTypes`).
pub(crate) const MONITOR: u32 = 1;
pub(crate) const WINDOW: u32 = 2;
pub(crate) const VIRTUAL: u32 = 4;

/// Lists everything the portal request allows, in the order the built-in
/// picker shows it. `ui_output` backs the virtual display, which mirrors it
/// until headless outputs exist.
pub(crate) fn build_choices(
    state: &Tide,
    source_types: u32,
    ui_output: &Output,
    ui_size: (i32, i32),
) -> Vec<SourceChoice> {
    let restore = state.config.screencast.restore;
    let remember = state.config.screencast.remember_default;
    let mut choices = Vec::new();
    if source_types & MONITOR != 0 {
        for output in state.space.outputs() {
            let Some(mode) = output.current_mode() else {
                continue;
            };
            choices.push(SourceChoice {
                source: ScreencastSource::Output(output.name()),
                source_type: MONITOR,
                width: mode.size.w.max(1) as u32,
                height: mode.size.h.max(1) as u32,
                refresh_mhz: output_refresh_mhz(output),
                label: format!(
                    "Monitor — {} ({}×{})",
                    output.name(),
                    mode.size.w,
                    mode.size.h
                ),
                identity: restore.then(|| monitor_identity(output)).flatten(),
                remember,
            });
        }
    }
    if source_types & WINDOW != 0 {
        for (surface, id) in &state.foreign_toplevel_numeric_ids {
            // The size the stream negotiates must be the buffer a
            // capture fills, popups and shadow margins included.
            let Some(snapshot) = state.screencast_window_snapshot(surface) else {
                continue;
            };
            let identity = restore
                .then(|| state.toplevel_identity(surface).0)
                .flatten()
                .and_then(|app_id| RestoreTarget::window(&app_id));
            choices.push(SourceChoice {
                source: ScreencastSource::Window(*id),
                source_type: WINDOW,
                width: snapshot.width,
                height: snapshot.height,
                refresh_mhz: snapshot.refresh_mhz,
                label: format!("Window — {}", crate::tab_strip::window_title(surface)),
                identity,
                remember,
            });
        }
    }
    if source_types & VIRTUAL != 0 {
        // A virtual source is intentionally isolated from the physical
        // source identity exposed to the requester. Until headless DRM
        // outputs are available, its backing content mirrors the current
        // output while still negotiating the portal's VIRTUAL type.
        choices.push(SourceChoice {
            source: ScreencastSource::Output(ui_output.name()),
            source_type: VIRTUAL,
            width: ui_size.0.max(1) as u32,
            height: ui_size.1.max(1) as u32,
            refresh_mhz: output_refresh_mhz(ui_output),
            label: format!("Virtual display — {}×{}", ui_size.0, ui_size.1),
            identity: restore.then_some(RestoreTarget::Virtual),
            remember,
        });
    }
    choices
}

fn monitor_identity(output: &Output) -> Option<RestoreTarget> {
    let physical = output.physical_properties();
    let serial = output_serial(output);
    MonitorIdentity::from_raw(
        &output.name(),
        &physical.make,
        &physical.model,
        serial.as_deref(),
    )
    .map(RestoreTarget::Monitor)
}

/// Describes `choices` to a chooser for the request `prompt` describes.
pub(crate) fn build_request(
    state: &Tide,
    source_types: u32,
    prompt: &PickerPrompt,
    choices: &[SourceChoice],
) -> Request {
    let pointer = state.pointer_output().map(|output| output.name());
    let focused = state.focused_output().map(|output| output.name());

    let mut outputs = Vec::new();
    let mut windows = Vec::new();
    let mut virtual_display = None;
    for choice in choices {
        match (&choice.source, choice.source_type) {
            (ScreencastSource::Output(name), MONITOR) => {
                if let Some(output) = state.space.outputs().find(|o| &o.name() == name) {
                    outputs.push(output_info(
                        output,
                        choice,
                        pointer.as_deref(),
                        focused.as_deref(),
                    ));
                }
            }
            (ScreencastSource::Output(_), VIRTUAL) => {
                virtual_display = Some(VirtualDisplay {
                    width: choice.width,
                    height: choice.height,
                });
            }
            (ScreencastSource::Window(id), WINDOW) => {
                windows.extend(window_info(state, *id, choice));
            }
            _ => {}
        }
    }
    windows.sort_by_key(|window: &WindowInfo| window.id);

    let preselect = [pointer, focused]
        .into_iter()
        .flatten()
        .find(|name| outputs.iter().any(|output| &output.name == name))
        .map(|output| Selection::Monitor { output })
        .or_else(|| {
            outputs.first().map(|output| Selection::Monitor {
                output: output.name.clone(),
            })
        });

    Request {
        version: PROTOCOL_VERSION,
        kind: REQUEST_TYPE.to_string(),
        app: App {
            app_id: prompt.app_id.clone(),
        },
        source_types: [
            (MONITOR, SourceKind::Monitor),
            (WINDOW, SourceKind::Window),
            (VIRTUAL, SourceKind::Virtual),
        ]
        .into_iter()
        .filter(|(bit, _)| source_types & bit != 0)
        .map(|(_, kind)| kind)
        .collect(),
        multiple: prompt.multiple,
        regions: super::offers_regions(state, source_types),
        cursor_modes: vec![
            CursorMode::Hidden,
            CursorMode::Embedded,
            CursorMode::Metadata,
        ],
        remember: Remember {
            supported: state.config.screencast.restore,
            default: state.config.screencast.remember_default,
        },
        preselect,
        timeout_ms: state.config.screencast.chooser_timeout_ms,
        outputs,
        windows,
        virtual_display,
    }
}

fn output_info(
    output: &Output,
    choice: &SourceChoice,
    pointer: Option<&str>,
    focused: Option<&str>,
) -> OutputInfo {
    let physical = output.physical_properties();
    let location = output.current_location();
    let name = output.name();
    OutputInfo {
        description: output.description(),
        make: physical.make,
        model: physical.model,
        width: choice.width,
        height: choice.height,
        refresh_mhz: choice.refresh_mhz,
        scale: output.current_scale().fractional_scale(),
        x: location.x,
        y: location.y,
        focused: focused == Some(name.as_str()),
        pointer: pointer == Some(name.as_str()),
        name,
    }
}

fn window_info(state: &Tide, id: u64, choice: &SourceChoice) -> Option<WindowInfo> {
    let surface = state
        .foreign_toplevel_numeric_ids
        .iter()
        .find_map(|(surface, candidate)| (*candidate == id).then_some(surface))?;
    let (app_id, _) = state.toplevel_identity(surface);
    Some(WindowInfo {
        id,
        app_id: app_id.filter(|app_id| !app_id.is_empty()),
        title: crate::tab_strip::window_title(surface),
        width: choice.width,
        height: choice.height,
        output: state
            .capture_output_for_screencast(surface)
            .map(|output| output.name()),
        workspace: state.spatial.workspaces.layout.workspace_of(surface),
        focused: state.focused_window_surface().as_ref() == Some(surface),
    })
}

/// The choices `selections` name, in order. `None` when any is no longer
/// available. Selections that end up as the same source (two regions that
/// clamp to one rectangle) are streamed once.
pub(crate) fn choices_for(
    state: &Tide,
    choices: &[SourceChoice],
    selections: &[Selection],
) -> Option<Vec<SourceChoice>> {
    let resolved: Vec<SourceChoice> = selections
        .iter()
        .map(|selection| match selection {
            Selection::Region {
                output,
                x,
                y,
                width,
                height,
            } => {
                let monitor = choice_for(
                    choices,
                    &Selection::Monitor {
                        output: output.clone(),
                    },
                )?;
                let region = CastRegion::new(
                    i64::from(*x),
                    i64::from(*y),
                    i64::from(*width),
                    i64::from(*height),
                )?;
                region_choice(state, monitor, region)
            }
            selection => choice_for(choices, selection).cloned(),
        })
        .collect::<Option<_>>()?;
    let mut unique: Vec<SourceChoice> = Vec::with_capacity(resolved.len());
    for choice in resolved {
        if !unique.iter().any(|kept| kept.source == choice.source) {
            unique.push(choice);
        }
    }
    Some(unique)
}

/// `region` of the monitor `monitor` offers, clamped to it, as a source
/// choice. Its stream is the region's size in the monitor's pixels. `None`
/// when the monitor is gone or the region is off it.
pub(crate) fn region_choice(
    state: &Tide,
    monitor: &SourceChoice,
    region: CastRegion,
) -> Option<SourceChoice> {
    let ScreencastSource::Output(name) = &monitor.source else {
        return None;
    };
    let output = state.output_by_name(name)?;
    let scale = output.current_scale().fractional_scale();
    let logical = output_capture_size(&output)?
        .to_f64()
        .to_logical(scale, smithay::utils::Transform::Normal)
        .to_i32_round();
    let region = region.clamp_to((logical.w, logical.h))?;
    let rect = output_capture_rect(&output, Some(region.rect()))?;
    Some(SourceChoice {
        source: ScreencastSource::Region {
            output: name.clone(),
            region,
        },
        source_type: MONITOR,
        width: u32::try_from(rect.size.w).ok()?,
        height: u32::try_from(rect.size.h).ok()?,
        refresh_mhz: monitor.refresh_mhz,
        label: format!("Region of {name} ({})", region.describe()),
        identity: match &monitor.identity {
            Some(RestoreTarget::Monitor(monitor)) => Some(RestoreTarget::Region {
                monitor: monitor.clone(),
                region,
            }),
            _ => None,
        },
        remember: monitor.remember,
    })
}

/// The choice that `selection` names, if the offered list has it.
pub(crate) fn choice_for<'a>(
    choices: &'a [SourceChoice],
    selection: &Selection,
) -> Option<&'a SourceChoice> {
    choices
        .iter()
        .find(|choice| match (selection, &choice.source) {
            (Selection::Monitor { output }, ScreencastSource::Output(name)) => {
                choice.source_type == MONITOR && name == output
            }
            (Selection::Window { id }, ScreencastSource::Window(window)) => window == id,
            (Selection::Virtual, ScreencastSource::Output(_)) => choice.source_type == VIRTUAL,
            _ => false,
        })
}
