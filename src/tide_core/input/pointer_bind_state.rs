//! Pure click/drag/release state machine for pointer-button binds.
//!
//! One bound button can be pending at a time. The press is consumed when any
//! bind matches; motion past a threshold turns the press into a drag (and
//! cancels the click); the release runs the click and release actions. The
//! machine reads no clock and no compositor state, so `input/pointer_bind.rs`
//! owns every real-world check (session lock, modals, grabs, constraints).

/// The actions bound to one button and modifier set, one slot per flag.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Armed<A> {
    pub click: Option<A>,
    pub drag: Option<A>,
    pub release: Option<A>,
}

impl<A> Default for Armed<A> {
    fn default() -> Self {
        Self {
            click: None,
            drag: None,
            release: None,
        }
    }
}

impl<A> Armed<A> {
    pub(crate) fn is_empty(&self) -> bool {
        self.click.is_none() && self.drag.is_none() && self.release.is_none()
    }
}

#[derive(Debug)]
struct Pending<A> {
    button: u32,
    origin: (f64, f64),
    armed: Armed<A>,
    moved: bool,
    drag_fired: bool,
}

/// Tracks the single bound button that is currently held.
#[derive(Debug)]
pub(crate) struct PointerBindMachine<A> {
    pending: Option<Pending<A>>,
}

impl<A> Default for PointerBindMachine<A> {
    fn default() -> Self {
        Self { pending: None }
    }
}

impl<A: Clone> PointerBindMachine<A> {
    /// A button press with the binds that match it. Returns `true` when the
    /// press is consumed: something is armed and no other bound button is
    /// already held.
    pub(crate) fn press(&mut self, button: u32, pos: (f64, f64), armed: Armed<A>) -> bool {
        if armed.is_empty() || self.pending.is_some() {
            return false;
        }
        self.pending = Some(Pending {
            button,
            origin: pos,
            armed,
            moved: false,
            drag_fired: false,
        });
        true
    }

    /// Pointer motion. The first time the pointer ends strictly more than
    /// `threshold` logical pixels from where the press landed, the click is
    /// off and the drag action (if any) is returned, once.
    pub(crate) fn motion(&mut self, pos: (f64, f64), threshold: f64) -> Option<A> {
        let pending = self.pending.as_mut()?;
        if pending.moved {
            return None;
        }
        let (dx, dy) = (pos.0 - pending.origin.0, pos.1 - pending.origin.1);
        if (dx * dx + dy * dy).sqrt() <= threshold {
            return None;
        }
        pending.moved = true;
        let action = pending.armed.drag.clone();
        pending.drag_fired = action.is_some();
        action
    }

    /// The release of `button`. `None` when that button is not the pending
    /// one (the release is not ours). Otherwise the actions to run in order:
    /// the click if the pointer never left the threshold, then the release.
    pub(crate) fn release(&mut self, button: u32) -> Option<Vec<A>> {
        if self.pending.as_ref()?.button != button {
            return None;
        }
        let pending = self.pending.take()?;
        let mut actions = Vec::new();
        if !pending.moved {
            actions.extend(pending.armed.click);
        }
        actions.extend(pending.armed.release);
        Some(actions)
    }

    /// Drops the pending press without firing anything. Returns its button so
    /// the caller can swallow the paired release.
    pub(crate) fn cancel(&mut self) -> Option<u32> {
        self.pending.take().map(|pending| pending.button)
    }

    pub(crate) fn pending_button(&self) -> Option<u32> {
        self.pending.as_ref().map(|pending| pending.button)
    }

    /// Where the pending press landed.
    pub(crate) fn origin(&self) -> Option<(f64, f64)> {
        self.pending.as_ref().map(|pending| pending.origin)
    }

    pub(crate) fn drag_fired(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.drag_fired)
    }
}

#[cfg(test)]
#[path = "pointer_bind_state_tests.rs"]
mod tests;
