//! Depth: the background-window screensaver. A mapped window that goes
//! `depth.after` without focus or input falls asleep; focus, a click (or
//! hover, with `wake = hover`) or keyboard focus wakes it at once.
//!
//! One timestamp and a flag are kept per mapped toplevel. The looks reuse
//! existing render paths: the cover is the window-border shader filling
//! the window's own rounded shape, `desaturate` is a uniform on the
//! rounded-surface shader, and `image` is the shared depth artwork.

use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{element::Id, gles::GlesPixelProgram, utils::CommitCounter},
    utils::{Physical, Rectangle},
};

use crate::config::{BorderConfig, BorderPlacement, DepthConfig, RoundingConfig};

/// Black wash over a sleeping window for `dim` and `last-frame`.
pub const DIM_ALPHA: f32 = 0.45;

pub fn asleep_after(elapsed: Duration, cfg: &DepthConfig) -> bool {
    cfg.enabled && elapsed >= Duration::from_millis(cfg.sink_after_ms as u64)
}

pub struct WindowDepth {
    last_attention: Instant,
    asleep: bool,
    pub id: Id,
    pub artwork_id: Id,
    pub commit: CommitCounter,
}

impl WindowDepth {
    pub fn new() -> Self {
        Self {
            last_attention: Instant::now(),
            asleep: false,
            id: Id::new(),
            artwork_id: Id::new(),
            commit: CommitCounter::default(),
        }
    }

    pub fn asleep(&self) -> bool {
        self.asleep
    }

    /// `0` awake, `1` asleep; the `depth-changed` event's `tier`.
    pub fn tier(&self) -> u8 {
        u8::from(self.asleep)
    }

    /// Direct attention: restart the clock. `true` when this woke it.
    pub fn note_attention(&mut self) -> bool {
        self.last_attention = Instant::now();
        self.set_asleep(false)
    }

    /// `keep_awake` is ongoing attention (focus) or a busy client: the
    /// clock stays fresh and the window stays awake.
    pub fn update(&mut self, cfg: &DepthConfig, keep_awake: bool) -> bool {
        if keep_awake {
            self.last_attention = Instant::now();
        }
        let wanted = !keep_awake && asleep_after(self.last_attention.elapsed(), cfg);
        self.set_asleep(wanted)
    }

    pub fn reset_disabled(&mut self) -> bool {
        self.set_asleep(false)
    }

    pub fn visual_changed(&mut self) {
        self.commit.increment();
    }

    fn set_asleep(&mut self, asleep: bool) -> bool {
        if self.asleep == asleep {
            return false;
        }
        self.asleep = asleep;
        self.commit.increment();
        true
    }

    #[cfg(test)]
    pub(crate) fn backdate(&mut self, by: Duration) {
        self.last_attention -= by;
    }
}

/// A fill of the window's rounded shape, drawn with the border shader so it
/// follows exactly the path, `radius_offset` and antialiasing of the
/// window's own border: an `Inside` border wide enough to leave no hole.
#[allow(clippy::too_many_arguments)]
pub fn cover_fill(
    id: &Id,
    window: Rectangle<i32, Physical>,
    scale: f64,
    program: GlesPixelProgram,
    rounding: &RoundingConfig,
    border: &BorderConfig,
    from: [f32; 4],
    to: [f32; 4],
) -> crate::decoration::BorderElement {
    let mut rounding = rounding.clone();
    if !rounding.enabled {
        rounding.radii = [0.0; 4];
    }
    let fill = BorderConfig {
        width: window.size.w.max(window.size.h).max(1) as f32 / scale.max(0.01) as f32,
        placement: BorderPlacement::Inside,
        inactive_from: from,
        inactive_to: to,
        inactive_opacity: 1.0,
        animate: false,
        pulse_amount: 0.0,
        ..border.clone()
    };
    crate::decoration::BorderElement::new(
        &id.namespaced(2),
        window,
        scale,
        program,
        &rounding,
        &fill,
        false,
        false,
        0.0,
    )
}

/// The corner radii of [`cover_fill`] in physical pixels, for clipping the
/// artwork to the same shape.
pub fn cover_radii(rounding: &RoundingConfig, border: &BorderConfig, scale: f64) -> [f32; 4] {
    let radii = if rounding.enabled {
        rounding.radii
    } else {
        [0.0; 4]
    };
    let px = scale as f32;
    radii.map(|radius| (radius * px + border.radius_offset * px).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(after: u32) -> DepthConfig {
        DepthConfig {
            enabled: true,
            sink_after_ms: after,
            ..DepthConfig::default()
        }
    }

    #[test]
    fn window_falls_asleep_once_after_the_delay() {
        let cfg = cfg(100);
        assert!(!asleep_after(Duration::from_millis(99), &cfg));
        assert!(asleep_after(Duration::from_millis(100), &cfg));
        assert!(asleep_after(Duration::from_secs(86_400), &cfg));
        let off = DepthConfig {
            enabled: false,
            ..cfg
        };
        assert!(!asleep_after(Duration::from_secs(20), &off));
    }

    #[test]
    fn kept_awake_window_never_sleeps_and_refreshes_its_clock() {
        let cfg = cfg(10);
        let mut depth = WindowDepth::new();
        depth.backdate(Duration::from_secs(1));
        assert!(depth.update(&cfg, false));
        assert!(depth.asleep());
        assert_eq!(depth.tier(), 1);

        assert!(depth.update(&cfg, true));
        assert!(!depth.asleep());
        // Attention restarts the clock, not just the state.
        assert!(!depth.update(&cfg, false));
        assert!(!depth.asleep());
    }
}
