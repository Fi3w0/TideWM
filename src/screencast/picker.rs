//! The compositor side of the built-in source picker: opening it for a
//! portal request, the text on its cards, and routing keys, pointer and
//! wheel input into it. The picker itself (layout, drawing, selection)
//! lives in `visual::source_picker`; its live thumbnails are fed from
//! `picker_thumbs`.

use std::time::Instant;

use smithay::{
    backend::input::{Axis, InputBackend, InputTime, PointerAxisEvent},
    input::{keyboard::Keysym, pointer::MotionEvent},
    output::Output,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::{
    app_info::AppDirectory,
    chooser::{
        offer::{build_choices, region_choice},
        PickerPrompt, MONITOR, VIRTUAL,
    },
    PickResponse, ScreencastSource, SourceChoice,
};
use crate::{
    source_picker::{CardText, PickerAction, PickerSetup, SourcePicker},
    state::{SessionLock, Tide},
};

/// Longest title or detail line a card keeps; drawing cuts it to fit.
const MAX_CARD_TEXT: usize = 512;

/// Whether `choices` include a whole monitor, which a region can narrow.
fn offers_monitor(choices: &[SourceChoice]) -> bool {
    choices.iter().any(|choice| {
        choice.source_type == MONITOR && matches!(choice.source, ScreencastSource::Output(_))
    })
}

impl Tide {
    /// Answers a portal `Start`: a restore token or a single source answers
    /// at once, a configured chooser may take it, and otherwise the
    /// built-in picker opens.
    pub(crate) fn open_screencast_picker(
        &mut self,
        source_types: u32,
        prompt: PickerPrompt,
        restore: Vec<super::restore::RestoreTarget>,
        response: PickResponse,
    ) {
        // Replacing a stale picker cancels its pending portal request.
        self.screencast_picker.take();
        self.cancel_picker_region_pick();
        self.cancel_screencast_chooser();
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            let _ = response.send(None);
            return;
        }
        let Some(ui_output) = self.primary_output() else {
            let _ = response.send(None);
            return;
        };
        let Some(ui_mode) = ui_output.current_mode() else {
            let _ = response.send(None);
            return;
        };

        let choices = build_choices(
            self,
            source_types,
            &ui_output,
            (ui_mode.size.w, ui_mode.size.h),
        );
        if let Some(restored) = super::restore::take_restored_choices(
            &choices,
            &restore,
            self.config.screencast.restore,
            prompt.multiple,
            |monitor, region| region_choice(self, monitor, region),
        ) {
            let _ = response.send(Some(restored));
            return;
        }
        // One source answers at once. Two exceptions: a chooser that picks
        // regions could narrow a monitor, and the built-in picker always
        // opens for a monitor so its region button is within reach (a
        // configured chooser that cannot pick regions still lets it be).
        let screencast = &self.config.screencast;
        let external = screencast.chooser_ipc || !screencast.chooser_cmd.trim().is_empty();
        if choices.len() == 1
            && !super::chooser::offers_regions(self, source_types)
            && (external || !offers_monitor(&choices))
        {
            let _ = response.send(Some(choices));
            return;
        }
        if choices.is_empty() {
            let _ = response.send(None);
            return;
        }
        // An external chooser, when configured, takes the request. It hands
        // it back here if it cannot run.
        let Some(handoff) = self.start_screencast_chooser(source_types, prompt, choices, response)
        else {
            return;
        };
        self.show_builtin_screencast_picker(handoff.choices, handoff.response, handoff.prompt);
    }

    /// Shows the compositor's own picker for `choices` on the primary
    /// output. Also the fallback when an external chooser fails, so it
    /// checks the output and lock again: either may have changed since.
    pub(crate) fn show_builtin_screencast_picker(
        &mut self,
        choices: Vec<SourceChoice>,
        response: PickResponse,
        prompt: PickerPrompt,
    ) {
        self.screencast_picker.take();
        self.cancel_picker_region_pick();
        let ui_output = self
            .primary_output()
            .filter(|_| matches!(self.session_lock, SessionLock::Unlocked));
        let ui_geometry = ui_output
            .as_ref()
            .and_then(|output| self.space.output_geometry(output));
        let (Some(ui_output), Some(ui_geometry)) = (ui_output, ui_geometry) else {
            let _ = response.send(None);
            return;
        };
        let scale = ui_output.current_scale().fractional_scale();
        // Icons are drawn at most 44 logical pixels big.
        let mut apps = AppDirectory::new((44.0 * scale).ceil() as u32);
        let app_id = prompt.app_id.as_deref().map(str::trim).unwrap_or_default();
        let app = apps.lookup(app_id);
        let app_name = app.name.unwrap_or_else(|| {
            if app_id.is_empty() {
                "An app".to_string()
            } else {
                app_id.to_string()
            }
        });
        let setup = PickerSetup {
            output_name: ui_output.name(),
            output_geometry: ui_geometry,
            scale,
            app_name,
            app_icon: app.icon,
            // A token is only worth offering when restore is on.
            persist: prompt.persist && self.config.screencast.restore,
            remember: self.config.screencast.remember_default,
            // Any request that allows monitors can share part of one.
            region: offers_monitor(&choices),
        };
        let texts = self.picker_card_texts(&choices, &mut apps);
        let picker = SourcePicker::new(setup, choices, texts, response);
        let serial = picker.serial();
        self.screencast_picker = Some(picker);
        self.screencast_picker_closing = None;
        // The picker swallows touches and pen tips from here on, and no
        // client keeps the pointer under it.
        self.end_input_sequences();
        self.overview_release_pointer_focus();
        self.start_picker_thumbnails(serial);
        self.request_redraw();
    }

    fn picker_card_texts(
        &self,
        choices: &[SourceChoice],
        apps: &mut AppDirectory,
    ) -> Vec<CardText> {
        choices
            .iter()
            .map(|choice| match (&choice.source, choice.source_type) {
                (_, VIRTUAL) => CardText {
                    title: "Share a new virtual screen instead".to_string(),
                    detail: String::new(),
                    icon: None,
                    desk: None,
                },
                (
                    ScreencastSource::Output(name) | ScreencastSource::Region { output: name, .. },
                    _,
                ) => {
                    let output = self.output_by_name(name);
                    CardText {
                        title: output
                            .as_ref()
                            .map_or_else(|| choice.label.clone(), monitor_title),
                        detail: screen_detail(choice),
                        icon: None,
                        desk: output.and_then(|output| self.space.output_geometry(&output)),
                    }
                }
                (ScreencastSource::Window(id), _) => {
                    let surface = self.window_surface_by_id(*id);
                    let app_id = surface
                        .as_ref()
                        .and_then(|surface| self.toplevel_identity(surface).0)
                        .filter(|app_id| !app_id.is_empty());
                    let title = surface
                        .map(|surface| crate::tab_strip::window_title(&surface))
                        .filter(|title| !title.trim().is_empty())
                        .or_else(|| app_id.clone())
                        .unwrap_or_else(|| "Window".to_string());
                    let app = apps.lookup(app_id.as_deref().unwrap_or_default());
                    let app_name = app.name.or(app_id).unwrap_or_default();
                    CardText {
                        title: crate::text::bounded_text(&title, MAX_CARD_TEXT),
                        detail: crate::text::bounded_text(&app_name, MAX_CARD_TEXT),
                        icon: app.icon,
                        desk: None,
                    }
                }
            })
            .collect()
    }

    fn picker_action(&mut self, action: PickerAction) {
        match action {
            PickerAction::None => {}
            PickerAction::Redraw => self.request_redraw(),
            PickerAction::PickRegion => {
                if !self.begin_picker_region_pick() {
                    self.request_redraw();
                }
            }
            PickerAction::Share | PickerAction::Cancel => {
                if let Some(mut picker) = self.screencast_picker.take() {
                    picker.finish(action == PickerAction::Share);
                    // It fades out when animations are on.
                    self.screencast_picker_closing = self
                        .config
                        .animations
                        .enabled
                        .then(|| (picker, Instant::now()));
                }
                self.queue_pointer_focus_refresh();
                self.request_redraw();
            }
        }
    }

    /// Returns true when the picker owns the key and it must not reach the
    /// focused client: while it is open, that is every key.
    pub(crate) fn handle_screencast_picker_key(&mut self, keysym: Keysym) -> bool {
        let Some(picker) = self.screencast_picker.as_mut() else {
            return false;
        };
        let action = picker.key(keysym);
        self.picker_action(action);
        true
    }

    /// Moves the cursor while the picker is open. Only its hover changes:
    /// no client sees the pointer.
    pub(crate) fn screencast_picker_pointer_to(
        &mut self,
        location: Point<f64, Logical>,
        time: InputTime,
    ) {
        if let Some(picker) = self.screencast_picker.as_mut() {
            let action = picker.pointer_motion((location.x, location.y));
            self.picker_action(action);
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        pointer.motion(
            self,
            None,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
        if self.udev_gpu.is_some() {
            self.request_redraw();
        }
    }

    /// Returns true when the picker consumed the button: a press on a
    /// source selects it (a second press shares), a button acts when
    /// released over itself, and a press outside the panel cancels, same as
    /// KDE's picker.
    pub(crate) fn handle_screencast_picker_button(
        &mut self,
        global: (f64, f64),
        pressed: bool,
    ) -> bool {
        let Some(picker) = self.screencast_picker.as_mut() else {
            return false;
        };
        let action = if pressed {
            picker.press(global, Instant::now())
        } else {
            picker.release(global)
        };
        self.picker_action(action);
        true
    }

    /// Scrolls the picker's grid; the wheel never reaches a client while
    /// the picker is open.
    pub(crate) fn handle_screencast_picker_wheel<I: InputBackend>(
        &mut self,
        event: &impl PointerAxisEvent<I>,
    ) {
        let amount = event
            .amount(Axis::Vertical)
            .unwrap_or_else(|| event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.0);
        if let Some(picker) = self.screencast_picker.as_mut() {
            let action = picker.wheel(amount);
            self.picker_action(action);
        }
    }
}

/// The monitor's EDID make and model, or its connector name.
fn monitor_title(output: &Output) -> String {
    let properties = output.physical_properties();
    let known = |value: &str| {
        let value = value.trim();
        (!value.is_empty() && !value.eq_ignore_ascii_case("unknown")).then(|| value.to_string())
    };
    let title = match (known(&properties.make), known(&properties.model)) {
        (Some(make), Some(model)) if model.to_lowercase().starts_with(&make.to_lowercase()) => {
            model
        }
        (Some(make), Some(model)) => format!("{make} {model}"),
        (None, Some(model)) => model,
        _ => output.name(),
    };
    crate::text::bounded_text(&title, MAX_CARD_TEXT)
}

/// "W × H · R Hz" for a screen, without the rate when it is unknown.
fn screen_detail(choice: &SourceChoice) -> String {
    let size = format!("{} \u{d7} {}", choice.width, choice.height);
    match choice.refresh_mhz.filter(|mhz| *mhz > 0) {
        Some(mhz) if choice.source_type == MONITOR => {
            format!("{size} \u{b7} {} Hz", (mhz + 500) / 1000)
        }
        _ => size,
    }
}
