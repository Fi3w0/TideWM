//! Tab decoration and highlight animation for visible window groups.

use std::collections::HashMap;

use smithay::{
    backend::renderer::{
        element::{memory::MemoryRenderBufferRenderElement, Element},
        gles::GlesRenderer,
    },
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Point, Rectangle, Scale},
};

use crate::{placement::PlacedWindow, tab_strip::TabSwitch};

use super::{SessionLock, Smallvil};

pub(super) struct GroupTabElements {
    pub strip: MemoryRenderBufferRenderElement<GlesRenderer>,
    pub shadow: Option<crate::shadow::ShadowElement>,
    pub frost: Option<super::group_tab_frost::TabFrostRegion>,
}

impl Smallvil {
    pub(super) fn begin_tab_switch(&mut self, group_index: usize) {
        let group = &mut self.groups[group_index];
        if !self.config.animations.enabled || !self.config.tabs.switch_animation {
            group.tab_switch = None;
            return;
        }
        let weights = match &group.tab_switch {
            Some(switch) => switch.sample(group.active).collect(),
            None => (0..group.members.len())
                .map(|index| f32::from(index == group.active))
                .collect(),
        };
        let duration = crate::animation::curve_duration(
            crate::config::WindowAnimationCurve::Linear,
            self.config.tabs.switch_duration_ms,
            self.config.animations.slowdown,
        );
        group.tab_switch = Some(TabSwitch::new(weights, duration));
    }

    pub(super) fn prune_tab_switches(&mut self) -> bool {
        let enabled = self.config.animations.enabled && self.config.tabs.switch_animation;
        let mut finished = false;
        let mut has_active = false;
        for group in &mut self.groups {
            if let Some(switch) = &group.tab_switch {
                if enabled && !switch.finished() {
                    has_active = true;
                } else {
                    group.tab_switch = None;
                    finished = true;
                }
            }
        }
        if finished && matches!(self.session_lock, SessionLock::Unlocked) {
            self.request_redraw();
        }
        has_active
    }

    pub(super) fn tab_switch_visible(&self, placements: &[PlacedWindow]) -> bool {
        self.groups.iter().any(|group| {
            let surface = &group.members[group.active].surface;
            group.tab_switch.is_some()
                && placements.iter().any(|placement| {
                    !placement.is_fullscreen() && placement.surface() == Some(surface)
                })
        })
    }

    /// Each visible group's tabs on `output`, keyed by the active member's
    /// surface so the element walk can draw them right above that window.
    #[allow(clippy::mutable_key_type)] // Stable Wayland protocol identity.
    pub(super) fn group_tab_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        scene: &[PlacedWindow],
        frost: bool,
    ) -> HashMap<WlSurface, GroupTabElements> {
        let mut elements = HashMap::new();
        if self.groups.is_empty() {
            return elements;
        }
        let output_name = output.name();
        // Render elements take output-local physical positions; placements
        // are global logical rects.
        let Some(output_geo) = self.space.output_geometry(output) else {
            return elements;
        };
        let scale = output.current_scale().fractional_scale();
        let mut look = crate::tab_strip::TabLook::resolve(
            &self.config.tabs,
            &self.config.border,
            &self.config.rounding,
        );
        // Ocean reefs do not reserve the tab band (`group_tab_reserve` runs
        // in the Classic/Scroll tiling paths only).
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            look = look.overlaid();
        }
        let generation = self.tab_style_generation;
        let shadow = self.config.tabs.shadow.then(|| {
            let mut config = self.config.shadow.clone();
            config.corner_radius = look.radius();
            config
        });
        for (index, group) in self.groups.iter_mut().enumerate() {
            if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Workspaces
                && group.output != output_name
            {
                continue;
            }
            let active_surface = group.members[group.active].surface.clone();
            if self.fullscreen.contains_key(&active_surface) {
                continue;
            }
            let Some(window_rect) = scene.iter().find_map(|placement| {
                (placement.surface() == Some(&active_surface)).then(|| {
                    crate::placement::translated_rect(placement.rect, placement.view_offset)
                })
            }) else {
                continue;
            };
            let rect = look.strip_rect(window_rect, group.members.len());
            let physical = (
                (f64::from(rect.size.w) * scale).round().max(1.0) as i32,
                (f64::from(rect.size.h) * scale).round().max(1.0) as i32,
            );
            let switch = group
                .tab_switch
                .as_ref()
                .filter(|_| self.config.tabs.switch_animation && self.config.animations.enabled);
            let mut highlights = switch.map(|switch| switch.sample(group.active));
            let tabs: Vec<crate::tab_strip::Tab> = group
                .members
                .iter()
                .enumerate()
                .map(|(index, member)| crate::tab_strip::Tab {
                    title: crate::tab_strip::window_title(&member.surface),
                    highlight: highlights
                        .as_mut()
                        .and_then(Iterator::next)
                        .unwrap_or(f32::from(index == group.active)),
                    urgent: self.urgent.contains(&member.surface),
                })
                .collect();
            let key = crate::tab_strip::StripKey::new(tabs, physical, scale, generation);
            if let Some(strip) = group.strip.as_mut() {
                if strip.update(&look, key, rect, scale).is_none() {
                    continue;
                }
            } else {
                group.strip = crate::tab_strip::build_strip(&look, key, rect, scale);
            }
            let Some(strip) = group.strip.as_mut() else {
                continue;
            };
            let location = Point::from((
                f64::from(rect.loc.x - output_geo.loc.x) * scale,
                f64::from(rect.loc.y - output_geo.loc.y) * scale,
            ));
            if let Some(strip) = crate::tab_strip::render_element(strip, renderer, location) {
                let shadow = shadow.as_ref().and_then(|config| {
                    let program = crate::shadow::shadow_program(
                        &mut self.render.gpu.shadow_program,
                        renderer,
                    )?;
                    let rect = Rectangle::new(rect.loc - output_geo.loc, rect.size)
                        .to_physical_precise_round(scale);
                    let focused = matches!(
                        &self.input.keyboard_focus,
                        super::KeyboardFocusTarget::Window(surface) if surface == &active_surface
                    );
                    let urgent = self.urgent.contains(&active_surface);
                    let id =
                        crate::shadow::shadow_id_for(&group.tab_shadow_id, config, focused, urgent);
                    Some(crate::shadow::ShadowElement::new(
                        id,
                        rect,
                        scale,
                        program,
                        config.clone(),
                        focused,
                        urgent,
                    ))
                });
                let frost = frost.then(|| super::group_tab_frost::TabFrostRegion {
                    group: index,
                    rect: strip.geometry(Scale::from(scale)),
                    shape: look.shape(physical, scale, group.members.len()),
                });
                elements.insert(
                    active_surface,
                    GroupTabElements {
                        strip,
                        shadow,
                        frost,
                    },
                );
            }
        }
        elements
    }
}
