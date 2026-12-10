//! Opening, closing and picking in the live overview.
//!
//! The overview is a mode of the scene the backends already draw: while it is
//! up, `render_placements` hands out the scaled rows instead of the desktop.
//! Nothing here moves a window. A pick is a plain workspace switch plus a
//! focus, which is why it works the same under Classic and Scroll.

use std::time::Instant;

use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::{KeyboardFocusTarget, SessionLock, Tide};
use crate::config::OverviewMode;
use crate::tide_core::overview::{
    model::{CardRef, OverviewScene},
    motion::SpringParams,
    session::LiveOverview,
};

impl Tide {
    /// Whether the overview owns what `output` draws right now.
    pub(crate) fn live_overview_owns(&self, output: &Output) -> bool {
        matches!(self.session_lock, SessionLock::Unlocked)
            && self
                .live_overview
                .as_ref()
                .is_some_and(|overview| overview.output == output.name())
    }

    /// Whether an open overview draws `surface` as a card, so a held-back
    /// window should keep getting its paced frame callbacks.
    pub(crate) fn overview_shows(&self, surface: &WlSurface) -> bool {
        let Some(overview) = self.live_overview.as_ref() else {
            return false;
        };
        self.spatial.workspaces.layout.output_of(surface) == Some(overview.output.as_str())
            || self.overview_shows_parked(surface, &overview.output)
            || self
                .spatial
                .workspaces
                .floating_workspace
                .get(surface)
                .is_some_and(|tag| tag.output == overview.output)
    }

    /// While the overview is up it owns the keyboard: a layer surface (a bar,
    /// a launcher) that held it lets go, so it sees a leave and nothing typed
    /// for the overview. The layer's own request stays on record, so closing
    /// the overview returns the keyboard to it if it still exists and still
    /// wants it. A window's focus is left alone, and so is a locked session.
    pub(super) fn overview_takes_keyboard(
        &self,
        target: KeyboardFocusTarget,
    ) -> KeyboardFocusTarget {
        let open = matches!(self.session_lock, SessionLock::Unlocked)
            && (self.ocean_overview.is_some()
                || self
                    .live_overview
                    .as_ref()
                    .is_some_and(|overview| !overview.closing));
        match target {
            KeyboardFocusTarget::Layer(_) if open => KeyboardFocusTarget::None,
            other => other,
        }
    }

    /// The Exclusive layer that keeps the keyboard, unless it stepped aside
    /// for a picked window. A yield ends once that layer is gone or another
    /// Exclusive layer is in charge.
    pub(super) fn exclusive_layer_in_charge(&mut self) -> Option<smithay::desktop::LayerSurface> {
        let layer = self.exclusive_layer();
        if layer.as_ref().map(|layer| layer.wl_surface()) != self.input.yielded_exclusive.as_ref() {
            self.input.yielded_exclusive = None;
        }
        layer.filter(|_| self.input.yielded_exclusive.is_none())
    }

    fn overview_spring_params(&self) -> SpringParams {
        let curve = self.config.overview.curve;
        SpringParams {
            mass: curve.mass,
            stiffness: curve.stiffness,
            damping: curve.damping,
        }
    }

    /// The scene at this instant, with the zoom and the row focus sampled
    /// from their springs.
    pub(crate) fn overview_scene_now(&self, output: &Output) -> Option<OverviewScene> {
        let overview = self.live_overview.as_ref()?;
        let now = Instant::now();
        self.overview_scene(output, overview.progress(now), overview.focus_row(now))
    }

    /// Whether `toggle-overview` goes to the live overview: the rows are on
    /// and run under this engine, or one is up already (a spread needs no
    /// `live`, and a bare toggle must close it, not open the schematic over it).
    pub(crate) fn toggles_live_overview(&self) -> bool {
        (self.config.overview.live && self.live_overview_supported())
            || self.live_overview.is_some()
    }

    /// `toggle-overview` with `overview { live = true }`.
    pub(crate) fn toggle_live_overview(&mut self) {
        if self.live_overview.as_ref().is_some_and(|o| !o.closing) {
            self.close_overview();
        } else if let Err(reason) = self.open_overview() {
            tracing::debug!(reason, "Live overview did not open");
        }
    }

    /// Opens the overview on the primary output. With `live = false` this is
    /// the old schematic overview, unchanged.
    pub(crate) fn open_overview(&mut self) -> Result<(), &'static str> {
        self.open_overview_as(OverviewMode::Rows)
    }

    /// Opens the overview in `mode`. The rows need `overview { live = true }`
    /// and give way to the schematic overview without it; the spread is asked
    /// for by name and needs no switch. Under Ocean both fall back to the
    /// schematic overview. An overview already open in another mode is
    /// replaced.
    pub(crate) fn open_overview_as(&mut self, mode: OverviewMode) -> Result<(), &'static str> {
        if (mode == OverviewMode::Rows && !self.config.overview.live)
            || !self.live_overview_supported()
        {
            // Ocean keeps the schematic overview.
            if self.overview.is_none() {
                self.toggle_overview();
            }
            return Ok(());
        }
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return Err("the session is locked");
        }
        let now = Instant::now();
        if let Some(overview) = self.live_overview.as_mut() {
            if overview.mode == mode {
                if overview.closing {
                    overview.set_closing(false, now);
                    self.reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
                    self.emit_overview_changed();
                    self.request_redraw();
                }
                return Ok(());
            }
            self.live_overview = None;
        }
        let Some(output) = self.primary_output() else {
            return Err("no output");
        };
        let name = output.name();
        self.overview = None;
        // Only the deck's own picker closes. Parked windows stay parked, and
        // the rows show them.
        self.close_depth_deck();
        let workspaces = self.overview_workspaces(&name);
        let active = self.spatial.workspaces.layout.active_workspace(&name);
        let row = workspaces.iter().position(|w| *w == active).unwrap_or(0);
        let animated = self.config.animations.enabled;
        self.live_overview = Some(
            LiveOverview::new(
                name.clone(),
                self.overview_spring_params(),
                active,
                row as f64,
                animated,
                now,
            )
            .with_mode(mode),
        );
        self.select_initial_overview_card(&output);
        // Clients stop seeing the pointer while the rows are up.
        // A layer surface that held the keyboard lets go of it.
        self.overview_release_pointer_focus();
        self.reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
        self.emit_overview_changed();
        self.request_redraw();
        Ok(())
    }

    /// The focused window's card, or the first card of the current row.
    fn select_initial_overview_card(&mut self, output: &Output) {
        let Some(scene) = self.overview_scene_now(output) else {
            return;
        };
        let focused = self.focused_window_surface();
        let active = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output.name());
        let card = scene
            .cards
            .iter()
            .find(|card| Some(&card.surface) == focused.as_ref())
            .or_else(|| scene.cards.iter().find(|card| card.workspace == active));
        if let (Some(card), Some(overview)) = (card, self.live_overview.as_mut()) {
            overview.selected = Some(CardRef {
                output: output.name(),
                surface: card.surface.clone(),
            });
            overview.workspace = card.workspace;
        }
    }

    /// Starts the zoom back to the desktop, staying on the current workspace.
    pub(crate) fn close_overview(&mut self) {
        if self.live_overview.is_none() {
            if self.overview.is_some() {
                self.toggle_overview();
            }
            return;
        }
        self.begin_overview_close();
    }

    /// Switches to `workspace`, focuses `surface` when there is one, and
    /// zooms the picked row up to the desktop.
    pub(crate) fn pick_overview(&mut self, workspace: u32, surface: Option<WlSurface>) {
        let Some(output) = self
            .live_overview
            .as_ref()
            .and_then(|overview| self.output_by_name(&overview.output))
        else {
            return;
        };
        // A pick always focuses the window, so an Exclusive layer that held
        // the keyboard steps aside first. Escape never gets here, and the
        // layer gets the keyboard back on that close.
        self.input.yielded_exclusive = surface
            .as_ref()
            .and_then(|_| self.exclusive_layer())
            .map(|layer| layer.wl_surface().clone());
        // Closing first marks the switch below as the overview's own.
        self.begin_overview_close();
        self.switch_workspace_immediate(&output, workspace);
        let Some(surface) = surface else {
            return;
        };
        // A parked window comes back through the Depth Deck's own pick, which
        // also focuses it.
        if !self.recall_parked_window(&surface) {
            self.focus_window(Some(surface), SERIAL_COUNTER.next_serial());
        }
    }

    fn begin_overview_close(&mut self) {
        let now = Instant::now();
        if let Some(overview) = self.live_overview.as_mut() {
            if overview.closing {
                return;
            }
            overview.set_closing(true, now);
            overview.hovered = None;
        } else {
            return;
        }
        // The keyboard goes back to where it was.
        self.reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
        self.emit_overview_changed();
        self.tick_live_overview();
        self.request_redraw();
    }

    /// Once per frame, before the scene is read: ends a finished close and
    /// drops an overview that can no longer run.
    pub(crate) fn tick_live_overview(&mut self) {
        let Some(overview) = self.live_overview.as_ref() else {
            return;
        };
        // A reload may have retuned the spring.
        overview.set_params(self.overview_spring_params());
        overview.advance(Instant::now());
        // Anything but a pick that switches workspaces under the rows ends
        // them: the scene they show is no longer the desktop's.
        let switched = !overview.closing
            && (self
                .spatial
                .workspaces
                .layout
                .active_workspace(&overview.output)
                != overview.desktop_workspace
                || self
                    .render
                    .motion
                    .pending_workspace_transitions
                    .contains_key(&overview.output));
        let alive = self.output_by_name(&overview.output).is_some()
            && (self.config.overview.live || overview.mode == OverviewMode::Spread)
            && self.live_overview_supported()
            && !switched
            && matches!(self.session_lock, SessionLock::Unlocked);
        if !alive || overview.finished(Instant::now()) {
            self.live_overview = None;
            self.reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
            self.emit_overview_changed();
            self.queue_pointer_focus_refresh();
            self.request_redraw();
        }
    }

    /// Whether the overview wants another frame.
    pub(crate) fn live_overview_needs_frame(&self) -> bool {
        self.live_overview
            .as_ref()
            .is_some_and(LiveOverview::needs_frame)
    }

    /// Makes a clicked point mean something: a card picks its window, an
    /// empty row picks its workspace, anywhere else closes the overview.
    pub(crate) fn overview_click(&mut self, location: Point<f64, Logical>) {
        let Some((workspace, surface)) = self.overview_target_at(location) else {
            self.close_overview();
            return;
        };
        self.pick_overview(workspace, surface);
    }

    /// The workspace and window under `location`, if any row is.
    pub(crate) fn overview_target_at(
        &self,
        location: Point<f64, Logical>,
    ) -> Option<(u32, Option<WlSurface>)> {
        let overview = self.live_overview.as_ref()?;
        let output = self.output_by_name(&overview.output)?;
        let scene = self.overview_scene_now(&output)?;
        let point =
            Point::<i32, Logical>::from((location.x.floor() as i32, location.y.floor() as i32));
        if let Some(card) = scene.cards.iter().find(|card| card.visible.contains(point)) {
            return Some((card.workspace, Some(card.surface.clone())));
        }
        scene
            .rows
            .iter()
            .find(|row| row.rect.contains(point))
            .map(|row| (row.workspace, None))
    }
}
