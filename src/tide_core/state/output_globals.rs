//! The `wl_output` global of each connected monitor.
//!
//! `Tide` owns the ids so that a monitor can leave the desktop (a mirror
//! target does) and come back with a fresh global, whichever backend
//! created it.

use std::time::Duration;

use smithay::{
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::backend::GlobalId,
    },
};

use super::Tide;

/// How long a removed output's disabled `wl_output` global stays bindable,
/// so clients that raced a bind still find it (niri uses the same).
const OUTPUT_GLOBAL_REMOVE_DELAY: Duration = Duration::from_secs(10);

impl Tide {
    /// Publishes `output` to clients and remembers the global.
    pub(crate) fn create_output_global(&mut self, output: &Output) -> GlobalId {
        let global = output.create_global::<Tide>(&self.display_handle);
        self.output_heads
            .mirrors
            .globals
            .insert(output.clone(), global.clone());
        global
    }

    /// The global of `output`, if it still has one. Whoever takes it
    /// retracts it.
    pub(crate) fn take_output_global(&mut self, output: &Output) -> Option<GlobalId> {
        self.output_heads.mirrors.globals.remove(output)
    }

    /// Retracts a removed output's `wl_output` global. Must run after every
    /// surface has left the output: a client that sees `global_remove`
    /// destroys its proxy, and a later `wl_surface.leave` naming it reaches
    /// the client as a null object (kitty/glfw segfaults on that). Disabling
    /// stops new binds and tells clients now; removal follows after a delay.
    pub(crate) fn retract_output_global(&mut self, global: GlobalId) {
        self.display_handle.disable_global::<Tide>(global.clone());
        let remover = self.display_handle.clone();
        let delayed = global.clone();
        let scheduled = self.loop_handle.insert_source(
            Timer::from_duration(OUTPUT_GLOBAL_REMOVE_DELAY),
            move |_, _, _| {
                remover.remove_global::<Tide>(delayed.clone());
                TimeoutAction::Drop
            },
        );
        if let Err(err) = scheduled {
            tracing::warn!(%err, "Failed to schedule wl_output global removal; removing now");
            self.display_handle.remove_global::<Tide>(global);
        }
    }
}
