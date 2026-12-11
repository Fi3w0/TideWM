//! Scroll wheel and touchpad axis events.

use std::time::Duration;

use smithay::{
    backend::input::{Axis, AxisSource, Event, InputBackend, PointerAxisEvent},
    input::pointer::AxisFrame,
};

use super::MappedInputDevice;
use crate::state::{SessionLock, Tide};

/// Pixel travel for one Mod+wheel stack step. A discrete mouse notch moves
/// a quarter of the visible column; touchpad deltas are continuous and use a
/// small pixel gain so they feel like the same camera.
pub(super) fn stack_wheel_delta(amount: f64, discrete: Option<f64>, viewport: f64) -> f64 {
    discrete
        .map(|v120| v120 / 120.0 * viewport * 0.25)
        .unwrap_or(amount * 3.0)
}

/// Vertical scroll in pixels: the continuous amount, or the discrete v120
/// steps scaled to 15 px per notch.
pub(super) fn vertical_scroll_amount<I: InputBackend>(event: &I::PointerAxisEvent) -> f64 {
    event
        .amount(Axis::Vertical)
        .unwrap_or_else(|| event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.)
}

impl Tide {
    pub(super) fn handle_pointer_axis<I: InputBackend>(&mut self, event: I::PointerAxisEvent)
    where
        I::Device: MappedInputDevice,
    {
        // The picker and the overview own the wheel; no client hears it.
        if self.modal_wheel::<I>(&event) {
            return;
        }
        // Navigation can move a new client under a stationary mouse.
        // Resolve it before applying its rules or delivering the wheel.
        self.refresh_scroll_pointer_focus();
        // A wheel bind owns its event; no client and no built-in Mod+wheel
        // behaviour below hears it.
        if self.wheel_bind_event::<I>(&event) {
            return;
        }
        let source = event.source();

        let horizontal_amount = event
            .amount(Axis::Horizontal)
            .unwrap_or_else(|| event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.);
        let vertical_amount = vertical_scroll_amount::<I>(&event);
        let horizontal_amount_discrete = event.amount_v120(Axis::Horizontal);
        let vertical_amount_discrete = event.amount_v120(Axis::Vertical);

        // Ocean: two-finger scroll pans the canvas (over empty space, or
        // anywhere with the pointer modifier), and Mod+wheel zooms it.
        if self.ocean_scroll_navigation::<I>(&event, horizontal_amount, vertical_amount) {
            return;
        }
        if matches!(self.session_lock, SessionLock::Unlocked)
            && self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && self.config.ocean.zoom_enabled
            && self.config.ocean.modifier_zoom
            && vertical_amount != 0.0
            && self
                .config
                .pointer_modifier
                .is_held_by(self.held_modifiers())
        {
            let pointer = self.seat.get_pointer().unwrap();
            let location = pointer.current_location();
            if let Some(output) = self.output_for_point(location) {
                if let Some(output_geo) = self.space.output_geometry(&output) {
                    let steps = vertical_amount_discrete
                        .map(|value| value / 120.0)
                        .unwrap_or(vertical_amount / 15.0);
                    // Built on where the camera is heading, so a burst of
                    // notches adds up instead of replacing each other.
                    self.spatial.ocean.zoom_by_at(
                        &output.name(),
                        location - output_geo.loc.to_f64(),
                        self.config.ocean.zoom_step.powf(-steps),
                        self.ocean_zoom_limits(),
                        Duration::from_millis(self.config.ocean.camera_animation_ms),
                    );
                    self.refresh_pointer_focus();
                    self.request_redraw();
                    return;
                }
            }
        }

        // Scroll's optional stack camera: Mod+wheel up/down pans the
        // focused column vertically. Horizontal Mod+wheel is left to
        // the client for now; without Mod the event passes through.
        if matches!(self.session_lock, SessionLock::Unlocked)
            && self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll)
            && self.config.scroll.stack != crate::scroll::StackMode::Fit
            && self
                .config
                .pointer_modifier
                .is_held_by(self.held_modifiers())
            && (vertical_amount != 0.0 || vertical_amount_discrete.is_some_and(|v120| v120 != 0.0))
        {
            let surface = self
                .seat
                .get_pointer()
                .and_then(|pointer| pointer.current_focus())
                .or_else(|| self.focused_window_surface());
            if let Some(surface) = surface {
                let surface = self.surface_root(&surface).unwrap_or(surface);
                if self.spatial.workspaces.layout.contains(&surface) {
                    let owner = self
                        .spatial
                        .workspaces
                        .layout
                        .output_of(&surface)
                        .map(str::to_owned);
                    if let Some(owner) = owner {
                        if let Some(output) = self.output_by_name(&owner) {
                            if let Some(area) = self.output_tiling_area(&output) {
                                let gap = self.gaps_for(
                                    &owner,
                                    self.spatial.workspaces.layout.active_workspace(&owner),
                                );
                                let viewport = f64::from(area.size.h - 2 * gap).max(1.0);
                                let delta = stack_wheel_delta(
                                    vertical_amount,
                                    vertical_amount_discrete,
                                    viewport,
                                );
                                self.scroll_stack_wheel(&surface, delta);
                            }
                        }
                    }
                    // Mod+wheel belongs to the compositor even when
                    // the column fits; never leak it to the client.
                    return;
                }
            }
        }

        // niri's `scroll-factor`: multiplies the continuous scroll
        // delta for whatever window currently has pointer focus.
        // Discrete wheel-click (v120) counts are left alone --
        // scaling a fixed-size click count doesn't have the same
        // obviously-correct meaning a continuous delta does.
        let scroll_factor = self
            .seat
            .get_pointer()
            .and_then(|pointer| pointer.current_focus())
            .map(|surface| {
                self.resolve_window_rules_for(&surface)
                    .scroll_factor
                    .unwrap_or(1.0)
            })
            .unwrap_or(1.0);
        let horizontal_amount = horizontal_amount * scroll_factor;
        let vertical_amount = vertical_amount * scroll_factor;

        let mut frame = AxisFrame::new(event.time()).source(source);
        if horizontal_amount != 0.0 {
            frame = frame.value(Axis::Horizontal, horizontal_amount);
            if let Some(discrete) = horizontal_amount_discrete {
                frame = frame.v120(Axis::Horizontal, discrete as i32);
            }
        }
        if vertical_amount != 0.0 {
            frame = frame.value(Axis::Vertical, vertical_amount);
            if let Some(discrete) = vertical_amount_discrete {
                frame = frame.v120(Axis::Vertical, discrete as i32);
            }
        }

        if source == AxisSource::Finger {
            if event.amount(Axis::Horizontal) == Some(0.0) {
                frame = frame.stop(Axis::Horizontal);
            }
            if event.amount(Axis::Vertical) == Some(0.0) {
                frame = frame.stop(Axis::Vertical);
            }
        }

        let pointer = self.seat.get_pointer().unwrap();
        let focus_surface = pointer.current_focus();
        let previous = focus_surface
            .as_ref()
            .and_then(|surface| self.apply_pointer_client_scale(surface));
        pointer.axis(self, frame);
        if let (Some(surface), Some(previous)) = (focus_surface.as_ref(), previous) {
            self.restore_pointer_client_scale(surface, previous);
        }
        pointer.frame(self);
    }
}
