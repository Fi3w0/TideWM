//! Ocean canvas navigation that needs compositor state: pan gestures with
//! momentum, edge panning during a window drag, and bringing a window into
//! view without recentring one that is already there.
//!
//! The math is in `ocean_chase.rs` (camera), `ocean_momentum.rs` (release
//! velocity), `ocean_edge_pan.rs` (edge speed) and `ocean_framing.rs`
//! (visibility); this file only wires them to input and focus.

use std::time::{Duration, Instant};

use smithay::{
    backend::input::InputTime,
    input::pointer::MotionEvent,
    utils::{Logical, Point, Rectangle, Size, SERIAL_COUNTER},
};

use super::{SessionLock, Tide};
use crate::{
    ocean::{framing, OceanPoint},
    tide_core::ocean_edge_pan::{edge_pan_velocity, OpenEdges},
    tide_core::ocean_momentum::PanTracker,
};

/// Plain scroll panning has no release event on some touchpads; a pause this
/// long after the last event ends it.
const SCROLL_IDLE: Duration = Duration::from_millis(60);
/// Releases slower than this (screen pixels per second) stop dead.
const MIN_GLIDE_SCREEN_SPEED: f64 = 40.0;
/// Longest step one edge-pan tick may take, so a stalled loop cannot throw
/// the camera across the canvas.
const MAX_EDGE_TICK: Duration = Duration::from_millis(50);

/// A window drag held in an output's edge band.
pub(crate) struct EdgePan {
    output: String,
    location: Point<f64, Logical>,
    /// Screen pixels per second, positive right and down.
    velocity: (f64, f64),
    last_tick: Instant,
}

/// A scroll-driven pan waiting for its release.
pub(crate) struct ScrollPan {
    output: String,
    tracker: PanTracker,
    last_event: Instant,
    last_event_ms: u64,
}

#[derive(Default)]
pub(crate) struct OceanNavState {
    pub(crate) edge_pan: Option<EdgePan>,
    pub(crate) scroll_pan: Option<ScrollPan>,
    /// The camera took a scroll gesture and its "fingers lifted" event has
    /// not arrived yet, so that event is the camera's too.
    pub(crate) stop_owed: bool,
    /// Camera origin when the current window drag began (per output), so the
    /// dragged window follows a camera that edge panning moves.
    drag_origin: Option<DragFollow>,
}

/// How far the cameras have moved under a window drag so far.
struct DragFollow {
    /// The output whose camera the drag is following right now.
    output: String,
    /// That camera's origin when the drag started or moved onto it.
    origin: OceanPoint,
    /// Camera motion already banked from outputs the drag has left.
    carried: (f64, f64),
}

impl OceanNavState {
    pub(crate) fn active(&self) -> bool {
        self.edge_pan.is_some() || self.scroll_pan.is_some()
    }
}

/// Milliseconds of an input event's own clock.
pub(crate) fn input_ms(time: InputTime) -> u64 {
    time.micros() / 1000
}

impl Tide {
    /// Ocean owns the spatial model and the session is not locked.
    pub(crate) fn ocean_navigation_enabled(&self) -> bool {
        self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && matches!(self.session_lock, SessionLock::Unlocked)
    }

    /// The zoom range Ocean allows right now.
    pub(crate) fn ocean_zoom_limits(&self) -> (f64, f64) {
        if self.config.ocean.zoom_enabled {
            (self.config.ocean.min_zoom, self.config.ocean.max_zoom)
        } else {
            (1.0, 1.0)
        }
    }

    /// Moves `output`'s camera so the canvas follows fingers that moved
    /// `finger_delta` screen pixels. Returns the world-space camera motion.
    pub(crate) fn ocean_pan_by_fingers(
        &mut self,
        output: &str,
        finger_delta: (f64, f64),
        gain: f64,
    ) -> (f64, f64) {
        let zoom = self.spatial.ocean.camera(output).zoom.max(0.05);
        let delta = (-finger_delta.0 * gain / zoom, -finger_delta.1 * gain / zoom);
        self.spatial.ocean.pan(output, delta.0, delta.1);
        self.queue_pointer_focus_refresh();
        self.request_redraw();
        delta
    }

    /// Lets a released pan keep gliding at the speed it had, per `drift`.
    pub(crate) fn ocean_release_pan(&mut self, output: &str, tracker: &PanTracker, now_ms: u64) {
        let drift = self.config.ocean.nav.drift;
        // No glide when the camera is not Ocean's to move (session lock,
        // engine switch tearing a pan down).
        if drift <= 0.0 || !self.ocean_navigation_enabled() {
            return;
        }
        let Some(velocity) = tracker.velocity(now_ms) else {
            return;
        };
        if self.spatial.ocean.glide(
            output,
            velocity,
            Duration::from_secs_f64(drift),
            MIN_GLIDE_SCREEN_SPEED,
        ) {
            self.request_redraw();
        }
    }

    /// One scroll event that pans the canvas: `finger_delta` is the scroll
    /// amount in screen pixels (content follows the fingers) and `stop` is
    /// the touchpad's "fingers lifted" event, which releases the pan.
    pub(crate) fn ocean_scroll_pan(
        &mut self,
        output: &str,
        finger_delta: (f64, f64),
        at: InputTime,
        stop: bool,
    ) {
        let now_ms = input_ms(at);
        let mut pan = match self.input.ocean_nav.scroll_pan.take() {
            Some(pan) if pan.output == output => pan,
            _ => ScrollPan {
                output: output.to_string(),
                tracker: PanTracker::default(),
                last_event: Instant::now(),
                last_event_ms: now_ms,
            },
        };
        if finger_delta != (0.0, 0.0) {
            let gain = self.config.ocean.nav.touchpad_pan_speed;
            let moved = self.ocean_pan_by_fingers(output, finger_delta, gain);
            pan.tracker.push(now_ms, moved.0, moved.1);
            pan.last_event = Instant::now();
            pan.last_event_ms = now_ms;
        }
        if stop {
            // The release happens when the stop event arrives: a pause with
            // the fingers down before the lift is a stop, not a flick.
            self.ocean_release_pan(output, &pan.tracker, now_ms);
        } else {
            self.input.ocean_nav.scroll_pan = Some(pan);
        }
    }

    /// Per-tick upkeep: ends an idle scroll pan and advances an edge pan.
    pub(crate) fn tick_ocean_navigation(&mut self) {
        if !self.input.ocean_nav.active() {
            return;
        }
        let idle_scroll = self
            .input
            .ocean_nav
            .scroll_pan
            .as_ref()
            .is_some_and(|pan| pan.last_event.elapsed() >= SCROLL_IDLE);
        if idle_scroll {
            if let Some(pan) = self.input.ocean_nav.scroll_pan.take() {
                // Judge the release by the time that really passed since the
                // last event, so a flick that paused does not lurch.
                let now_ms = pan.last_event_ms + pan.last_event.elapsed().as_millis() as u64;
                self.ocean_release_pan(&pan.output, &pan.tracker, now_ms);
            }
        }
        self.tick_edge_pan();
    }

    fn tick_edge_pan(&mut self) {
        let Some(pan) = self.input.ocean_nav.edge_pan.as_mut() else {
            return;
        };
        let now = Instant::now();
        let dt = now
            .duration_since(pan.last_tick)
            .min(MAX_EDGE_TICK)
            .as_secs_f64();
        pan.last_tick = now;
        let (output, location, velocity) = (pan.output.clone(), pan.location, pan.velocity);
        let pointer = self.seat.get_pointer();
        if !self.ocean_navigation_enabled() || !pointer.as_ref().is_some_and(|p| p.is_grabbed()) {
            self.input.ocean_nav.edge_pan = None;
            return;
        }
        let zoom = self.spatial.ocean.camera(&output).zoom.max(0.05);
        self.spatial
            .ocean
            .pan(&output, velocity.0 * dt / zoom, velocity.1 * dt / zoom);
        if let Some(pointer) = pointer {
            // The active grab recomputes the dragged window from the new camera.
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time: InputTime::now(),
                },
            );
            pointer.frame(self);
        }
        self.request_redraw();
    }

    /// Called as a window drag moves: starts, updates or ends edge panning
    /// from where the pointer is relative to its output's edges.
    pub(crate) fn ocean_edge_pan_update(&mut self, location: Point<f64, Logical>) {
        let nav = self.config.ocean.nav.clone();
        let geometry = self
            .output_for_point(location)
            .and_then(|output| self.space.output_geometry(&output).map(|g| (output, g)));
        let Some((output, geometry)) =
            geometry.filter(|_| nav.edge_pan && self.ocean_navigation_enabled())
        else {
            self.input.ocean_nav.edge_pan = None;
            return;
        };
        let open = |x: f64, y: f64| self.space.output_under((x, y)).next().is_none();
        let (left, top) = (geometry.loc.x as f64, geometry.loc.y as f64);
        let (right, bottom) = (left + geometry.size.w as f64, top + geometry.size.h as f64);
        let open = OpenEdges {
            left: open(left - 1.0, location.y),
            right: open(right + 0.5, location.y),
            top: open(location.x, top - 1.0),
            bottom: open(location.x, bottom + 0.5),
        };
        let velocity = edge_pan_velocity(
            location,
            geometry,
            open,
            f64::from(nav.edge_pan_zone),
            nav.edge_pan_speed,
        );
        if velocity == (0.0, 0.0) {
            self.input.ocean_nav.edge_pan = None;
            return;
        }
        let name = output.name();
        match self.input.ocean_nav.edge_pan.as_mut() {
            Some(pan) if pan.output == name => {
                pan.location = location;
                pan.velocity = velocity;
            }
            _ => {
                self.input.ocean_nav.edge_pan = Some(EdgePan {
                    output: name,
                    location,
                    velocity,
                    last_tick: Instant::now(),
                });
                self.request_redraw();
            }
        }
    }

    /// How far the camera has moved, in world pixels, since this window
    /// drag began. A dragged window adds it to stay under the pointer while
    /// edge panning (or anything else) moves the camera.
    pub(crate) fn ocean_drag_camera_delta(&mut self, location: Point<f64, Logical>) -> (f64, f64) {
        if !self.ocean_navigation_enabled() {
            return (0.0, 0.0);
        }
        let Some(output) = self.output_for_point(location).map(|o| o.name()) else {
            return (0.0, 0.0);
        };
        let origin = self.spatial.ocean.camera(&output).origin;
        let follow = self.input.ocean_nav.drag_origin.get_or_insert(DragFollow {
            output: output.clone(),
            origin,
            carried: (0.0, 0.0),
        });
        if follow.output != output {
            // The drag crossed onto another output: bank what the first
            // camera did, so the window stays put instead of snapping back.
            let left = self.spatial.ocean.camera(&follow.output).origin;
            follow.carried.0 += left.x - follow.origin.x;
            follow.carried.1 += left.y - follow.origin.y;
            follow.output = output;
            follow.origin = origin;
        }
        (
            follow.carried.0 + origin.x - follow.origin.x,
            follow.carried.1 + origin.y - follow.origin.y,
        )
    }

    /// Ends a window drag's navigation state.
    pub(crate) fn ocean_drag_end(&mut self) {
        self.input.ocean_nav.drag_origin = None;
        self.input.ocean_nav.edge_pan = None;
    }

    /// Brings `rect` (world) into view on `output`. A rect that is already
    /// fully visible does not move the camera at all; a partly visible one
    /// scrolls just far enough; a hidden one is centred.
    pub(crate) fn ocean_reveal_rect(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        rect: Rectangle<i32, Logical>,
    ) -> bool {
        let heading = self.spatial.ocean.camera_target(output);
        if framing::visibility(viewport, heading, rect) == framing::Visibility::Full {
            return false;
        }
        let moved = self.spatial.ocean.scroll_rect_into_view(
            output,
            viewport,
            rect,
            // The gap tiled windows keep from each other: enough room to
            // read as placed, never so much that scrolling one window into
            // view pushes its neighbour out.
            f64::from(self.config.gaps),
            Duration::from_millis(self.config.ocean.camera_animation_ms),
        );
        if moved {
            self.request_redraw();
        }
        moved
    }
}
