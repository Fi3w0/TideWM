//! The frame rate a screencast offers and paces at.
//!
//! A stream offers PipeWire a framerate range up to the refresh rate of the
//! output it shows, optionally lowered by `screencast { max_fps }`. The client
//! picks a rate inside that range; the producer then never triggers faster
//! than the negotiated rate, the output refresh or the configured cap.
//! Everything here is plain arithmetic so it is tested without PipeWire.

use std::{
    num::NonZeroU32,
    sync::atomic::{AtomicU32, Ordering},
};

use smithay::output::Output;

/// Rate used when the output's refresh is unknown.
pub(super) const FALLBACK_FPS: u32 = 30;

/// Cap set by the compositor thread from `screencast { max_fps }`; 0 is
/// "no cap". Stream start-up runs on DBus worker threads that cannot see the
/// compositor's config, so the value crosses the thread boundary here.
static CONFIGURED_MAX_FPS: AtomicU32 = AtomicU32::new(0);

/// Publishes the configured cap for streams started from now on.
pub(crate) fn set_configured_max_fps(cap: Option<u32>) {
    CONFIGURED_MAX_FPS.store(cap.unwrap_or(0), Ordering::Relaxed);
}

fn configured_max_fps() -> Option<u32> {
    Some(CONFIGURED_MAX_FPS.load(Ordering::Relaxed)).filter(|cap| *cap > 0)
}

/// The output's live refresh in millihertz, `None` when it has no usable mode.
pub(crate) fn output_refresh_mhz(output: &Output) -> Option<u32> {
    output
        .current_mode()
        .and_then(|mode| u32::try_from(mode.refresh).ok())
        .filter(|refresh| *refresh > 0)
}

/// A PipeWire fraction as plain numbers, so the maths needs no SPA types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rate {
    pub(super) num: u32,
    pub(super) denom: u32,
}

impl Rate {
    /// Millihertz, rounded down so a rate is never exceeded. `None` for the
    /// "variable" fraction (zero numerator or denominator).
    fn millihertz(self) -> Option<u32> {
        if self.num == 0 || self.denom == 0 {
            return None;
        }
        let mhz = u64::from(self.num) * 1000 / u64::from(self.denom);
        NonZeroU32::new(u32::try_from(mhz).unwrap_or(u32::MAX)).map(NonZeroU32::get)
    }
}

/// What one stream offers and its ceiling, fixed when the stream starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StreamRate {
    /// Highest rate the producer will ever trigger at.
    limit_mhz: NonZeroU32,
    /// Whole frames per second offered as the top of the range.
    offered_fps: u32,
}

impl StreamRate {
    /// Rate for a source whose output refreshes at `refresh_mhz`, using the
    /// configured cap.
    pub(super) fn for_refresh(refresh_mhz: Option<u32>) -> Self {
        Self::new(refresh_mhz, configured_max_fps())
    }

    pub(super) fn new(refresh_mhz: Option<u32>, cap_fps: Option<u32>) -> Self {
        let cap_fps = cap_fps.filter(|cap| *cap > 0);
        let known = refresh_mhz.filter(|refresh| *refresh > 0);
        let mut limit = known.unwrap_or(FALLBACK_FPS * 1000);
        if let Some(cap) = cap_fps {
            limit = limit.min(cap.saturating_mul(1000));
        }
        // Offer whole frames per second, rounded up: a client asking for
        // "60" on a 59.95 Hz output must still find 60 inside the range.
        // Pacing stays at the real refresh through `limit_mhz`.
        let mut offered_fps = limit.div_ceil(1000).max(1);
        if let Some(cap) = cap_fps {
            offered_fps = offered_fps.min(cap);
        }
        Self {
            limit_mhz: NonZeroU32::new(limit).unwrap_or(NonZeroU32::MIN),
            offered_fps,
        }
    }

    /// Top of the offered range, in frames per second.
    pub(super) fn offered_fps(self) -> u32 {
        self.offered_fps
    }

    /// Producer rate in millihertz after negotiation: the client's choice,
    /// never above the limit. `framerate` is the negotiated fraction and
    /// `max_framerate` the negotiated ceiling; a variable (zero) `framerate`
    /// defers to the ceiling, and with neither the limit applies.
    pub(super) fn pace_mhz(self, framerate: Rate, max_framerate: Rate) -> NonZeroU32 {
        let limit = self.limit_mhz.get();
        let chosen = framerate
            .millihertz()
            .or_else(|| max_framerate.millihertz())
            .map_or(limit, |mhz| mhz.min(limit));
        NonZeroU32::new(chosen).unwrap_or(self.limit_mhz)
    }

    /// Pacing before any format has been negotiated.
    pub(super) fn initial_pace_mhz(self) -> NonZeroU32 {
        self.limit_mhz
    }
}

#[cfg(test)]
#[path = "stream_rate_tests.rs"]
mod tests;
