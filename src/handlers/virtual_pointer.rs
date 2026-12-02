//! `zwlr_virtual_pointer_v1` handling.
//!
//! A virtual pointer (wayvnc, a remote-input tool) is handled like a real
//! mouse: its motion, buttons and scroll go through `process_input_event`,
//! so binds, idle activity and the session lock see the same events. It
//! differs from one in a few ways:
//!
//! - Smithay buffers axis requests until the client's `frame`, so one scroll
//!   reaches the shared input path as a single `PointerAxis` event.
//! - `MappedInputDevice::configured_output` in `tide_core/input.rs` returns
//!   the output the client attached to its pointer. Absolute motion is
//!   mapped onto it when it still exists, else onto the first physical
//!   output like an unconfigured device; relative motion is clamped to it,
//!   or to the whole layout when none is attached.
//! - Like any absolute device, absolute motion does not check pointer
//!   constraints (locks and confinement), which relative motion does.
//! - Buttons the client left held are released when the pointer object is
//!   destroyed, the way libinput releases an unplugged mouse.

use smithay::{
    backend::input::InputEvent,
    wayland::virtual_pointer::{VirtualPointerBackend, VirtualPointerHandler},
};

use crate::Tide;

impl VirtualPointerHandler for Tide {
    fn process_virtual_pointer_event(&mut self, event: InputEvent<VirtualPointerBackend>) {
        self.process_input_event(event);
    }
}
