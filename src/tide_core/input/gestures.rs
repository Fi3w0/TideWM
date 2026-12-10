//! Touchpad swipe gestures: forwarding to clients and the compositor swipe, swim and modifier-move paths.

use smithay::{
    backend::input::{
        Event, GestureBeginEvent, GestureEndEvent,
        GestureSwipeUpdateEvent as BackendGestureSwipeUpdateEvent, InputBackend,
    },
    input::pointer::{
        GestureSwipeBeginEvent, GestureSwipeEndEvent, GestureSwipeUpdateEvent, MotionEvent,
    },
    utils::SERIAL_COUNTER,
};

use super::swipe_nav::{completed_swipe_direction, modifier_move_completed};
use super::MappedInputDevice;
use crate::{
    config::Direction,
    state::{CompositorGesture, SessionLock, Tide},
};

impl Tide {
    /// wp-pointer-gestures: real libinput touchpads (udev backend
    /// only -- winit never emits these, same as relative motion)
    /// report swipe/pinch/hold as their own event stream, not as
    /// pointer motion. Forward to the pointer handle unchanged:
    /// Smithay routes through any active grab first (the grabs all
    /// pass these through to the default grab), and the default
    /// grab delivers to whichever client created gesture objects
    /// for the focused surface. No client bound the protocol, the
    /// events simply go nowhere.
    pub(super) fn handle_gesture_swipe_begin<I: InputBackend>(
        &mut self,
        event: I::GestureSwipeBeginEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        let fingers = GestureBeginEvent::fingers(&event);
        let touchpad = &self.config.input.touchpad;
        let has_action = touchpad.swipe_left.is_some()
            || touchpad.swipe_right.is_some()
            || touchpad.swipe_up.is_some()
            || touchpad.swipe_down.is_some();
        let action_match = has_action
            && touchpad
                .gesture_swipe_fingers
                .is_some_and(|configured| configured == fingers);
        let workspace_fallback = touchpad
            .workspace_swipe_fingers
            .is_some_and(|configured| configured == fingers);
        let compositor_swipe = (action_match || workspace_fallback)
            && matches!(self.session_lock, SessionLock::Unlocked)
            && self.exclusive_layer().is_none();
        if compositor_swipe
            && workspace_fallback
            && !action_match
            && self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll)
        {
            if let Some(output) = self.primary_output() {
                let workspace = self
                    .spatial
                    .workspaces
                    .layout
                    .active_workspace(&output.name());
                let initial_offset = self.spatial.workspaces.layout.scroll.offset(
                    &output.name(),
                    self.spatial.workspaces.layout.scroll_key(workspace),
                );
                self.input.compositor_gesture = Some(CompositorGesture::Scroll {
                    output: output.name(),
                    workspace,
                    initial_offset,
                });
                return;
            }
        }
        if compositor_swipe {
            // Decided once, at Begin: a config change mid-drag must
            // not switch which model an already-running gesture
            // follows out from under it. `!action_match` mirrors
            // End's own bound-action-wins-over-workspace-fallback
            // precedence -- direction isn't known yet at Begin, so
            // this can't do better than gating on finger count, but
            // it means swim never silently swallows a configured
            // swipe_up/down/left/right bound at the same finger
            // count `workspace_swipe_fingers` uses.
            let swim = workspace_fallback && !action_match && self.swim_enabled();
            self.input.compositor_gesture = Some(CompositorGesture::Swipe {
                workspace_fallback,
                swim,
                delta_x: 0.0,
                delta_y: 0.0,
            });
            return;
        }
        // `pointer_modifier` + a configured finger count: the
        // touchpad counterpart of `pointer_modifier`+left-drag,
        // with the two-finger touch itself standing in for the
        // button press. Checked after the plain-swipe path above so
        // an overlapping finger-count config still favors bound
        // swipe actions/workspace navigation, matching how those
        // already take priority over everything below them.
        // `!is_grabbed()` mirrors the same guard every mouse-driven
        // `set_grab` call in the button handler above uses: it keeps
        // distinct interactions from cancelling one another. The
        // grabs also carry an explicit completion token, so any
        // forced teardown remains cleanup-only.
        let modifier_pan = matches!(self.session_lock, SessionLock::Unlocked)
            && self.exclusive_layer().is_none()
            && !self.seat.get_pointer().unwrap().is_grabbed()
            && self
                .config
                .input
                .touchpad
                .modifier_pan_fingers
                .is_some_and(|configured| configured == fingers)
            && self
                .config
                .pointer_modifier
                .is_held_by(self.held_modifiers());
        if let Some(completion) = modifier_pan
            .then(|| self.start_gesture_modifier_move())
            .flatten()
        {
            self.input.compositor_gesture = Some(CompositorGesture::ModifierMove {
                last_location: self.seat.get_pointer().unwrap().current_location(),
                completion,
            });
            return;
        }
        if self.ocean_swipe_begin(fingers) {
            return;
        }
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_swipe_begin(
            self,
            &GestureSwipeBeginEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: Event::time(&event),
                fingers,
            },
        );
    }

    pub(super) fn handle_gesture_swipe_update<I: InputBackend>(
        &mut self,
        event: I::GestureSwipeUpdateEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        let delta = BackendGestureSwipeUpdateEvent::delta(&event);
        let modifier_move_from = match &self.input.compositor_gesture {
            Some(CompositorGesture::ModifierMove { last_location, .. }) => Some(*last_location),
            _ => None,
        };
        if let Some(last_location) = modifier_move_from {
            let new_location = self.clamp_to_outputs(last_location + delta);
            if let Some(CompositorGesture::ModifierMove { last_location, .. }) =
                &mut self.input.compositor_gesture
            {
                *last_location = new_location;
            }
            let pointer = self.seat.get_pointer().unwrap();
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location: new_location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time: Event::time(&event),
                },
            );
            pointer.frame(self);
            return;
        }
        if matches!(
            self.input.compositor_gesture,
            Some(CompositorGesture::CanvasPan { .. })
        ) {
            self.ocean_swipe_update(delta, Event::time(&event));
            return;
        }
        if let Some(CompositorGesture::Scroll {
            output, workspace, ..
        }) = &self.input.compositor_gesture
        {
            let output = output.clone();
            let workspace = *workspace;
            self.update_scroll_gesture(&output, workspace, delta.x, delta.y);
            return;
        }
        let swim = if let Some(CompositorGesture::Swipe {
            swim,
            delta_x,
            delta_y,
            ..
        }) = &mut self.input.compositor_gesture
        {
            *delta_x += delta.x;
            *delta_y += delta.y;
            Some(*swim)
        } else {
            None
        };
        match swim {
            Some(true) => {
                self.run_swim_update(delta.x);
                return;
            }
            Some(false) => return,
            None => {}
        }
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_swipe_update(
            self,
            &GestureSwipeUpdateEvent {
                time: Event::time(&event),
                delta: BackendGestureSwipeUpdateEvent::delta(&event),
            },
        );
    }

    pub(super) fn handle_gesture_swipe_end<I: InputBackend>(
        &mut self,
        event: I::GestureSwipeEndEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        // Checked (and cleared) before the `.take()` below: that
        // call unconditionally clears `compositor_gesture` as a
        // side effect of evaluating its scrutinee, so a `ModifierMove`
        // left unhandled here would still get silently cleared,
        // leaking the grab it started forever (nothing else would
        // ever call `unset_grab` on it).
        if matches!(
            &self.input.compositor_gesture,
            Some(CompositorGesture::ModifierMove { .. })
        ) {
            let Some(CompositorGesture::ModifierMove { completion, .. }) =
                self.input.compositor_gesture.take()
            else {
                unreachable!();
            };
            if modifier_move_completed(
                GestureEndEvent::cancelled(&event),
                matches!(self.session_lock, SessionLock::Unlocked),
            ) {
                completion.mark_complete();
            }
            let pointer = self.seat.get_pointer().unwrap();
            let time = Event::time(&event);
            self.dispatch_ending_pointer_grab(&pointer, |state| {
                pointer.unset_grab(state, SERIAL_COUNTER.next_serial(), time);
            });
            return;
        }
        if matches!(
            self.input.compositor_gesture,
            Some(CompositorGesture::CanvasPan { .. })
        ) {
            self.ocean_swipe_end(GestureEndEvent::cancelled(&event));
            return;
        }
        if matches!(
            self.input.compositor_gesture,
            Some(CompositorGesture::Scroll { .. })
        ) {
            if let Some(CompositorGesture::Scroll {
                output,
                workspace,
                initial_offset,
            }) = self.input.compositor_gesture.take()
            {
                self.finish_scroll_gesture(
                    &output,
                    workspace,
                    initial_offset,
                    GestureEndEvent::cancelled(&event),
                );
            }
            return;
        }
        if let Some(CompositorGesture::Swipe {
            workspace_fallback,
            swim,
            delta_x,
            delta_y,
        }) = self.input.compositor_gesture.take()
        {
            if swim {
                let locked = !matches!(self.session_lock, SessionLock::Unlocked);
                let cancelled = GestureEndEvent::cancelled(&event) || locked;
                self.run_swim_release(cancelled);
                return;
            }
            if !GestureEndEvent::cancelled(&event)
                && matches!(self.session_lock, SessionLock::Unlocked)
            {
                let threshold = self
                    .config
                    .input
                    .touchpad
                    .workspace_swipe_distance
                    .unwrap_or(200.0)
                    .max(1.0);
                let direction = completed_swipe_direction(delta_x, delta_y, threshold);
                let action = direction.and_then(|direction| {
                    let touchpad = &self.config.input.touchpad;
                    match direction {
                        Direction::Left => touchpad.swipe_left.clone(),
                        Direction::Right => touchpad.swipe_right.clone(),
                        Direction::Up => touchpad.swipe_up.clone(),
                        Direction::Down => touchpad.swipe_down.clone(),
                    }
                });
                if let Some(action) = action {
                    self.run_action(action);
                } else if workspace_fallback {
                    self.run_workspace_swipe(delta_x, delta_y, threshold);
                }
            }
            return;
        }
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_swipe_end(
            self,
            &GestureSwipeEndEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: Event::time(&event),
                cancelled: GestureEndEvent::cancelled(&event),
            },
        );
    }
}
