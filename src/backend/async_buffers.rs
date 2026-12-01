//! Whether a tearing client can run out of buffers because of the one
//! `DrmCompositor` keeps from the arming frame.
//!
//! During async flips that buffer is off screen but not released, and one
//! more buffer is on screen. A client with three or more live buffers still
//! has one to draw into, so it never needs the held buffer back. A client
//! that has shown only two can stall waiting for it, and only those get the
//! release timer in `udev_async_release.rs`. Counting across armed sessions
//! matters: a slow game re-arms after every release, so one session rarely
//! shows all of its buffers.
//!
//! Generic over the surface and buffer handles so it is tested without a
//! Wayland display.

/// Distinct live buffers seen at once that prove the client has a spare.
const SPARE_BUFFERS: usize = 3;

pub(crate) struct ClientBuffers<S, B> {
    surface: Option<S>,
    /// Distinct buffers the surface showed recently, oldest first.
    seen: Vec<B>,
}

impl<S, B> Default for ClientBuffers<S, B> {
    fn default() -> Self {
        Self {
            surface: None,
            seen: Vec::new(),
        }
    }
}

impl<S: PartialEq, B: PartialEq> ClientBuffers<S, B> {
    /// `surface` showed `buffer`, by arming or by an async flip. Buffers the
    /// client destroyed (`is_alive` false) no longer count, so a swapchain
    /// rebuilt with fewer images is judged again.
    pub(crate) fn note(&mut self, surface: S, buffer: B, is_alive: impl Fn(&B) -> bool) {
        if self.surface.as_ref() != Some(&surface) {
            self.surface = Some(surface);
            self.seen.clear();
        }
        self.seen.retain(|seen| is_alive(seen));
        if !self.seen.contains(&buffer) {
            if self.seen.len() == SPARE_BUFFERS {
                self.seen.remove(0);
            }
            self.seen.push(buffer);
        }
    }

    /// Whether the client may be waiting for the held arming buffer: it has
    /// not shown enough live buffers to prove it has a spare.
    pub(crate) fn can_starve(&self, is_alive: impl Fn(&B) -> bool) -> bool {
        self.seen.iter().filter(|seen| is_alive(seen)).count() < SPARE_BUFFERS
    }

    pub(crate) fn clear(&mut self) {
        self.surface = None;
        self.seen.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alive(_: &u32) -> bool {
        true
    }

    #[test]
    fn slow_triple_buffered_game_is_never_starved_after_its_third_buffer() {
        let mut buffers = ClientBuffers::<&str, u32>::default();
        // Arms on buffer 1, flips 2: may still have only two buffers.
        buffers.note("game", 1, alive);
        buffers.note("game", 2, alive);
        assert!(buffers.can_starve(alive));
        // The release re-arms on 2, then the game flips 3. From here on no
        // more synchronous release frames, across later arm sessions too.
        buffers.note("game", 2, alive);
        buffers.note("game", 3, alive);
        assert!(!buffers.can_starve(alive));
        for buffer in [1, 2, 3, 1, 2, 3] {
            buffers.note("game", buffer, alive);
            assert!(!buffers.can_starve(alive));
        }
    }

    #[test]
    fn stalled_double_buffered_client_still_gets_its_buffer_back() {
        let mut buffers = ClientBuffers::<&str, u32>::default();
        for buffer in [1, 2, 2, 1, 1, 2, 2, 1] {
            buffers.note("client", buffer, alive);
            assert!(buffers.can_starve(alive));
        }
    }

    #[test]
    fn a_new_surface_or_destroyed_buffers_start_over() {
        let mut buffers = ClientBuffers::<&str, u32>::default();
        for buffer in [1, 2, 3] {
            buffers.note("game", buffer, alive);
        }
        assert!(!buffers.can_starve(alive));
        buffers.note("other", 1, alive);
        assert!(buffers.can_starve(alive));

        for buffer in [1, 2, 3] {
            buffers.note("game", buffer, alive);
        }
        // The swapchain was rebuilt with two new images.
        let rebuilt = |buffer: &u32| *buffer >= 10;
        assert!(buffers.can_starve(rebuilt));
        buffers.note("game", 10, rebuilt);
        buffers.note("game", 11, rebuilt);
        assert!(buffers.can_starve(rebuilt));

        buffers.clear();
        assert!(buffers.can_starve(alive));
    }
}
