//! Opening, closing and picking in the Ocean overview.
//!
//! The overview moves nothing in the world. It sends the output's camera out
//! to a view that holds every window, lets the user type to find one, and
//! then either sends the camera back (Escape) or focuses the window and
//! frames it (Enter, a click). The windows are drawn by the same placements
//! as ever, so they stay live.

use std::time::Duration;

use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::SERIAL_COUNTER,
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

use super::{SessionLock, Tide};
use crate::tide_core::ocean_overview::{
    find::{self, Entry},
    fit,
    session::OceanOverview,
};

/// A client's title and app id, each cut to the bytes the finder compares.
fn client_names(surface: &WlSurface) -> (String, String) {
    with_states(surface, |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok());
        let name = |name: Option<&String>| {
            name.map(|name| find::bounded(name).to_string())
                .unwrap_or_default()
        };
        match data.as_ref() {
            Some(data) => (name(data.title.as_ref()), name(data.app_id.as_ref())),
            None => Default::default(),
        }
    })
}

impl Tide {
    /// Whether the Ocean overview draws `output`.
    pub(crate) fn ocean_overview_owns(&self, output: &Output) -> bool {
        matches!(self.session_lock, SessionLock::Unlocked)
            && self
                .ocean_overview
                .as_ref()
                .is_some_and(|overview| overview.output == output.name())
    }

    /// How long the camera takes to zoom out and back. Zero with animations
    /// off, so the overview appears and disappears at once.
    fn ocean_overview_duration(&self) -> Duration {
        if self.config.animations.enabled {
            Duration::from_millis(self.config.ocean.camera_animation_ms)
        } else {
            Duration::ZERO
        }
    }

    /// Every window `output` shows with what the finder needs, front to back.
    pub(crate) fn ocean_overview_entries(&self, output: &str) -> (Vec<WlSurface>, Vec<Entry>) {
        self.spatial
            .ocean
            .windows_on_output(output, self.config.gaps, self.config.bsp_split_bias)
            .into_iter()
            .map(|(surface, rect)| {
                let (title, app_id) = client_names(&surface);
                (
                    surface,
                    Entry {
                        title,
                        app_id,
                        rect,
                    },
                )
            })
            .unzip()
    }

    /// `ocean-overview`: opens the overview, or closes it back to where the
    /// camera was. `Err` is why it did not open.
    pub(crate) fn toggle_ocean_overview(&mut self) -> Result<(), &'static str> {
        if self.ocean_overview.is_some() {
            self.close_ocean_overview(true);
            return Ok(());
        }
        self.open_ocean_overview()
    }

    fn open_ocean_overview(&mut self) -> Result<(), &'static str> {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return Err("the Ocean overview needs the Ocean engine");
        }
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return Err("the session is locked");
        }
        if self.region_pick.is_some() || self.screencast_picker_open() {
            return Err("another picker is open");
        }
        if !self.config.ocean.zoom_enabled {
            return Err("ocean { zoom_enabled = false } turns off the zoom it needs");
        }
        let Some(output) = self.primary_output() else {
            return Err("no output");
        };
        let name = output.name();
        let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
            return Err("no output");
        };
        self.overview = None;
        self.spatial.ocean.ensure_camera(&name);
        let restore = self.spatial.ocean.camera_target(&name);
        let (surfaces, entries) = self.ocean_overview_entries(&name);
        let rects: Vec<_> = entries.iter().filter_map(|entry| entry.rect).collect();
        let focused = self.focused_window_surface();
        let current = focused
            .as_ref()
            .and_then(|focused| surfaces.iter().position(|surface| surface == focused));
        let ranks = find::ranks("", &entries);
        let selected = find::best(&ranks, current).and_then(|index| surfaces.get(index));
        let mut overview = OceanOverview::new(name.clone(), restore);
        overview.selected = selected.cloned();
        overview.matching = surfaces.clone();
        self.ocean_overview = Some(overview);
        if let Some(view) = fit::fit_all(
            &rects,
            viewport,
            f64::from(self.config.ocean.overview.padding),
            restore.zoom,
        ) {
            let duration = self.ocean_overview_duration();
            self.spatial.ocean.set_view(&name, view, duration);
        }
        self.overview_release_pointer_focus();
        self.reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
        self.emit_overview_changed();
        self.request_redraw();
        Ok(())
    }

    /// Ends the overview. With `restore` the camera goes back to where it
    /// was when the overview opened.
    pub(crate) fn close_ocean_overview(&mut self, restore: bool) {
        let duration = self.ocean_overview_duration();
        self.close_ocean_overview_over(restore, duration);
    }

    /// Ends the overview before an engine switch, with the camera back at
    /// once: the switch reads the camera, and it must not read the zoomed-out
    /// one.
    pub(crate) fn close_ocean_overview_at_once(&mut self) {
        self.close_ocean_overview_over(true, Duration::ZERO);
    }

    fn close_ocean_overview_over(&mut self, restore: bool, duration: Duration) {
        let Some(overview) = self.ocean_overview.take() else {
            return;
        };
        if restore && self.ocean_overview_can_move_camera(&overview.output) {
            self.spatial
                .ocean
                .set_view(&overview.output, overview.restore, duration);
        }
        self.reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
        self.emit_overview_changed();
        self.queue_pointer_focus_refresh();
        self.request_redraw();
    }

    /// Whether `output` still has an Ocean camera to send somewhere.
    fn ocean_overview_can_move_camera(&self, output: &str) -> bool {
        self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && self.output_by_name(output).is_some()
    }

    /// Focuses the selected window, ends the overview and frames the window
    /// at the zoom the camera had before. With nothing selected, or a window
    /// that is gone, it ends like Escape.
    pub(crate) fn pick_ocean_overview(&mut self) {
        let Some(overview) = self.ocean_overview.as_ref() else {
            return;
        };
        let Some(surface) = overview.selected.clone() else {
            // Nothing matches: Enter has nothing to pick, and the overview
            // stays so the query can be fixed.
            return;
        };
        let (output, restore) = (overview.output.clone(), overview.restore);
        if !self.spatial.ocean.contains(&surface) {
            self.refresh_ocean_overview_matches();
            return;
        }
        self.close_ocean_overview(false);
        self.focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        let rect =
            self.spatial
                .ocean
                .world_rect(&surface, self.config.gaps, self.config.bsp_split_bias);
        let viewport = self
            .output_by_name(&output)
            .and_then(|output| self.space.output_geometry(&output))
            .map(|geo| geo.size);
        let (Some(rect), Some(viewport)) = (rect, viewport) else {
            return;
        };
        if self.spatial.ocean.is_screen_pinned(&surface) {
            return;
        }
        let view = fit::frame(
            rect,
            viewport,
            f64::from(self.config.ocean.overview.padding),
            restore.zoom,
            self.config.ocean.min_zoom,
        );
        let duration = self.ocean_overview_duration();
        self.spatial.ocean.set_view(&output, view, duration);
        self.request_redraw();
    }

    /// Once per frame: ends an overview that can no longer run (its output
    /// went, the engine changed, the session locked) and keeps the selection
    /// on a window that exists.
    pub(crate) fn tick_ocean_overview(&mut self) {
        let Some(overview) = self.ocean_overview.as_ref() else {
            return;
        };
        let alive = self.output_by_name(&overview.output).is_some()
            && self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && matches!(self.session_lock, SessionLock::Unlocked);
        if !alive {
            // The camera goes back unless its output or the engine is gone.
            self.close_ocean_overview(true);
            return;
        }
        let gone = |surface: &Option<WlSurface>| {
            surface
                .as_ref()
                .is_some_and(|surface| !self.spatial.ocean.contains(surface))
        };
        if gone(&overview.selected) || gone(&overview.hovered) {
            self.refresh_ocean_overview_matches();
        }
    }
}
