//! Bounded native render counters. Durations measure CPU-side work and waits,
//! not GPU execution time. Each live output owns one aggregate, with no logs
//! or allocation per sample.

use std::{collections::BTreeMap, time::Duration};

use serde::Serialize;

use super::async_flip::AsyncExitReason;
use smithay::{
    backend::{
        drm::DrmDevice,
        renderer::element::{Element, Id, Kind},
    },
    reexports::drm::{Device, DriverCapability},
    utils::{Physical, Rectangle, Scale},
};

/// Capabilities advertised by the scanout device. A plane commit may still
/// fail for a particular buffer or output state.
#[derive(Clone, Copy, Serialize)]
pub(crate) struct NativeDrmCapabilities {
    atomic_modesetting: bool,
    legacy_async_page_flip: Option<bool>,
    atomic_async_page_flip: Option<bool>,
}

impl NativeDrmCapabilities {
    pub(crate) fn probe(device: &DrmDevice) -> Self {
        let supports = |capability| {
            device
                .get_driver_capability(capability)
                .ok()
                .map(|value| value != 0)
        };
        Self {
            atomic_modesetting: device.is_atomic(),
            legacy_async_page_flip: supports(DriverCapability::ASyncPageFlip),
            atomic_async_page_flip: supports(DriverCapability::AtomicASyncPageFlip),
        }
    }

    pub(crate) fn supports_atomic_async_flip(self) -> bool {
        self.atomic_modesetting && self.atomic_async_page_flip == Some(true)
    }
}

/// Why a fullscreen window's surface could not be handed to the display as
/// it is. Mirrors the conditions Smithay's `DrmCompositor` applies before it
/// tries the primary plane; computed only for frames with a fullscreen window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScanoutBlocker {
    /// Nothing TideWM draws stands in the way; the rest is the driver's test.
    Clear,
    /// Another element is drawn above the window on this output; the index
    /// of the first one in the front-to-back element list.
    ElementAbove(usize),
    /// The window's buffer has transparency and no opaque region covering it.
    NotOpaque,
    /// The window's surface does not cover the whole output.
    NotCovering,
    /// The fullscreen window has no surface element in this frame.
    Missing,
}

/// Skip the cursor only when Smithay actually assigned it to its own plane.
pub(crate) fn scanout_blocker<E: Element>(
    elements: &[E],
    target: &Id,
    output: Rectangle<i32, Physical>,
    scale: Scale<f64>,
    cursor_on_plane: Option<&Id>,
) -> ScanoutBlocker {
    let mut above = None;
    for (index, element) in elements.iter().enumerate() {
        if cursor_on_plane == Some(element.id()) && element.kind() == Kind::Cursor {
            continue;
        }
        let geometry = element.geometry(scale);
        if geometry
            .intersection(output)
            .is_none_or(|area| area.is_empty())
        {
            continue;
        }
        if element.id() != target {
            above.get_or_insert(index);
            continue;
        }
        if let Some(index) = above {
            return ScanoutBlocker::ElementAbove(index);
        }
        if !geometry.contains_rect(output) {
            return ScanoutBlocker::NotCovering;
        }
        let opaque = element.opaque_regions(scale);
        let uncovered = Rectangle::subtract_rects_many_in_place(
            vec![Rectangle::from_size(geometry.size)],
            opaque.iter().copied(),
        );
        return if uncovered.is_empty() {
            ScanoutBlocker::Clear
        } else {
            ScanoutBlocker::NotOpaque
        };
    }
    ScanoutBlocker::Missing
}

#[derive(Default, Serialize)]
pub(crate) struct StageTime {
    samples: u64,
    total_ns: u64,
    max_ns: u64,
}

impl StageTime {
    fn record(&mut self, duration: Duration) {
        let ns = duration.as_nanos().min(u64::MAX as u128) as u64;
        self.samples = self.samples.saturating_add(1);
        self.total_ns = self.total_ns.saturating_add(ns);
        self.max_ns = self.max_ns.max(ns);
    }
}

#[derive(Default)]
pub(crate) struct RenderSample {
    pub scene: Duration,
    pub backdrops: Duration,
    pub render: Duration,
    pub queue: Option<Duration>,
    pub fence_wait: Option<Duration>,
    pub total: Duration,
    pub primary_scanout: bool,
    pub cursor_plane: bool,
    pub async_flip: bool,
    pub async_flip_failed: bool,
    /// Set when an armed async scanout went back to `DrmCompositor`.
    pub async_exit: Option<AsyncExitReason>,
    /// The cursor plane was moved beside an async flip, or the move failed.
    pub cursor_move: bool,
    pub cursor_move_failed: bool,
    pub cursor_move_ioctl: Option<Duration>,
    pub needs_sync: bool,
    pub fence_present: bool,
    pub fence_exportable: bool,
    pub submitted: bool,
    pub empty: bool,
    pub failed: bool,
    /// Set on frames whose output has a fullscreen window.
    pub fullscreen: Option<ScanoutBlocker>,
    /// What the first element above the fullscreen window is, when one is.
    pub fullscreen_above: Option<String>,
    pub scanout_format_unsupported: bool,
    pub scanout_test_failed: bool,
    /// This output's own animation asked for the next frame.
    pub animation_rearm: bool,
}

#[derive(Default, Serialize)]
pub(crate) struct OutputRenderStats {
    frames: u64,
    submitted: u64,
    empty: u64,
    failed: u64,
    primary_scanout: u64,
    cursor_plane: u64,
    async_flip: u64,
    async_flip_failed: u64,
    /// Estimated-VBlank timers after an empty frame that found nothing to
    /// render, so the output went idle without another empty frame.
    estimated_vblank_idle: u64,
    /// Frames after which this output's own scene still animated, so it
    /// re-armed itself; and redraw wakeups that named this output. Frames
    /// beyond both came from an earlier request still in flight.
    animation_rearms: u64,
    redraw_requests: u64,
    /// Armed async scanout frames that went back to a synchronous
    /// `DrmCompositor` frame, by reason. `async_flip_failed` counts DRM
    /// rejections separately.
    async_exit_cursor_moved: u64,
    async_exit_cursor_image: u64,
    async_exit_other: u64,
    /// Cursor-plane moves done with the legacy ioctl to stay in async mode,
    /// and attempts that failed and fell back to a synchronous frame.
    cursor_move: u64,
    cursor_move_failed: u64,
    needs_sync: u64,
    fence_present: u64,
    fence_exportable: u64,
    /// Frames with a fullscreen window, and what kept each off the primary
    /// plane. `fullscreen_clear` frames that still were not scanned out were
    /// refused by the format check or the driver's plane test below.
    fullscreen_frames: u64,
    fullscreen_clear: u64,
    fullscreen_element_above: u64,
    fullscreen_not_opaque: u64,
    fullscreen_not_covering: u64,
    fullscreen_missing: u64,
    /// `fullscreen_element_above` frames by what was on top (a layer
    /// namespace, a window app_id or a TideWM element type).
    fullscreen_above_by: BTreeMap<String, u64>,
    scanout_format_unsupported: u64,
    scanout_test_failed: u64,
    backdrop_rendered: u64,
    backdrop_skipped: u64,
    shader_chain_updates: u64,
    scene: StageTime,
    backdrops: StageTime,
    render: StageTime,
    queue: StageTime,
    fence_wait: StageTime,
    total: StageTime,
    /// Time spent in the legacy cursor move ioctl.
    cursor_move_ioctl: StageTime,
}

impl OutputRenderStats {
    pub fn record_backdrops(&mut self, rendered: usize, skipped: usize) {
        self.backdrop_rendered = self.backdrop_rendered.saturating_add(rendered as u64);
        self.backdrop_skipped = self.backdrop_skipped.saturating_add(skipped as u64);
    }

    pub fn record_idle_estimated_vblank(&mut self) {
        self.estimated_vblank_idle = self.estimated_vblank_idle.saturating_add(1);
    }

    pub fn record_redraw_request(&mut self) {
        self.redraw_requests = self.redraw_requests.saturating_add(1);
    }

    pub fn record_shader_updates(&mut self, updates: u64) {
        self.shader_chain_updates = self.shader_chain_updates.saturating_add(updates);
    }

    pub fn record(&mut self, sample: RenderSample) {
        self.frames = self.frames.saturating_add(1);
        for (counter, occurred) in [
            (&mut self.submitted, sample.submitted),
            (&mut self.empty, sample.empty),
            (&mut self.failed, sample.failed),
            (&mut self.primary_scanout, sample.primary_scanout),
            (&mut self.cursor_plane, sample.cursor_plane),
            (&mut self.async_flip, sample.async_flip),
            (&mut self.async_flip_failed, sample.async_flip_failed),
            (&mut self.cursor_move, sample.cursor_move),
            (&mut self.cursor_move_failed, sample.cursor_move_failed),
            (&mut self.needs_sync, sample.needs_sync),
            (&mut self.fence_present, sample.fence_present),
            (&mut self.fence_exportable, sample.fence_exportable),
        ] {
            *counter = counter.saturating_add(u64::from(occurred));
        }
        if let Some(reason) = sample.async_exit {
            let counter = match reason {
                AsyncExitReason::CursorMoved => &mut self.async_exit_cursor_moved,
                AsyncExitReason::CursorImage => &mut self.async_exit_cursor_image,
                AsyncExitReason::Other => &mut self.async_exit_other,
            };
            *counter = counter.saturating_add(1);
        }
        if let Some(blocker) = sample.fullscreen {
            self.fullscreen_frames = self.fullscreen_frames.saturating_add(1);
            let counter = match blocker {
                ScanoutBlocker::Clear => &mut self.fullscreen_clear,
                ScanoutBlocker::ElementAbove(_) => &mut self.fullscreen_element_above,
                ScanoutBlocker::NotOpaque => &mut self.fullscreen_not_opaque,
                ScanoutBlocker::NotCovering => &mut self.fullscreen_not_covering,
                ScanoutBlocker::Missing => &mut self.fullscreen_missing,
            };
            *counter = counter.saturating_add(1);
        }
        if let Some(label) = sample.fullscreen_above {
            // Bounded: a handful of element types and clients in practice.
            const MAX_LABELS: usize = 32;
            let key = if self.fullscreen_above_by.contains_key(&label)
                || self.fullscreen_above_by.len() < MAX_LABELS
            {
                label
            } else {
                "other".to_owned()
            };
            let count = self.fullscreen_above_by.entry(key).or_default();
            *count = count.saturating_add(1);
        }
        self.scanout_format_unsupported = self
            .scanout_format_unsupported
            .saturating_add(u64::from(sample.scanout_format_unsupported));
        self.scanout_test_failed = self
            .scanout_test_failed
            .saturating_add(u64::from(sample.scanout_test_failed));
        self.animation_rearms = self
            .animation_rearms
            .saturating_add(u64::from(sample.animation_rearm));
        self.scene.record(sample.scene);
        self.backdrops.record(sample.backdrops);
        self.render.record(sample.render);
        self.total.record(sample.total);
        if let Some(duration) = sample.queue {
            self.queue.record(duration);
        }
        if let Some(duration) = sample.fence_wait {
            self.fence_wait.record(duration);
        }
        if let Some(duration) = sample.cursor_move_ioctl {
            self.cursor_move_ioctl.record(duration);
        }
    }
}

/// Native maintenance timer wakes. `animated_outputs` sums, over ticks, the
/// outputs that were pacing their own animation at that tick.
#[derive(Default, Serialize)]
pub(crate) struct MaintenanceStats {
    ticks: u64,
    animation_active_ticks: u64,
    animated_outputs: u64,
}

impl MaintenanceStats {
    pub fn record_tick(&mut self, animation_active: bool, animated_outputs: usize) {
        self.ticks = self.ticks.saturating_add(1);
        self.animation_active_ticks = self
            .animation_active_ticks
            .saturating_add(u64::from(animation_active));
        self.animated_outputs = self
            .animated_outputs
            .saturating_add(animated_outputs as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanout_blocker_names_what_is_in_the_way() {
        use smithay::backend::renderer::{
            element::{solid::SolidColorRenderElement, Kind},
            utils::CommitCounter,
        };
        let output = Rectangle::from_size((1920, 1080).into());
        let solid = |size: (i32, i32), alpha: f32| {
            SolidColorRenderElement::new(
                Id::new(),
                Rectangle::from_size(size.into()),
                CommitCounter::default(),
                [0.0, 0.0, 0.0, alpha],
                Kind::Unspecified,
            )
        };
        let scale = Scale::from(1.0);
        let game = solid((1920, 1080), 1.0);
        let wallpaper = solid((1920, 1080), 1.0);
        let target = game.id().clone();
        let check = |elements: &[SolidColorRenderElement], target: &Id| {
            scanout_blocker(elements, target, output, scale, None)
        };
        // Whatever sits below an opaque full-output window is not a blocker.
        assert_eq!(
            check(&[game.clone(), wallpaper.clone()], &target),
            ScanoutBlocker::Clear
        );
        let toast = solid((300, 80), 1.0);
        assert_eq!(
            check(&[toast, game.clone(), wallpaper.clone()], &target),
            ScanoutBlocker::ElementAbove(0)
        );
        // A cursor that fell back to primary-plane composition still blocks.
        let cursor = || {
            SolidColorRenderElement::new(
                Id::new(),
                Rectangle::from_size((24, 24).into()),
                CommitCounter::default(),
                [1.0, 1.0, 1.0, 1.0],
                Kind::Cursor,
            )
        };
        let with_cursor = [cursor(), game.clone(), wallpaper.clone()];
        assert_eq!(
            check(&with_cursor, &target),
            ScanoutBlocker::ElementAbove(0)
        );
        assert_eq!(
            scanout_blocker(
                &with_cursor,
                &target,
                output,
                scale,
                Some(with_cursor[0].id())
            ),
            ScanoutBlocker::Clear
        );
        let two_cursors = [cursor(), cursor(), game];
        assert_eq!(
            scanout_blocker(
                &two_cursors,
                &target,
                output,
                scale,
                Some(two_cursors[0].id())
            ),
            ScanoutBlocker::ElementAbove(1)
        );
        let translucent = solid((1920, 1080), 0.5);
        assert_eq!(
            check(std::slice::from_ref(&translucent), translucent.id()),
            ScanoutBlocker::NotOpaque
        );
        let small = solid((1280, 720), 1.0);
        assert_eq!(
            check(std::slice::from_ref(&small), small.id()),
            ScanoutBlocker::NotCovering
        );
        assert_eq!(check(&[wallpaper], &target), ScanoutBlocker::Missing);
    }

    #[test]
    fn async_exits_are_counted_by_reason() {
        let mut stats = OutputRenderStats::default();
        for reason in [
            Some(AsyncExitReason::CursorMoved),
            Some(AsyncExitReason::CursorMoved),
            Some(AsyncExitReason::CursorImage),
            Some(AsyncExitReason::Other),
            None,
        ] {
            stats.record(RenderSample {
                async_exit: reason,
                ..Default::default()
            });
        }
        assert_eq!(stats.async_exit_cursor_moved, 2);
        assert_eq!(stats.async_exit_cursor_image, 1);
        assert_eq!(stats.async_exit_other, 1);
        assert_eq!(stats.frames, 5);
    }

    #[test]
    fn rearms_and_requests_are_counted_apart_from_frames() {
        let mut stats = OutputRenderStats::default();
        stats.record_redraw_request();
        stats.record(RenderSample::default());
        stats.record(RenderSample {
            animation_rearm: true,
            ..Default::default()
        });
        assert_eq!(stats.frames, 2);
        assert_eq!(stats.animation_rearms, 1);
        assert_eq!(stats.redraw_requests, 1);
        let mut maintenance = MaintenanceStats::default();
        maintenance.record_tick(false, 0);
        maintenance.record_tick(true, 1);
        assert_eq!(maintenance.ticks, 2);
        assert_eq!(maintenance.animation_active_ticks, 1);
        assert_eq!(maintenance.animated_outputs, 1);
    }

    #[test]
    fn cursor_moves_record_count_failures_and_ioctl_time() {
        let mut stats = OutputRenderStats::default();
        stats.record(RenderSample {
            cursor_move: true,
            cursor_move_ioctl: Some(Duration::from_micros(40)),
            async_flip: true,
            ..Default::default()
        });
        stats.record(RenderSample {
            cursor_move_failed: true,
            cursor_move_ioctl: Some(Duration::from_micros(900)),
            async_exit: Some(AsyncExitReason::CursorMoved),
            ..Default::default()
        });
        // A failed plane check never reaches the ioctl.
        stats.record(RenderSample {
            cursor_move_failed: true,
            async_exit: Some(AsyncExitReason::CursorMoved),
            ..Default::default()
        });
        assert_eq!(stats.cursor_move, 1);
        assert_eq!(stats.cursor_move_failed, 2);
        assert_eq!(stats.cursor_move_ioctl.samples, 2);
        assert_eq!(stats.cursor_move_ioctl.total_ns, 940_000);
        assert_eq!(stats.cursor_move_ioctl.max_ns, 900_000);
        assert_eq!(stats.async_exit_cursor_moved, 2);
    }

    #[test]
    fn required_sync_without_a_fence_is_not_reported_as_a_gpu_wait() {
        let mut stats = OutputRenderStats::default();
        stats.record(RenderSample {
            needs_sync: true,
            submitted: true,
            total: Duration::from_micros(200),
            ..Default::default()
        });
        stats.record(RenderSample {
            needs_sync: true,
            fence_present: true,
            fence_wait: Some(Duration::from_micros(150)),
            empty: true,
            ..Default::default()
        });
        assert_eq!(stats.needs_sync, 2);
        assert_eq!(stats.fence_present, 1);
        assert_eq!(stats.fence_wait.samples, 1);
        assert_eq!(stats.fence_wait.total_ns, 150_000);
        assert_eq!(stats.submitted, 1);
        assert_eq!(stats.empty, 1);
    }
}
