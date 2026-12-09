//! One open overview: which output, how far the zoom has gone, what is
//! selected and what the pointer is over.
//!
//! The springs sit in `Cell`s because the scene is read through `&Tide` by
//! the backends, the capture path and hit testing, and each read has to see
//! the spring at the time of the read.

use std::{cell::Cell, time::Instant};

use smithay::backend::renderer::element::solid::SolidColorBuffer;

use super::{
    model::{CardRef, Phase},
    motion::{SpringParams, SpringState},
    title_cache::TitleCache,
};
use crate::config::OverviewMode;

pub(crate) struct LiveOverview {
    pub(crate) output: String,
    /// Rows of workspaces, or the flat spread of every window.
    pub(crate) mode: OverviewMode,
    progress: Cell<SpringState>,
    /// The fractional row the stack scrolls to. Glides when the selection
    /// moves to another row.
    focus: Cell<SpringState>,
    pub(crate) closing: bool,
    pub(crate) selected: Option<CardRef>,
    /// The workspace the selection sits in, even when that row has no card.
    pub(crate) workspace: u32,
    /// The workspace the real desktop showed when the overview opened. A
    /// different one while the overview is up means something else switched
    /// workspaces, and the overview steps aside.
    pub(crate) desktop_workspace: u32,
    pub(crate) hovered: Option<CardRef>,
    /// Set by a pointer move, cleared by a key: whichever spoke last owns
    /// the highlight, so a parked pointer does not fight the keyboard.
    pub(crate) pointer_leads: bool,
    /// Whether the open and close zoom runs at all. Off (animations
    /// disabled) the overview appears and disappears at once.
    pub(crate) animated: bool,
    /// The dim's fill, kept between frames so an unchanged dim reports no
    /// damage.
    pub(crate) dim: Option<SolidColorBuffer>,
    /// Fills for the pin marks, three per pinned card.
    pub(crate) pin_buffers: Vec<SolidColorBuffer>,
    /// The spread's title lines.
    pub(crate) titles: TitleCache,
}

impl LiveOverview {
    pub(crate) fn new(
        output: String,
        params: SpringParams,
        workspace: u32,
        focus_row: f64,
        animated: bool,
        now: Instant,
    ) -> Self {
        let mut progress = SpringState::new(params, 0.0);
        if animated {
            progress.retarget(1.0, now);
        } else {
            progress.snap(1.0);
        }
        let mut focus = SpringState::new(params, focus_row);
        focus.snap(focus_row);
        Self {
            output,
            mode: OverviewMode::Rows,
            progress: Cell::new(progress),
            focus: Cell::new(focus),
            closing: false,
            selected: None,
            workspace,
            desktop_workspace: workspace,
            hovered: None,
            pointer_leads: false,
            animated,
            dim: None,
            pin_buffers: Vec::new(),
            titles: TitleCache::default(),
        }
    }

    pub(crate) fn with_mode(mut self, mode: OverviewMode) -> Self {
        self.mode = mode;
        self
    }

    /// Zoom progress at `now`: 0 is the desktop, 1 is fully open. Can pass
    /// 1 only if the configured spring is underdamped.
    pub(crate) fn progress(&self, now: Instant) -> f64 {
        let mut spring = self.progress.get();
        spring.advance(now);
        self.progress.set(spring);
        spring.position()
    }

    pub(crate) fn focus_row(&self, now: Instant) -> f64 {
        let mut spring = self.focus.get();
        spring.advance(now);
        self.focus.set(spring);
        spring.position()
    }

    /// Sends the zoom to open or closed. The spring keeps its speed, so a
    /// close during the open bends back without a jump.
    pub(crate) fn set_closing(&mut self, closing: bool, now: Instant) {
        self.closing = closing;
        let target = if closing { 0.0 } else { 1.0 };
        let mut spring = self.progress.get();
        if self.animated {
            spring.retarget(target, now);
        } else {
            spring.snap(target);
        }
        self.progress.set(spring);
    }

    pub(crate) fn glide_focus_to(&self, row: f64, now: Instant) {
        let mut spring = self.focus.get();
        if self.animated {
            spring.retarget(row, now);
        } else {
            spring.snap(row);
        }
        self.focus.set(spring);
    }

    pub(crate) fn set_params(&self, params: SpringParams) {
        for cell in [&self.progress, &self.focus] {
            let mut spring = cell.get();
            spring.set_params(params);
            cell.set(spring);
        }
    }

    /// Moves both springs to `now`, so `needs_frame` is true to the clock
    /// even when no frame was drawn in between.
    pub(crate) fn advance(&self, now: Instant) {
        self.progress(now);
        self.focus_row(now);
    }

    /// Whether either spring still wants frames.
    pub(crate) fn needs_frame(&self) -> bool {
        self.progress.get().running() || self.focus.get().running()
    }

    /// A closing overview is done once the zoom has landed on the desktop.
    pub(crate) fn finished(&self, now: Instant) -> bool {
        self.closing && {
            self.progress(now);
            self.progress.get().settled() && self.progress.get().position() <= 0.0
        }
    }

    pub(crate) fn phase(&self, now: Instant) -> Phase {
        self.progress(now);
        let spring = self.progress.get();
        if self.closing {
            Phase::Closing
        } else if spring.settled() {
            Phase::Open
        } else {
            Phase::Opening
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const PARAMS: SpringParams = SpringParams {
        mass: 1.0,
        stiffness: 800.0,
        damping: 56.6,
    };

    fn open(animated: bool, now: Instant) -> LiveOverview {
        LiveOverview::new("out".into(), PARAMS, 2, 1.0, animated, now)
    }

    #[test]
    fn opening_runs_from_zero_to_one() {
        let t0 = Instant::now();
        let overview = open(true, t0);
        assert_eq!(overview.progress(t0), 0.0);
        assert_eq!(overview.phase(t0), Phase::Opening);
        assert!(overview.needs_frame());
        let mid = overview.progress(t0 + Duration::from_millis(80));
        assert!(mid > 0.0 && mid < 1.0);
        let end = overview.progress(t0 + Duration::from_secs(2));
        assert_eq!(end, 1.0);
        assert_eq!(overview.phase(t0 + Duration::from_secs(2)), Phase::Open);
        assert!(!overview.needs_frame());
    }

    #[test]
    fn without_animation_it_is_open_at_once_and_closes_at_once() {
        let t0 = Instant::now();
        let mut overview = open(false, t0);
        assert_eq!(overview.progress(t0), 1.0);
        assert!(!overview.needs_frame());
        overview.set_closing(true, t0);
        assert!(overview.finished(t0));
        assert!(!overview.needs_frame());
    }

    #[test]
    fn closing_during_the_open_bends_back_without_a_jump() {
        let t0 = Instant::now();
        let mut overview = open(true, t0);
        let t1 = t0 + Duration::from_millis(70);
        let before = overview.progress(t1);
        overview.set_closing(true, t1);
        let after = overview.progress(t1);
        assert!((before - after).abs() < 1e-9);
        assert!(!overview.finished(t1));
        assert!(overview.finished(t1 + Duration::from_secs(2)));
    }

    #[test]
    fn the_focus_row_glides_to_a_new_row() {
        let t0 = Instant::now();
        let overview = open(true, t0);
        assert_eq!(overview.focus_row(t0), 1.0);
        overview.glide_focus_to(3.0, t0);
        let mid = overview.focus_row(t0 + Duration::from_millis(60));
        assert!(mid > 1.0 && mid < 3.0);
        assert_eq!(overview.focus_row(t0 + Duration::from_secs(2)), 3.0);
    }

    #[test]
    fn a_parked_overview_is_not_finished() {
        let t0 = Instant::now();
        let overview = open(true, t0);
        assert!(!overview.finished(t0 + Duration::from_secs(5)));
    }
}
