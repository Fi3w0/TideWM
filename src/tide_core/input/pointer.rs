//! Relative and absolute pointer motion.

use smithay::{
    backend::input::{AbsolutePositionEvent, Event, InputBackend, PointerMotionEvent},
    input::pointer::{MotionEvent, RelativeMotionEvent},
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
    wayland::{
        compositor::RegionAttributes,
        pointer_constraints::{with_pointer_constraint, PointerConstraint},
    },
};

use super::MappedInputDevice;
use crate::state::Tide;

pub(super) fn absolute_position_on_output(
    position: Point<f64, Logical>,
    geometry: Rectangle<i32, Logical>,
) -> Point<f64, Logical> {
    position + geometry.loc.to_f64()
}

impl Tide {
    pub(super) fn handle_pointer_motion<I: InputBackend>(&mut self, event: I::PointerMotionEvent)
    where
        I::Device: MappedInputDevice,
    {
        self.note_pointer_motion();
        let device = event.device();

        // The screencast source picker is compositor-owned modal
        // chrome: while it is open, motion only moves the real
        // cursor and updates its hover highlight -- nothing reaches
        // a client underneath, the same rule the minimap peek and
        // the picker's own keys already follow.
        #[cfg(feature = "screencast")]
        if self.screencast_picker.is_some() {
            let pointer = self.seat.get_pointer().unwrap();
            let new_loc = self
                .clamp_input_device_position(&device, pointer.current_location() + event.delta());
            self.screencast_picker_pointer_to(new_loc, event.time());
            return;
        }

        // The live overview is modal too: the cursor moves and the
        // card under it lights up, and no client sees the pointer.
        if self.live_overview.is_some() {
            let pointer = self.seat.get_pointer().unwrap();
            let new_loc = self
                .clamp_input_device_position(&device, pointer.current_location() + event.delta());
            self.overview_pointer_motion(new_loc, event.time());
            return;
        }

        // The minimap peek is compositor-owned modal chrome, the
        // same "no input leaks to a client underneath it" rule the
        // screencast picker already applies to keys -- so this
        // skips relative-motion delivery, surface-under hit
        // testing, and pointer-constraint handling entirely rather
        // than just not acting on their results. Still moves the
        // real cursor sprite (`pointer.motion` with no focus
        // target) so there's visual feedback while aiming a click.
        if self.minimap_peek.is_some() {
            let pointer = self.seat.get_pointer().unwrap();
            let new_loc = self
                .clamp_input_device_position(&device, pointer.current_location() + event.delta());
            self.update_minimap_pointer(new_loc);
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location: new_loc,
                    serial: SERIAL_COUNTER.next_serial(),
                    time: event.time(),
                },
            );
            pointer.frame(self);
            if self.udev_gpu.is_some() {
                self.request_redraw();
            }
            return;
        }

        // Relative motion: what every real mouse/trackpad sends
        // (absolute is tablets/touchscreens, or a nested backend's
        // host compositor giving already-absolute coordinates).
        // Accumulates the event's delta onto the pointer's own
        // last-known position, clamped so it can't wander off the
        // mapped output(s) entirely.
        let pointer = self.seat.get_pointer().unwrap();
        let current_loc = pointer.current_location();
        let under = self.surface_under(current_loc);

        // Always emit relative motion first, regardless of any
        // active pointer constraint: wp_relative_pointer is an
        // independent protocol that any client can opt into (FPS
        // clients bind both this and pointer-constraints, but
        // non-FPS clients like design tools use it for
        // pressure-sensitive input too). Constraint enforcement
        // only gates the regular `motion` call below.
        let relative_surface = under.as_ref().map(|(s, _)| s.clone());
        let relative_previous = relative_surface
            .as_ref()
            .and_then(|surface| self.apply_pointer_client_scale(surface));
        pointer.relative_motion(
            self,
            under.as_ref().map(|(s, l)| (s.clone(), *l)),
            &RelativeMotionEvent {
                delta: event.delta(),
                delta_unaccel: event.delta_unaccel(),
                time: event.time(),
            },
        );
        if let (Some(surface), Some(previous)) = (relative_surface.as_ref(), relative_previous) {
            self.restore_pointer_client_scale(surface, previous);
        }

        // Walk up from the focused surface (which may be a
        // subsurface) to find any constraint registered on its
        // xdg-toplevel root. Constraints are typically set on the
        // toplevel; the focused surface may be a subsurface.
        let constraint_root = under
            .as_ref()
            .and_then(|(s, _)| self.root_with_constraint(s, &pointer));

        // Inspect the active constraint, if any, and decide what
        // kind of clamp/skip applies this event.
        let mut locked = false;
        let mut confined = false;
        let mut confine_region: Option<RegionAttributes> = None;
        if let Some(root) = constraint_root.as_ref() {
            with_pointer_constraint(root, &pointer, |c| match c {
                Some(c) if c.is_active() => match &*c {
                    PointerConstraint::Locked(_) => locked = true,
                    PointerConstraint::Confined(confined_ptr) => {
                        confined = true;
                        // None means "whole surface"; we model that
                        // by leaving confine_region empty and
                        // checking surface membership instead.
                        if let Some(region) = confined_ptr.region() {
                            confine_region = Some(region.clone());
                        }
                    }
                },
                _ => {}
            });
        }

        // Locked pointer: client gets only relative motion (already
        // emitted above). Skip the regular motion call entirely so
        // the cursor stays put; just close out the frame.
        if locked {
            pointer.frame(self);
            if self.udev_gpu.is_some() {
                self.request_redraw();
            }
            return;
        }

        let new_loc = self.clamp_input_device_position(&device, current_loc + event.delta());
        let new_under = self.surface_under(new_loc);

        // Confined pointer: drop events that would leave either the
        // constraint's region (if specified) or the surface itself
        // (if no region).
        if confined {
            let new_root = new_under.as_ref().and_then(|(s, _)| self.surface_root(s));
            let mut drop_motion = false;
            if let Some(region) = &confine_region {
                // Scroll's origin encodes the inverse transform at
                // the sampled point during a visual resize.
                let target = if self.spatial.engine.projection()
                    == Some(crate::config::WorkspaceProjection::Scroll)
                {
                    new_under
                        .as_ref()
                        .filter(|_| new_root.as_ref() == constraint_root.as_ref())
                } else {
                    under.as_ref()
                };
                drop_motion = target
                    .is_none_or(|(_, origin)| !region.contains((new_loc - *origin).to_i32_round()));
            } else if let Some(root_surf) = constraint_root.as_ref() {
                // No region: confine to the surface itself. If the
                // surface-under at the new location has a different
                // root, drop the motion.
                if new_root.as_ref() != Some(root_surf) {
                    drop_motion = true;
                }
            }
            if drop_motion {
                pointer.frame(self);
                if self.udev_gpu.is_some() {
                    self.request_redraw();
                }
                return;
            }
        }

        self.send_pointer_motion(&pointer, new_under.clone(), new_loc, event.time());
        pointer.frame(self);
        self.focus_follows_mouse(new_loc, new_under.as_ref().map(|(s, _)| s));

        // After moving, activate any constraint the pointer is now
        // sitting inside. The protocol requires the compositor to
        // call `activate()` to send `locked`/`confined` to the
        // client, and clients wait on that signal before assuming
        // the constraint is in effect.
        if let Some((root_surf, surface_loc, view_scale)) = new_under.as_ref().and_then(|(s, l)| {
            Some((
                self.root_with_constraint(s, &pointer)?,
                *l,
                self.pointer_view_scale_for_surface(s),
            ))
        }) {
            with_pointer_constraint(&root_surf, &pointer, |c| {
                if let Some(c) = c {
                    if !c.is_active() {
                        let local = Point::from((
                            (new_loc.x - surface_loc.x) / view_scale,
                            (new_loc.y - surface_loc.y) / view_scale,
                        ))
                        .to_i32_round();
                        let in_region = c.region().map(|r| r.contains(local)).unwrap_or(true);
                        if in_region {
                            c.activate();
                        }
                    }
                }
            });
        }

        if self.udev_gpu.is_some() {
            self.request_pointer_motion_redraw(current_loc, pointer.current_location());
        }
    }

    pub(super) fn handle_pointer_motion_absolute<I: InputBackend>(
        &mut self,
        event: I::PointerMotionAbsoluteEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        self.note_pointer_motion();
        // No output to map an absolute position onto -- reachable
        // during shutdown if a host compositor (winit backend)
        // delivers a final motion event after outputs are already
        // torn down. Nothing sensible to do with it; drop it rather
        // than panic on the `Space` lookups below.
        let Some(pos) = self.absolute_location(&event) else {
            return;
        };

        #[cfg(feature = "screencast")]
        if self.screencast_picker.is_some() {
            self.screencast_picker_pointer_to(pos, event.time());
            return;
        }
        if self.live_overview.is_some() {
            self.overview_pointer_motion(pos, event.time());
            return;
        }

        if self.minimap_peek.is_some() {
            let pointer = self.seat.get_pointer().unwrap();
            self.update_minimap_pointer(pos);
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location: pos,
                    serial: SERIAL_COUNTER.next_serial(),
                    time: event.time(),
                },
            );
            pointer.frame(self);
            if self.udev_gpu.is_some() {
                self.request_redraw();
            }
            return;
        }

        let pointer = self.seat.get_pointer().unwrap();
        let previous = pointer.current_location();
        let under = self.surface_under(pos);
        let hovered = under.as_ref().map(|(surface, _)| surface.clone());
        self.send_pointer_motion(&pointer, under, pos, event.time());
        pointer.frame(self);
        self.focus_follows_mouse(pos, hovered.as_ref());

        // Only the udev backend composites its own cursor (see
        // cursor.rs); under winit the host draws the real one, so
        // marking every motion dirty there would just burn cycles
        // recompositing a frame that looks identical either way.
        if self.udev_gpu.is_some() {
            self.request_pointer_motion_redraw(previous, pointer.current_location());
        }
    }

    pub(super) fn absolute_location<I: InputBackend, E: AbsolutePositionEvent<I>>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>>
    where
        I::Device: MappedInputDevice,
    {
        let output = event
            .device()
            .configured_output(&self.input.input_device_outputs)
            .filter(|output| self.space.output_geometry(output).is_some())
            .or_else(|| self.physical_outputs().next().cloned())
            .or_else(|| self.space.outputs().next().cloned())?;
        let geometry = self.space.output_geometry(&output)?;
        Some(absolute_position_on_output(
            event.position_transformed(geometry.size),
            geometry,
        ))
    }

    pub(super) fn clamp_input_device_position<D: MappedInputDevice>(
        &self,
        device: &D,
        position: Point<f64, Logical>,
    ) -> Point<f64, Logical> {
        if let Some(geometry) = device
            .configured_output(&self.input.input_device_outputs)
            .and_then(|output| self.space.output_geometry(&output))
        {
            return crate::state::nearest_point_in_output_rects(position, [geometry])
                .unwrap_or(position);
        }
        self.clamp_to_outputs(position)
    }
}
