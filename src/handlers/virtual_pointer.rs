//! `zwlr_virtual_pointer_v1` handling.
//!
//! A virtual pointer (wayvnc, a remote-input tool) is handled like a real
//! mouse: its motion, buttons and scroll go through `process_input_event`,
//! so binds, grabs, pointer locks, idle activity and the session lock see
//! exactly the same events. It differs from one in a few ways:
//!
//! - Smithay buffers axis requests until the client's `frame`, so one scroll
//!   reaches the shared input path as a single `PointerAxis` event.
//! - Absolute motion is mapped onto the output the client attached to its
//!   pointer when it named one and that output still exists, via
//!   `MappedInputDevice::configured_output` in `tide_core/input.rs`; without
//!   one it falls back to the same first-output placement as an unconfigured
//!   device.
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
