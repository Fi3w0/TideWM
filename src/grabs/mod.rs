/// Replaces per-grab `PointerGrab::relative_motion` forwarding boilerplate.
/// A grab with custom behavior for `relative_motion` writes that method by
/// hand and omits this macro.
macro_rules! forward_relative_motion {
    () => {
        fn relative_motion(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            focus: Option<(
                smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
                smithay::utils::Point<f64, smithay::utils::Logical>,
            )>,
            event: &smithay::input::pointer::RelativeMotionEvent,
        ) {
            handle.relative_motion(data, focus, event);
        }
    };
}

/// Replaces per-grab `PointerGrab` forwarding boilerplate for `axis`, `frame`,
/// and the eight `gesture_*` methods. A grab with custom behavior for any of
/// these methods writes them by hand and omits this macro.
macro_rules! forward_pointer_events {
    () => {
        fn axis(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            details: smithay::input::pointer::AxisFrame,
        ) {
            handle.axis(data, details)
        }

        fn frame(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
        ) {
            handle.frame(data);
        }

        fn gesture_swipe_begin(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GestureSwipeBeginEvent,
        ) {
            handle.gesture_swipe_begin(data, event)
        }

        fn gesture_swipe_update(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GestureSwipeUpdateEvent,
        ) {
            handle.gesture_swipe_update(data, event)
        }

        fn gesture_swipe_end(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GestureSwipeEndEvent,
        ) {
            handle.gesture_swipe_end(data, event)
        }

        fn gesture_pinch_begin(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GesturePinchBeginEvent,
        ) {
            handle.gesture_pinch_begin(data, event)
        }

        fn gesture_pinch_update(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GesturePinchUpdateEvent,
        ) {
            handle.gesture_pinch_update(data, event)
        }

        fn gesture_pinch_end(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GesturePinchEndEvent,
        ) {
            handle.gesture_pinch_end(data, event)
        }

        fn gesture_hold_begin(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GestureHoldBeginEvent,
        ) {
            handle.gesture_hold_begin(data, event)
        }

        fn gesture_hold_end(
            &mut self,
            data: &mut $crate::Tide,
            handle: &mut smithay::input::pointer::PointerInnerHandle<'_, $crate::Tide>,
            event: &smithay::input::pointer::GestureHoldEndEvent,
        ) {
            handle.gesture_hold_end(data, event)
        }
    };
}

pub mod move_grab;
pub use move_grab::MoveSurfaceGrab;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// One-shot proof that a move grab reached a user-confirmed end rather than
/// being torn down by grab replacement, locking, surface loss, or backend
/// cancellation. Smithay deliberately gives `PointerGrab::unset` no reason,
/// so transactional drop effects must carry their own completion state.
#[derive(Clone, Debug, Default)]
pub(crate) struct GrabCompletion(Arc<AtomicBool>);

impl GrabCompletion {
    pub(crate) fn mark_complete(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub(crate) fn take_complete(&self) -> bool {
        self.0.swap(false, Ordering::Relaxed)
    }
}

pub mod ocean_pan_grab;
pub use ocean_pan_grab::OceanPanGrab;

pub mod ocean_tile_move_grab;
pub use ocean_tile_move_grab::OceanTileMoveGrab;

pub mod resize_grab;
pub use resize_grab::ResizeSurfaceGrab;

pub mod tile_resize_grab;
pub use tile_resize_grab::TileResizeGrab;

pub mod tile_move_grab;
pub use tile_move_grab::TileMoveGrab;

pub mod tile_window_resize_grab;
pub use tile_window_resize_grab::TileWindowResizeGrab;

pub mod cascade_resize_grab;
pub use cascade_resize_grab::CascadeResizeGrab;
pub mod scroll_resize_grab;
pub use scroll_resize_grab::{ScrollResizeGrab, ScrollResizeStart};

#[cfg(test)]
mod tests {
    use super::GrabCompletion;

    #[test]
    fn grab_completion_is_explicit_and_one_shot() {
        let completion = GrabCompletion::default();
        let observer = completion.clone();
        assert!(!completion.take_complete());
        observer.mark_complete();
        assert!(completion.take_complete());
        assert!(!observer.take_complete());
    }
}
