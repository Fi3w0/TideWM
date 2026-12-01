//! Buffer lifetimes and KMS bookkeeping around the async page-flip path.
//!
//! The async path in `async_flip.rs` changes the CRTC behind Smithay's
//! `DrmCompositor`: it flips client buffers onto the primary plane and moves
//! the cursor plane with the legacy ioctl. This module tracks the two things
//! that must stay right when control goes back to `DrmCompositor`:
//!
//! - Every buffer KMS may still scan out stays alive. An async flip in
//!   flight stays pending until its own VBlank, the frame on screen stays
//!   current, and on a handoff it moves to a hold that lives until
//!   `DrmCompositor`'s next VBlank has replaced it.
//! - Whether KMS diverged from what `DrmCompositor` last committed. A
//!   `DrmCompositor` frame always sends the full state of every plane it
//!   uses (Smithay's `build_planes`), so a queued handoff frame resyncs KMS.
//!   Only a handoff frame `DrmCompositor` finds empty leaves the divergence
//!   in place; the caller then resets `DrmCompositor` and draws again.
//!   Resetting only in that case keeps Smithay's `reset_state` (which leaks
//!   a mode blob and misreads `VRR_ENABLED` on this revision) off the
//!   common exit path.
//! - How long an async frame has been on screen while `DrmCompositor` still
//!   owns the client buffer of the arming frame. Smithay releases that
//!   buffer only when its next frame lands, so a client with two buffers
//!   (one on screen, one held there) cannot draw again. When the client has
//!   sent nothing new for a while, the caller hands off to one synchronous
//!   frame, which releases it.
//!
//! Generic over the frame type so the rules are tested without a DRM fd.

use std::time::{Duration, Instant};

pub(crate) struct ScanoutHandoff<F, T> {
    /// Async flip submitted and not yet completed, with the data its VBlank
    /// hands back (presentation feedback).
    pending: Option<(F, T)>,
    /// The last async frame KMS completed a flip to.
    current: Option<F>,
    /// The frame on screen when control went back to `DrmCompositor`.
    hold: Option<F>,
    /// KMS shows something `DrmCompositor` did not commit.
    diverged: bool,
    /// When KMS last completed an async flip. While set, the client buffer
    /// of the arming frame is off screen but still owned by `DrmCompositor`.
    async_shown_at: Option<Instant>,
}

impl<F, T> Default for ScanoutHandoff<F, T> {
    fn default() -> Self {
        Self {
            pending: None,
            current: None,
            hold: None,
            diverged: false,
            async_shown_at: None,
        }
    }
}

impl<F, T> ScanoutHandoff<F, T> {
    pub(crate) fn flip_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// An async flip to `frame` was accepted by KMS.
    pub(crate) fn flip_submitted(&mut self, frame: F, data: T) {
        self.pending = Some((frame, data));
        self.diverged = true;
    }

    /// The cursor plane was moved outside `DrmCompositor`, or may have been.
    pub(crate) fn cursor_moved(&mut self) {
        self.diverged = true;
    }

    /// A VBlank arrived. Returns the flip's data when it completed an async
    /// flip; `None` means the VBlank belongs to `DrmCompositor`.
    pub(crate) fn on_async_vblank(&mut self, now: Instant) -> Option<T> {
        let (frame, data) = self.pending.take()?;
        // The completed flip replaced whatever was held on screen.
        self.hold = None;
        self.current = Some(frame);
        self.async_shown_at = Some(now);
        Some(data)
    }

    /// `DrmCompositor`'s own frame reached the screen, so nothing the async
    /// path flipped is scanned out anymore.
    pub(crate) fn on_compositor_vblank(&mut self) {
        self.hold = None;
        self.async_shown_at = None;
    }

    /// Control goes back to `DrmCompositor` for a synchronous frame. The
    /// frame on screen is held until that frame's VBlank. An async flip
    /// still in flight stays pending so its VBlank is recognised.
    pub(crate) fn hand_off(&mut self) {
        if let Some(current) = self.current.take() {
            self.hold = Some(current);
        }
        self.async_shown_at = None;
    }

    /// Time left before an armed output with no new client buffer should
    /// hand off to release the arming buffer `DrmCompositor` holds: `None`
    /// while no async frame is on screen (that buffer is the one shown),
    /// zero once `window` has passed since the last async flip completed.
    pub(crate) fn release_due_in(&self, window: Duration, now: Instant) -> Option<Duration> {
        let shown_at = self.async_shown_at?;
        Some(window.saturating_sub(now.saturating_duration_since(shown_at)))
    }

    /// A `DrmCompositor` frame was queued. It carries the full state of
    /// every plane it uses, so KMS matches `DrmCompositor` again.
    pub(crate) fn compositor_frame_queued(&mut self) {
        self.diverged = false;
    }

    /// The handoff frame came out empty. Returns whether KMS still differs
    /// from `DrmCompositor`, in which case the caller must reset it and
    /// draw again. Clears the flag so the reset happens once.
    pub(crate) fn take_divergence(&mut self) -> bool {
        std::mem::take(&mut self.diverged)
    }

    /// The output's mode is about to change. Same as a handoff: the frame
    /// on screen and any flip in flight stay alive until KMS has replaced
    /// them, and the divergence stays recorded in case the mode is rolled
    /// back before `DrmCompositor` commits.
    pub(crate) fn mode_changed(&mut self) {
        self.hand_off();
    }

    /// Full teardown after the CRTC was cleared or the session paused,
    /// when nothing of ours can be on screen anymore.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    type Handoff = ScanoutHandoff<Rc<u32>, &'static str>;

    fn frame(id: u32) -> (Rc<u32>, Rc<u32>) {
        let frame = Rc::new(id);
        (Rc::clone(&frame), frame)
    }

    fn alive(probe: &Rc<u32>) -> bool {
        Rc::strong_count(probe) > 1
    }

    #[test]
    fn handoff_holds_the_scanned_out_frame_until_the_compositor_vblank() {
        let mut handoff = Handoff::default();
        let (probe_a, a) = frame(10);
        let (probe_b, b) = frame(11);
        handoff.flip_submitted(a, "a");
        assert_eq!(handoff.on_async_vblank(Instant::now()), Some("a"));
        handoff.flip_submitted(b, "b");
        assert!(handoff.flip_pending());
        assert_eq!(handoff.on_async_vblank(Instant::now()), Some("b"));
        assert!(
            !alive(&probe_a),
            "a left the screen when b's flip completed"
        );
        assert!(alive(&probe_b));

        handoff.hand_off();
        handoff.hand_off();
        assert!(
            alive(&probe_b),
            "held while DrmCompositor's frame is queued"
        );
        assert_eq!(
            handoff.on_async_vblank(Instant::now()),
            None,
            "next VBlank is not ours"
        );
        handoff.on_compositor_vblank();
        assert!(!alive(&probe_b));
    }

    #[test]
    fn mode_change_keeps_the_frame_on_screen_and_the_flip_in_flight() {
        let mut handoff = Handoff::default();
        let (probe_a, a) = frame(1);
        let (probe_b, b) = frame(2);
        handoff.flip_submitted(a, "a");
        handoff.on_async_vblank(Instant::now());
        handoff.flip_submitted(b, "b");

        handoff.mode_changed();
        assert!(
            alive(&probe_a),
            "still scanned out until the flip to b lands"
        );
        assert!(alive(&probe_b), "KMS is still flipping to b");
        assert_eq!(
            handoff.on_async_vblank(Instant::now()),
            Some("b"),
            "the in-flight flip's VBlank still belongs to the async path"
        );
        assert!(!alive(&probe_a));

        handoff.hand_off();
        handoff.compositor_frame_queued();
        handoff.on_compositor_vblank();
        assert!(!alive(&probe_b));
    }

    #[test]
    fn divergence_survives_until_a_compositor_frame_resyncs_kms() {
        let mut handoff = Handoff::default();
        assert!(
            !handoff.take_divergence(),
            "nothing flipped, nothing to reset"
        );

        let (_, a) = frame(1);
        handoff.flip_submitted(a, "a");
        handoff.on_async_vblank(Instant::now());
        handoff.hand_off();
        // A rolled-back mode switch or a handoff that renders nothing must
        // still see that KMS shows a frame DrmCompositor never committed.
        handoff.mode_changed();
        assert!(handoff.take_divergence());
        assert!(!handoff.take_divergence(), "reset once");

        handoff.cursor_moved();
        handoff.hand_off();
        handoff.compositor_frame_queued();
        assert!(
            !handoff.take_divergence(),
            "a queued frame sent every plane DrmCompositor uses"
        );
    }

    #[test]
    fn idle_client_gets_the_arming_buffer_back_after_the_window() {
        let window = Duration::from_millis(20);
        let start = Instant::now();
        let mut handoff = Handoff::default();
        // Armed, nothing flipped yet: the buffer DrmCompositor holds is the
        // one on screen, so there is nothing to give back.
        assert_eq!(handoff.release_due_in(window, start), None);

        let (_, a) = frame(1);
        handoff.flip_submitted(a, "a");
        assert_eq!(handoff.release_due_in(window, start), None);
        handoff.on_async_vblank(start);
        assert_eq!(
            handoff.release_due_in(window, start + Duration::from_millis(5)),
            Some(Duration::from_millis(15))
        );
        assert_eq!(
            handoff.release_due_in(window, start + Duration::from_millis(25)),
            Some(Duration::ZERO)
        );

        // A newer flip restarts the window.
        let (_, b) = frame(2);
        handoff.flip_submitted(b, "b");
        handoff.on_async_vblank(start + Duration::from_millis(25));
        assert_eq!(
            handoff.release_due_in(window, start + Duration::from_millis(30)),
            Some(Duration::from_millis(15))
        );

        // Once control is back with DrmCompositor, it owns the frame shown.
        handoff.hand_off();
        assert_eq!(handoff.release_due_in(window, start), None);
        let (_, c) = frame(3);
        handoff.flip_submitted(c, "c");
        handoff.on_async_vblank(start);
        handoff.on_compositor_vblank();
        assert_eq!(handoff.release_due_in(window, start), None);
    }

    #[test]
    fn reset_drops_everything() {
        let mut handoff = Handoff::default();
        let (probe_a, a) = frame(1);
        let (probe_b, b) = frame(2);
        handoff.flip_submitted(a, "a");
        handoff.on_async_vblank(Instant::now());
        handoff.hand_off();
        handoff.flip_submitted(b, "b");
        handoff.reset();
        assert!(!alive(&probe_a) && !alive(&probe_b));
        assert!(!handoff.flip_pending());
        assert!(!handoff.take_divergence());
    }
}
