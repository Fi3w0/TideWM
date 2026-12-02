//! Continuous-world ownership for TideWM's Ocean spatial engine.
//!
//! Ocean is intentionally not implemented as a tall stack of Classic
//! workspaces. Windows belong to local [`OceanReef`] tiling zones in stable
//! world coordinates. Each output has a camera; windows belong to their output
//! by default, or can appear through other cameras with `shared_canvas` enabled.
//! Rendering converts the resulting world rectangles
//! into the shared [`PlacedWindow`](crate::placement::PlacedWindow) boundary.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use smithay::{
    desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, Size},
};

use crate::{
    config::{OceanConfig, SplitBias},
    layout::{Axis, BspLayout},
    placement::{PlacedWindow, PlacementKind},
};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OceanPoint {
    pub x: f64,
    pub y: f64,
}

impl OceanPoint {
    fn translated(self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OceanCamera {
    /// World point shown at the output viewport's top-left corner.
    pub origin: OceanPoint,
    /// View pixels per world logical pixel.
    pub zoom: f64,
}

impl Default for OceanCamera {
    fn default() -> Self {
        Self {
            origin: OceanPoint::default(),
            zoom: 1.0,
        }
    }
}

struct OceanCameraMotion {
    from: OceanCamera,
    to: OceanCamera,
    started: Instant,
    duration: Duration,
    sway_screen: f64,
    /// When set, this motion is an anchored zoom: the world point under
    /// `viewport_anchor` stays fixed for *every* sample, not just at the
    /// endpoints. `origin` is derived from the interpolated zoom via the
    /// anchor rather than interpolated independently -- interpolating
    /// origin linearly while zoom interpolates geometrically makes the
    /// anchor drift toward smaller world coordinates mid-flight (AM >= GM
    /// on the inverse zooms), and a wheel event sampled mid-animation
    /// bakes that transient bias into the next motion's endpoints,
    /// accumulating drift on every rapid zoom step.
    anchored: Option<AnchoredZoom>,
}

/// The anchor invariant an anchored zoom motion must preserve at all times:
/// `origin + viewport_anchor / zoom == world_anchor`.
struct AnchoredZoom {
    world_anchor: OceanPoint,
    viewport_anchor: Point<f64, Logical>,
}

impl OceanCameraMotion {
    fn sample(&self) -> OceanCamera {
        if self.duration.is_zero() {
            return self.to;
        }
        let linear =
            (self.started.elapsed().as_secs_f64() / self.duration.as_secs_f64()).clamp(0.0, 1.0);
        let eased = linear * linear * (3.0 - 2.0 * linear);
        let zoom = if self.from.zoom > 0.0 && self.to.zoom > 0.0 {
            self.from.zoom * (self.to.zoom / self.from.zoom).powf(eased)
        } else {
            self.to.zoom
        };
        if let Some(anchored) = &self.anchored {
            return self.sample_anchored(zoom, anchored);
        }
        let dx = self.to.origin.x - self.from.origin.x;
        let dy = self.to.origin.y - self.from.origin.y;
        let distance = dx.hypot(dy);
        let arc = if distance > f64::EPSILON {
            (std::f64::consts::PI * linear).sin() * self.sway_screen / zoom.max(0.05)
        } else {
            0.0
        };
        let normal_x = if distance > f64::EPSILON {
            -dy / distance
        } else {
            0.0
        };
        let normal_y = if distance > f64::EPSILON {
            dx / distance
        } else {
            0.0
        };
        OceanCamera {
            origin: OceanPoint {
                x: self.from.origin.x + dx * eased + normal_x * arc,
                y: self.from.origin.y + dy * eased + normal_y * arc,
            },
            zoom,
        }
    }

    /// The anchored-zoom variant of `sample`: zoom interpolates exactly as
    /// above, but the origin is *derived* from the anchor invariant instead
    /// of interpolated, so the world point under the viewport anchor never
    /// drifts mid-flight. See `AnchoredZoom`'s doc comment for why this
    /// matters when rapid wheel events retarget an in-flight motion.
    fn sample_anchored(&self, zoom: f64, anchored: &AnchoredZoom) -> OceanCamera {
        OceanCamera {
            origin: OceanPoint {
                x: anchored.world_anchor.x - anchored.viewport_anchor.x / zoom,
                y: anchored.world_anchor.y - anchored.viewport_anchor.y / zoom,
            },
            zoom,
        }
    }

    fn active(&self) -> bool {
        self.started.elapsed() < self.duration
    }
}

#[derive(Clone)]
pub struct OceanReef {
    _name: String,
    pub rect: Rectangle<i32, Logical>,
    auto_width: bool,
    auto_height: bool,
    /// The implicit starting reef follows the camera until its first window
    /// is inserted. Configured reefs remain fixed world landmarks.
    anchor_empty_layout_to_camera: bool,
    layout: BspLayout,
}

/// Everything `drain_for_classic` hands the engine-migration caller:
/// reef trees with their world rects, freely-placed windows with world
/// rects, each output's live camera, per-window entry-output
/// hints, and the surfaces that were pinned to screen. The caller
/// translates these into Classic workspace trees, floating tags, and pin
/// membership; the hints have no Classic counterpart and are dropped.
pub type ClassicMigrationSnapshot = (
    Vec<(String, Rectangle<i32, Logical>, BspLayout)>,
    Vec<(WlSurface, Window, Rectangle<i32, Logical>)>,
    HashMap<String, OceanCamera>,
    HashMap<WlSurface, String>,
    HashMap<WlSurface, (String, Rectangle<i32, Logical>)>,
);

struct OceanScreenPin {
    output: String,
    viewport_loc: Point<f64, Logical>,
    size: Size<i32, Logical>,
    view_scale: f64,
}

impl OceanReef {
    fn new(
        name: String,
        rect: Rectangle<i32, Logical>,
        auto_width: bool,
        auto_height: bool,
        anchor_empty_layout_to_camera: bool,
    ) -> Self {
        Self {
            _name: name,
            rect,
            auto_width,
            auto_height,
            anchor_empty_layout_to_camera,
            layout: BspLayout::default(),
        }
    }
}

/// Ocean's complete spatial state. It has no workspace number or active page.
/// Cameras travel continuously; output membership can be independent or shared.
#[derive(Default)]
pub struct OceanSpace {
    shared_canvas: bool,
    reefs: Vec<OceanReef>,
    cameras: HashMap<String, OceanCamera>,
    camera_motions: HashMap<String, OceanCameraMotion>,
    /// Monotonic invalidation marker for consumers caching visible camera
    /// contents. Animation progress is tracked separately because it does
    /// not mutate this value each frame.
    camera_revision: u64,
    bookmarks: HashMap<String, OceanPoint>,
    runtime_bookmarks: HashSet<String>,
    /// Output membership in independent mode; a focus hint in shared mode.
    entry_outputs: HashMap<WlSurface, String>,
    floating: HashMap<WlSurface, (Window, Rectangle<i32, Logical>)>,
    /// Optional client-sized rectangles for windows that remain in a reef
    /// tree after smart reattachment. The tree still owns their slot; the
    /// override only changes the rendered/configured size around that slot.
    attached_sizes: HashMap<WlSurface, Size<i32, Logical>>,
    /// Front-to-back order for freely placed windows. A HashMap's iteration
    /// order is deliberately unstable and must never become visible stacking
    /// policy once Ocean windows are allowed to overlap arbitrarily.
    floating_stack: Vec<WlSurface>,
    screen_pins: HashMap<WlSurface, OceanScreenPin>,
    /// Live world-space rectangle for a tiled window mid `OceanTileMoveGrab`
    /// drag, plus the surface it would swap into on release. The reef tree
    /// itself stays frozen during the gesture (see that grab's own doc
    /// comment); without this override `placements()` would keep rendering
    /// the window at its frozen slot; `Space` reflects the drag position
    /// too, but only rendering fed from `Space` reads it, and Ocean's does
    /// not. Both fields are `None` outside an active drag.
    drag_override: Option<(WlSurface, Rectangle<i32, Logical>, String)>,
    drag_hint: Option<WlSurface>,
    /// Insertion-order record of every window Ocean has ever mapped, for
    /// numbered app-slot switching (`Action::SwitchWorkspace`'s Ocean
    /// branch: `$mod+1` jumps to slot 1, etc.) -- "slot N" is the Nth
    /// surface here, 1-based. Appended to only by `record_app_opened`
    /// (called once per window from `map_toplevel`, not from `insert`
    /// itself, so a floating<->tiled reattach never reorders or re-adds an
    /// entry) and pruned by `remove`, which shifts every later slot down
    /// to fill the gap rather than leaving a hole.
    app_order: Vec<WlSurface>,
}

/// Upper bound for one reef edge. Neighbor clearance usually caps growth
/// first, but `growth_ceiling` reads `rect.loc + rect.size` on every call,
/// so an edge near `i32::MAX` would overflow there on the next round.
const MAX_REEF_GROWTH_EDGE: i32 = 1 << 20;

/// New reef edge after growing by `deficit`, never past the neighbor
/// `ceiling` or `MAX_REEF_GROWTH_EDGE`, without overflowing.
fn grown_reef_edge(current: i32, deficit: i32, ceiling: i32) -> i32 {
    current
        .saturating_add(deficit)
        .min(ceiling)
        .min(MAX_REEF_GROWTH_EDGE)
        .max(current)
}

impl OceanSpace {
    /// Report-only audit; hidden live windows are valid owners.
    pub(crate) fn dead_window_references(&self) -> usize {
        use smithay::utils::IsAlive;
        self.reefs
            .iter()
            .flat_map(|reef| reef.layout.windows())
            .filter(|window| !window.alive())
            .count()
            + self
                .floating
                .values()
                .filter(|(window, _)| !window.alive())
                .count()
    }

    pub fn from_config(config: &OceanConfig) -> Self {
        let reefs = config
            .reefs
            .iter()
            .map(|reef| {
                OceanReef::new(
                    reef.name.clone(),
                    Rectangle::new(
                        Point::from((reef.x, reef.y)),
                        Size::from((reef.width.unwrap_or(0), reef.height.unwrap_or(0))),
                    ),
                    reef.width.is_none(),
                    reef.height.is_none(),
                    false,
                )
            })
            .collect();
        let mut bookmarks: HashMap<String, OceanPoint> = config
            .bookmarks
            .iter()
            .map(|bookmark| {
                (
                    bookmark.name.clone(),
                    OceanPoint {
                        x: bookmark.x,
                        y: bookmark.y,
                    },
                )
            })
            .collect();
        for (index, reef) in config.reefs.iter().enumerate() {
            let origin = OceanPoint {
                x: reef.x as f64,
                y: reef.y as f64,
            };
            bookmarks.entry((index + 1).to_string()).or_insert(origin);
            bookmarks.entry(reef.name.clone()).or_insert(origin);
        }
        let default_home = config
            .reefs
            .first()
            .map(|reef| OceanPoint {
                x: reef.x as f64,
                y: reef.y as f64,
            })
            .unwrap_or_default();
        bookmarks.entry("home".to_string()).or_insert(default_home);
        Self {
            shared_canvas: config.shared_canvas,
            reefs,
            cameras: HashMap::new(),
            camera_motions: HashMap::new(),
            camera_revision: 0,
            bookmarks,
            runtime_bookmarks: HashSet::new(),
            entry_outputs: HashMap::new(),
            floating: HashMap::new(),
            attached_sizes: HashMap::new(),
            floating_stack: Vec::new(),
            screen_pins: HashMap::new(),
            drag_override: None,
            drag_hint: None,
            app_order: Vec::new(),
        }
    }

    /// Materializes Ocean's implicit starting reef using the real viewport
    /// size. A configured `home` bookmark is also a valid starting location:
    /// when it does not fall inside any configured reef, create an implicit
    /// reef there so the first mapped window is visible instead of being
    /// inserted into a distant configured reef while the camera remains at
    /// the empty bookmark location.
    pub fn ensure_default_reef(&mut self, output: &str, viewport: Size<i32, Logical>) -> bool {
        let mut changed = false;
        if self.reefs.is_empty() {
            self.reefs.push(OceanReef::new(
                "main".to_string(),
                Rectangle::new(Point::from((0, 0)), viewport),
                true,
                true,
                true,
            ));
            changed = true;
        }
        self.bookmarks.entry("1".to_string()).or_default();
        let eligible: Vec<bool> = self
            .reefs
            .iter()
            .map(|reef| self.reef_accepts_output(reef, output))
            .collect();
        for (reef, eligible) in self.reefs.iter_mut().zip(eligible) {
            if !eligible {
                continue;
            }
            if reef.auto_width {
                let width = reef.rect.size.w.max(viewport.w);
                changed |= width != reef.rect.size.w;
                reef.rect.size.w = width;
            }
            if reef.auto_height {
                let height = reef.rect.size.h.max(viewport.h);
                changed |= height != reef.rect.size.h;
                reef.rect.size.h = height;
            }
        }
        if let Some(home) = self.bookmarks.get("home").copied() {
            let home_is_covered = self
                .reefs
                .iter()
                .any(|reef| rectangle_contains_point(reef.rect, home));
            let implicit_start_exists = self
                .reefs
                .iter()
                .any(|reef| reef.anchor_empty_layout_to_camera);
            if !home_is_covered && !implicit_start_exists {
                self.reefs.push(OceanReef::new(
                    "main".to_string(),
                    Rectangle::new(
                        Point::from((home.x.round() as i32, home.y.round() as i32)),
                        viewport,
                    ),
                    true,
                    true,
                    true,
                ));
                changed = true;
            }
        }
        changed
    }

    pub fn ensure_camera(&mut self, output: &str) -> OceanCamera {
        let initial = self
            .bookmarks
            .get("home")
            .copied()
            .or_else(|| {
                self.reefs.first().map(|reef| OceanPoint {
                    x: reef.rect.loc.x as f64,
                    y: reef.rect.loc.y as f64,
                })
            })
            .unwrap_or_default();
        let fallback = OceanCamera {
            origin: initial,
            zoom: 1.0,
        };
        self.cameras.entry(output.to_string()).or_insert(fallback);
        self.camera(output)
    }

    pub fn camera(&self, output: &str) -> OceanCamera {
        if let Some(motion) = self.camera_motions.get(output) {
            return motion.sample();
        }
        self.cameras.get(output).copied().unwrap_or_else(|| {
            let origin = self.bookmarks.get("home").copied().unwrap_or_default();
            OceanCamera { origin, zoom: 1.0 }
        })
    }

    fn set_camera(
        &mut self,
        output: &str,
        target: OceanCamera,
        duration: Duration,
        sway_screen: f64,
        anchored: Option<AnchoredZoom>,
    ) {
        self.camera_revision = self.camera_revision.wrapping_add(1);
        let current = self.ensure_camera(output);
        self.cameras.insert(output.to_string(), target);
        if duration.is_zero() || current == target {
            self.camera_motions.remove(output);
        } else {
            self.camera_motions.insert(
                output.to_string(),
                OceanCameraMotion {
                    from: current,
                    to: target,
                    started: Instant::now(),
                    duration,
                    sway_screen,
                    anchored,
                },
            );
        }
    }

    pub fn has_active_camera_motion(&self) -> bool {
        self.camera_motions.values().any(OceanCameraMotion::active)
    }

    pub(crate) fn has_active_camera_motion_on(&self, output: &str) -> bool {
        self.camera_motions
            .get(output)
            .is_some_and(OceanCameraMotion::active)
    }

    /// Drops completed interpolation records. `cameras` already stores each
    /// motion's target, so removing a finished record preserves the sampled
    /// camera while keeping the auxiliary map bounded to active work.
    pub fn prune_completed_camera_motions(&mut self) {
        self.camera_motions.retain(|_, motion| motion.active());
    }

    pub fn camera_revision(&self) -> u64 {
        self.camera_revision
    }

    pub fn clamp_zooms(&mut self, min_zoom: f64, max_zoom: f64) {
        for camera in self.cameras.values_mut() {
            camera.zoom = camera.zoom.clamp(min_zoom, max_zoom);
        }
        self.camera_motions.clear();
    }

    pub fn pan(&mut self, output: &str, dx: f64, dy: f64) {
        let current = self.ensure_camera(output);
        self.set_camera(
            output,
            OceanCamera {
                origin: current.origin.translated(dx, dy),
                zoom: current.zoom,
            },
            Duration::ZERO,
            0.0,
            None,
        );
    }

    pub fn animate_pan(
        &mut self,
        output: &str,
        dx: f64,
        dy: f64,
        duration: Duration,
        sway_screen: f64,
    ) {
        let current = self.ensure_camera(output);
        self.set_camera(
            output,
            OceanCamera {
                origin: current.origin.translated(dx, dy),
                zoom: current.zoom,
            },
            duration,
            sway_screen,
            None,
        );
    }

    #[cfg(test)]
    pub fn jump_to_bookmark(&mut self, output: &str, name: &str) -> bool {
        let Some(origin) = self.bookmarks.get(name).copied() else {
            return false;
        };
        self.cameras.insert(
            output.to_string(),
            OceanCamera {
                origin,
                zoom: self.camera(output).zoom,
            },
        );
        self.camera_motions.remove(output);
        self.camera_revision = self.camera_revision.wrapping_add(1);
        true
    }

    /// Whether a bookmark called `name` exists (configured or set at runtime).
    pub fn has_bookmark(&self, name: &str) -> bool {
        self.bookmarks.contains_key(name)
    }

    pub fn animate_to_bookmark(
        &mut self,
        output: &str,
        name: &str,
        duration: Duration,
        sway_screen: f64,
    ) -> bool {
        let Some(origin) = self.bookmarks.get(name).copied() else {
            return false;
        };
        let current = self.ensure_camera(output);
        self.set_camera(
            output,
            OceanCamera {
                origin,
                zoom: current.zoom,
            },
            duration,
            sway_screen,
            None,
        );
        true
    }

    /// Same as `animate_to_bookmark`, but for a literal world point instead
    /// of a named one -- used by app-slot switching's "no apps open" case,
    /// which means the world origin specifically, not whatever a user's
    /// `home` bookmark happens to be configured to.
    pub fn animate_to_point(
        &mut self,
        output: &str,
        origin: OceanPoint,
        duration: Duration,
        sway_screen: f64,
    ) {
        let current = self.ensure_camera(output);
        self.set_camera(
            output,
            OceanCamera {
                origin,
                zoom: current.zoom,
            },
            duration,
            sway_screen,
            None,
        );
    }

    pub fn zoom_at(
        &mut self,
        output: &str,
        viewport_anchor: Point<f64, Logical>,
        target_zoom: f64,
        duration: Duration,
    ) {
        let current = self.ensure_camera(output);
        let target_zoom = target_zoom.max(0.05);
        let world_anchor = OceanPoint {
            x: current.origin.x + viewport_anchor.x / current.zoom,
            y: current.origin.y + viewport_anchor.y / current.zoom,
        };
        let anchored = AnchoredZoom {
            world_anchor,
            viewport_anchor,
        };
        self.set_camera(
            output,
            OceanCamera {
                origin: OceanPoint {
                    x: world_anchor.x - viewport_anchor.x / target_zoom,
                    y: world_anchor.y - viewport_anchor.y / target_zoom,
                },
                zoom: target_zoom,
            },
            duration,
            0.0,
            Some(anchored),
        );
    }

    pub fn center_on_rect(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        rect: Rectangle<i32, Logical>,
        duration: Duration,
        sway_screen: f64,
    ) {
        let current = self.ensure_camera(output);
        let visible_world_w = viewport.w as f64 / current.zoom;
        let visible_world_h = viewport.h as f64 / current.zoom;
        let center: Point<f64, Logical> = Point::from((
            rect.loc.x as f64 + rect.size.w as f64 / 2.0,
            rect.loc.y as f64 + rect.size.h as f64 / 2.0,
        ));
        self.set_camera(
            output,
            OceanCamera {
                origin: OceanPoint {
                    x: center.x - visible_world_w / 2.0,
                    y: center.y - visible_world_h / 2.0,
                },
                zoom: current.zoom,
            },
            duration,
            sway_screen,
            None,
        );
    }

    pub fn navigate_depth(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        down: bool,
        motion: (Duration, f64),
    ) -> bool {
        let current = self.ensure_camera(output);
        let half_view = viewport.h as f64 / current.zoom.max(0.05) * 0.5;
        let mut anchors: Vec<f64> = self
            .reef_rects_on_output(output)
            .into_iter()
            .map(|rect| rect.loc.y as f64)
            // A tiled window's Y position is only its local slot inside a
            // reef. Treating every tile row as a navigation stop makes
            // depth feel like vertically stacked workspaces. Floating
            // rectangles are explicit world placements, so sunk/manual
            // windows remain meaningful content-driven destinations.
            .chain(self.floating.iter().filter_map(|(surface, (_, rect))| {
                self.visible_on_output(surface, output)
                    .then_some(rect.loc.y as f64)
            }))
            .collect();
        anchors.sort_by(f64::total_cmp);
        anchors.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        let target_y = if down {
            anchors
                .into_iter()
                .find(|anchor| *anchor > current.origin.y + half_view)
        } else {
            anchors
                .into_iter()
                .rev()
                .find(|anchor| *anchor < current.origin.y - half_view)
        };
        let Some(target_y) = target_y else {
            return false;
        };
        self.set_camera(
            output,
            OceanCamera {
                origin: OceanPoint {
                    x: current.origin.x,
                    y: target_y,
                },
                zoom: current.zoom,
            },
            motion.0,
            motion.1,
            None,
        );
        true
    }

    pub fn save_bookmark(&mut self, output: &str, name: String) -> bool {
        const MAX_RUNTIME_BOOKMARKS: usize = 64;
        if !self.bookmarks.contains_key(&name) {
            if self.runtime_bookmarks.len() >= MAX_RUNTIME_BOOKMARKS {
                return false;
            }
            self.runtime_bookmarks.insert(name.clone());
        }
        self.bookmarks.insert(name, self.camera(output).origin);
        true
    }

    pub fn remove_output(&mut self, output: &str, fallback: Option<&str>) {
        self.cameras.remove(output);
        self.camera_motions.remove(output);
        match fallback {
            Some(fallback) => {
                for entry_output in self.entry_outputs.values_mut() {
                    if entry_output == output {
                        *entry_output = fallback.to_string();
                    }
                }
                for pin in self.screen_pins.values_mut() {
                    if pin.output == output {
                        pin.output = fallback.to_string();
                    }
                }
            }
            None => {
                self.entry_outputs.retain(|_, name| name != output);
                self.screen_pins.retain(|_, pin| pin.output != output);
            }
        }
    }

    pub fn insert(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        window: Window,
        target: Option<&WlSurface>,
    ) {
        self.ensure_default_reef(output, viewport);
        let camera = self.ensure_camera(output);
        let center = OceanPoint {
            x: camera.origin.x + viewport.w as f64 / camera.zoom.max(0.05) / 2.0,
            y: camera.origin.y + viewport.h as f64 / camera.zoom.max(0.05) / 2.0,
        };
        let target = target.filter(|surface| self.visible_on_output(surface, output));
        let reef_index = target
            .and_then(|target| {
                self.reefs.iter().position(|reef| {
                    reef.layout.contains(target) && self.reef_accepts_output(reef, output)
                })
            })
            .or_else(|| {
                if self.shared_canvas {
                    return nearest_reef(&self.reefs, center);
                }
                let nearest = nearest_reef(&self.reefs, center)?;
                let eligible = self
                    .reefs
                    .iter()
                    .enumerate()
                    .filter(|(_, reef)| self.reef_accepts_output(reef, output))
                    .min_by(|(_, a), (_, b)| {
                        distance_to_rect(a.rect, center)
                            .total_cmp(&distance_to_rect(b.rect, center))
                    })
                    .map(|(index, _)| index);
                if eligible.is_some_and(|index| {
                    distance_to_rect(self.reefs[index].rect, center)
                        <= distance_to_rect(self.reefs[nearest].rect, center)
                }) || !visible_through_camera(self.reefs[nearest].rect, camera, viewport)
                {
                    return eligible;
                }
                // Keep the nearest visible configured region available to
                // each monitor without sharing its populated tiling tree.
                let source = &self.reefs[nearest];
                let private = OceanReef::new(
                    format!("{}-{output}", source._name),
                    source.rect,
                    source.auto_width,
                    source.auto_height,
                    source.anchor_empty_layout_to_camera,
                );
                let index = self.reefs.len();
                self.reefs.push(private);
                Some(index)
            })
            .unwrap_or_else(|| {
                let index = self.reefs.len();
                self.reefs.push(OceanReef::new(
                    format!("main-{output}"),
                    Rectangle::new(
                        (
                            camera.origin.x.round() as i32,
                            camera.origin.y.round() as i32,
                        )
                            .into(),
                        viewport,
                    ),
                    true,
                    true,
                    true,
                ));
                index
            });
        self.anchor_empty_reef_to_camera(reef_index, camera);
        // Implicit, empty tiling regions start at this monitor's viewport.
        // Other cameras may already have enlarged the unused default reef.
        let reef = &mut self.reefs[reef_index];
        if !self.shared_canvas && reef.layout.is_empty() && reef.anchor_empty_layout_to_camera {
            if reef.auto_width {
                reef.rect.size.w = viewport.w;
            }
            if reef.auto_height {
                reef.rect.size.h = viewport.h;
            }
        }
        if let Some(surface) = window.toplevel().map(|toplevel| toplevel.wl_surface()) {
            self.entry_outputs
                .insert(surface.clone(), output.to_string());
        }
        self.reefs[reef_index].layout.insert(window, target);
    }

    fn anchor_empty_reef_to_camera(&mut self, reef_index: usize, camera: OceanCamera) -> bool {
        let reef = &mut self.reefs[reef_index];
        if !reef.anchor_empty_layout_to_camera || !reef.layout.is_empty() {
            return false;
        }
        reef.rect.loc = Point::from((
            camera.origin.x.round() as i32,
            camera.origin.y.round() as i32,
        ));
        true
    }

    pub fn remove(&mut self, surface: &WlSurface) {
        self.reefs
            .iter_mut()
            .any(|reef| reef.layout.remove(surface));
        self.entry_outputs.remove(surface);
        self.floating.remove(surface);
        self.attached_sizes.remove(surface);
        self.floating_stack.retain(|candidate| candidate != surface);
        self.screen_pins.remove(surface);
        self.app_order.retain(|candidate| candidate != surface);
        if self
            .drag_override
            .as_ref()
            .is_some_and(|(dragged, _, _)| dragged == surface)
        {
            self.drag_override = None;
        }
        if self.drag_hint.as_ref() == Some(surface) {
            self.drag_hint = None;
        }
    }

    /// Records a newly mapped window at the end of the app-slot order. A
    /// no-op if `surface` is already recorded (defensive; `map_toplevel`
    /// only calls this once per window's lifetime, but a duplicate here
    /// would otherwise silently reorder every later slot).
    pub fn record_app_opened(&mut self, surface: WlSurface) {
        if !self.app_order.contains(&surface) {
            self.app_order.push(surface);
        }
    }

    /// The `index`-th (1-based) window in app-opened order, if that slot
    /// exists -- slot 1 is the first window still open on this view, not
    /// necessarily the first ever opened, since `remove` shifts later
    /// slots down when an earlier one closes.
    pub fn app_slot_on_output(&self, output: &str, index: usize) -> Option<&WlSurface> {
        self.app_order
            .iter()
            .filter(|surface| self.visible_on_output(surface, output))
            .nth(index.checked_sub(1)?)
    }

    pub fn has_open_apps(&self) -> bool {
        !self.app_order.is_empty()
    }

    pub fn contains(&self, surface: &WlSurface) -> bool {
        self.is_tiled(surface) || self.floating.contains_key(surface)
    }

    pub fn is_tiled(&self, surface: &WlSurface) -> bool {
        self.reefs.iter().any(|reef| reef.layout.contains(surface))
    }

    pub(crate) fn tiled_same_reef(&self, first: &WlSurface, second: &WlSurface) -> bool {
        self.reefs
            .iter()
            .any(|reef| reef.layout.contains(first) && reef.layout.contains(second))
    }

    /// Removes only the BSP leaf used by a window-group member. Lifecycle
    /// metadata such as app order, entry-output affinity, attached size, and
    /// screen-pin state remains owned by Ocean while the tab is parked.
    pub(crate) fn detach_tiled_for_group(&mut self, surface: &WlSurface) -> Option<Window> {
        let reef = self
            .reefs
            .iter_mut()
            .find(|reef| reef.layout.contains(surface))?;
        let window = reef.layout.window(surface)?;
        reef.layout.remove(surface);
        Some(window)
    }

    /// Transfers a tile without replaying its app-open lifecycle or dropping
    /// remembered attached size. Insertion uses the destination camera/reef
    /// policy already shared by initial placement and floating attachment.
    pub(crate) fn move_tiled_to_output(
        &mut self,
        surface: &WlSurface,
        output: &str,
        viewport: Size<i32, Logical>,
        target: Option<&WlSurface>,
    ) -> Option<Window> {
        let window = self.detach_tiled_for_group(surface)?;
        self.insert(output, viewport, window.clone(), target);
        Some(window)
    }

    pub(crate) fn replace_tiled_group_leaf(
        &mut self,
        old: &WlSurface,
        new_window: &Window,
    ) -> bool {
        let Some(reef) = self.reefs.iter_mut().find(|reef| reef.layout.contains(old)) else {
            return false;
        };
        let replaced = reef.layout.replace_leaf(old, new_window);
        if replaced {
            if let Some(surface) = new_window.toplevel().map(|t| t.wl_surface()) {
                self.inherit_group_output(surface, old);
            }
        }
        replaced
    }

    /// Gives an ungrouped tab a new leaf in the same reef as the surviving
    /// group member. No viewport fallback is needed: a valid group always
    /// retains at least one active member in its original reef.
    pub(crate) fn insert_tiled_next_to(&mut self, anchor: &WlSurface, window: Window) -> bool {
        let Some(reef) = self
            .reefs
            .iter_mut()
            .find(|reef| reef.layout.contains(anchor))
        else {
            return false;
        };
        let surface = window.toplevel().map(|t| t.wl_surface().clone());
        reef.layout.insert(window, Some(anchor));
        if let Some(surface) = surface {
            self.inherit_group_output(&surface, anchor);
        }
        true
    }

    fn inherit_group_output(&mut self, surface: &WlSurface, anchor: &WlSurface) {
        // A tab stays in its group's region when changing visibility policy.
        // A parked tab may have entered shared mode from another monitor.
        if !self.shared_canvas {
            if let Some(owner) = self.entry_outputs.get(anchor).cloned() {
                self.entry_outputs.insert(surface.clone(), owner);
            }
        }
    }

    pub fn window(&self, surface: &WlSurface) -> Option<Window> {
        self.reefs
            .iter()
            .find_map(|reef| reef.layout.window(surface))
            .or_else(|| self.floating.get(surface).map(|(window, _)| window.clone()))
    }

    pub fn entry_output(&self, surface: &WlSurface) -> Option<&str> {
        self.screen_pins
            .get(surface)
            .map(|pin| pin.output.as_str())
            .or_else(|| self.entry_outputs.get(surface).map(String::as_str))
    }

    pub fn set_shared_canvas(&mut self, shared: bool) {
        if self.shared_canvas && !shared {
            // A live switch can leave windows from several outputs in one
            // shared tree. Split that tree by membership so later openings
            // cannot either resize foreign tiles or overlap a new full reef.
            let mut separated = Vec::new();
            for reef in self.reefs.drain(..) {
                let windows = reef.layout.windows();
                let owners: std::collections::BTreeSet<String> = windows
                    .iter()
                    .filter_map(|window| {
                        window
                            .toplevel()
                            .and_then(|t| self.entry_outputs.get(t.wl_surface()))
                            .cloned()
                    })
                    .collect();
                if owners.len() <= 1 {
                    separated.push(reef);
                    continue;
                }
                for owner in owners {
                    let mut owned = reef.clone();
                    owned._name = format!("{}-{owner}", reef._name);
                    for window in &windows {
                        if let Some(surface) = window.toplevel().map(|t| t.wl_surface()) {
                            if self
                                .entry_outputs
                                .get(surface)
                                .is_some_and(|output| *output != owner)
                            {
                                owned.layout.remove(surface);
                            }
                        }
                    }
                    separated.push(owned);
                }
            }
            self.reefs = separated;
        }
        self.shared_canvas = shared;
    }

    pub fn reef_rects_on_output(&self, output: &str) -> Vec<Rectangle<i32, Logical>> {
        self.reefs
            .iter()
            .filter(|reef| {
                self.shared_canvas
                    || reef.layout.is_empty()
                    || reef.layout.windows().iter().any(|window| {
                        window
                            .toplevel()
                            .is_some_and(|t| self.visible_on_output(t.wl_surface(), output))
                    })
            })
            .map(|reef| reef.rect)
            .collect()
    }

    pub fn visible_on_output(&self, surface: &WlSurface, output: &str) -> bool {
        if let Some(pin) = self.screen_pins.get(surface) {
            return pin.output == output;
        }
        self.shared_canvas
            || self
                .entry_output(surface)
                .is_none_or(|owner| owner == output)
    }

    /// True when the whole `rect` is inside one output camera's viewport.
    /// Used by map-focus reveal: being a member of the output is not the
    /// same as being on screen, since the camera can be panned away.
    pub fn rect_fully_visible_on_output(
        &self,
        output: &str,
        viewport: Size<i32, Logical>,
        rect: Rectangle<i32, Logical>,
    ) -> bool {
        let camera = self.camera(output);
        let zoom = camera.zoom.max(0.05);
        let left = (rect.loc.x as f64 - camera.origin.x) * zoom;
        let top = (rect.loc.y as f64 - camera.origin.y) * zoom;
        let right = left + rect.size.w as f64 * zoom;
        let bottom = top + rect.size.h as f64 * zoom;
        left >= 0.0 && top >= 0.0 && right <= viewport.w as f64 && bottom <= viewport.h as f64
    }

    fn reef_accepts_output(&self, reef: &OceanReef, output: &str) -> bool {
        self.shared_canvas
            || reef.layout.windows().iter().all(|window| {
                window
                    .toplevel()
                    .is_none_or(|t| self.visible_on_output(t.wl_surface(), output))
            })
    }

    pub fn set_entry_output(&mut self, surface: &WlSurface, output: String) {
        if self.contains(surface) || self.entry_outputs.contains_key(surface) {
            self.entry_outputs.insert(surface.clone(), output);
        }
    }

    // -- Engine migration (S6) -------------------------------------------------

    /// Adds a reef carrying a pre-populated BSP tree. Used only by engine
    /// migration from Classic, where a workspace's tree moves whole into a
    /// reef rather than being rebuilt window-by-window.
    pub fn push_migrated_reef(
        &mut self,
        name: String,
        rect: Rectangle<i32, Logical>,
        layout: BspLayout,
        output: &str,
    ) {
        for surface in layout.windows().into_iter().filter_map(|window| {
            window
                .toplevel()
                .map(|toplevel| toplevel.wl_surface().clone())
        }) {
            self.entry_outputs.insert(surface, output.to_string());
        }
        self.reefs.push(OceanReef {
            _name: name,
            rect,
            auto_width: false,
            auto_height: false,
            anchor_empty_layout_to_camera: false,
            layout,
        });
    }

    /// Adds a freely-placed window at a world rect, used by engine migration.
    pub fn push_migrated_floating(
        &mut self,
        surface: WlSurface,
        window: Window,
        rect: Rectangle<i32, Logical>,
        output: &str,
    ) {
        self.floating_stack.retain(|s| s != &surface);
        self.floating_stack.push(surface.clone());
        self.entry_outputs
            .insert(surface.clone(), output.to_string());
        self.floating.insert(surface, (window, rect));
    }

    /// Sets a camera's origin directly. Used by engine migration to point
    /// each output's camera at the reef that was its active workspace.
    pub fn set_camera_origin(&mut self, output: &str, origin: OceanPoint) {
        self.camera_revision = self.camera_revision.wrapping_add(1);
        self.ensure_camera(output);
        if let Some(cam) = self.cameras.get_mut(output) {
            cam.origin = origin;
            cam.zoom = 1.0;
        }
    }

    /// Drains every piece of spatial state for engine migration to Classic.
    /// Returns the migration snapshot so the caller can translate it into
    /// Classic workspace trees and floating tags. Clears all Ocean-only
    /// state (bookmarks, pins, drag state) -- those have no Classic
    /// counterpart and are dropped by design.
    pub fn drain_for_classic(&mut self) -> ClassicMigrationSnapshot {
        let reefs = self
            .reefs
            .drain(..)
            .map(|r| (r._name, r.rect, r.layout))
            .collect();
        // Front-to-back, so Classic can restack in the same order. Every
        // floater is in `floating_stack`; any stray entry goes to the back.
        let mut floating: Vec<(WlSurface, Window, Rectangle<i32, Logical>)> = self
            .floating_stack
            .iter()
            .filter_map(|surface| {
                let (window, rect) = self.floating.remove(surface)?;
                Some((surface.clone(), window, rect))
            })
            .collect();
        floating.extend(
            self.floating
                .drain()
                .map(|(surface, (window, rect))| (surface, window, rect)),
        );
        let cameras = self
            .cameras
            .keys()
            .map(|name| (name.clone(), self.camera(name)))
            .collect();
        // `WlSurface` keys carry interior-mutable liveness flags, the same
        // reason every other `HashMap<WlSurface, _>` in this codebase
        // carries the lint allow.
        #[allow(clippy::mutable_key_type)]
        let entry_outputs = std::mem::take(&mut self.entry_outputs);
        #[allow(clippy::mutable_key_type)]
        let pinned_surfaces = self
            .screen_pins
            .iter()
            .map(|(surface, pin)| {
                (
                    surface.clone(),
                    (
                        pin.output.clone(),
                        Rectangle::new(
                            (
                                pin.viewport_loc.x.round() as i32,
                                pin.viewport_loc.y.round() as i32,
                            )
                                .into(),
                            pin.size,
                        ),
                    ),
                )
            })
            .collect();
        self.camera_motions.clear();
        self.cameras.clear();
        self.bookmarks.clear();
        self.runtime_bookmarks.clear();
        self.attached_sizes.clear();
        self.floating_stack.clear();
        self.screen_pins.clear();
        self.drag_override = None;
        self.drag_hint = None;
        self.app_order.clear();
        (reefs, floating, cameras, entry_outputs, pinned_surfaces)
    }
    /// Stable world geometry for every Ocean tile. This is also the sizing
    /// authority used to configure clients; camera motion never resizes one.
    pub fn tiled_layouts(
        &self,
        gap: i32,
        split_bias: SplitBias,
    ) -> Vec<(Window, Rectangle<i32, Logical>)> {
        self.tiled_layouts_from_reefs(self.reefs.iter(), gap, split_bias)
    }

    fn tiled_layouts_from_reefs<'a>(
        &'a self,
        reefs: impl Iterator<Item = &'a OceanReef>,
        gap: i32,
        split_bias: SplitBias,
    ) -> Vec<(Window, Rectangle<i32, Logical>)> {
        reefs
            .flat_map(|reef| reef.layout.layout(reef.rect, gap, split_bias))
            .map(|(window, rect)| {
                let surface = window.toplevel().map(|toplevel| toplevel.wl_surface());
                let rect = surface
                    .and_then(|surface| self.attached_sizes.get(surface))
                    .map(|size| centered_attached_rect(rect, *size))
                    .unwrap_or(rect);
                (window, rect)
            })
            .collect()
    }

    /// Layouts only reefs that can contribute to this camera. Every layout
    /// algorithm keeps its tiles inside the reef rectangle, including
    /// preserved-size attachments, so an off-view reef can be rejected
    /// before walking its BSP tree.
    fn tiled_layouts_for_view(
        &self,
        output: &str,
        camera: OceanCamera,
        viewport: Size<i32, Logical>,
        gap: i32,
        split_bias: SplitBias,
    ) -> Vec<(Window, Rectangle<i32, Logical>)> {
        let dragged = self.drag_override.as_ref().map(|(surface, _, _)| surface);
        let reefs = self.reefs.iter().filter(|reef| {
            (self.shared_canvas
                || reef.layout.windows().iter().any(|window| {
                    window
                        .toplevel()
                        .is_some_and(|t| self.visible_on_output(t.wl_surface(), output))
                }))
                && reef_may_contribute_to_view(
                    reef.rect,
                    camera,
                    viewport,
                    dragged.is_some_and(|surface| reef.layout.contains(surface)),
                )
        });
        self.tiled_layouts_from_reefs(reefs, gap, split_bias)
    }

    pub fn make_floating(&mut self, surface: &WlSurface, gap: i32, split_bias: SplitBias) -> bool {
        let Some((window, rect)) =
            self.tiled_layouts(gap, split_bias)
                .into_iter()
                .find(|(window, _)| {
                    window
                        .toplevel()
                        .is_some_and(|toplevel| toplevel.wl_surface() == surface)
                })
        else {
            return false;
        };
        self.reefs
            .iter_mut()
            .any(|reef| reef.layout.remove(surface));
        self.attached_sizes.remove(surface);
        self.floating.insert(surface.clone(), (window, rect));
        self.raise_floating(surface);
        true
    }

    pub fn make_tiled(
        &mut self,
        surface: &WlSurface,
        output: &str,
        viewport: Size<i32, Logical>,
        target: Option<&WlSurface>,
        gap: i32,
        split_bias: SplitBias,
    ) -> bool {
        self.make_tiled_with_size(surface, output, viewport, target, false, gap, split_bias)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn make_tiled_with_size(
        &mut self,
        surface: &WlSurface,
        output: &str,
        viewport: Size<i32, Logical>,
        target: Option<&WlSurface>,
        preserve_size: bool,
        gap: i32,
        split_bias: SplitBias,
    ) -> bool {
        let Some((window, rect)) = self.floating.remove(surface) else {
            return false;
        };
        let attached_size = rect.size;
        self.floating_stack.retain(|candidate| candidate != surface);
        self.screen_pins.remove(surface);
        self.insert(output, viewport, window, target);
        if preserve_size {
            self.attached_sizes.insert(surface.clone(), attached_size);
            // Grow the reef to fit the preserved size instead of leaving
            // `centered_attached_rect` to clamp it down -- Ocean's whole
            // premise is a world that isn't bound to a fixed screen
            // rectangle, so a reattached window keeping its size should
            // push the reef outward, not get squeezed into whatever slot
            // a viewport-sized tree happened to leave. Classic's BspLayout
            // always divides a fixed output rect and never reaches this.
            self.grow_reef_to_fit(surface, attached_size, gap, split_bias);
        }
        true
    }

    /// Grows the reef containing `surface` -- within its own `auto_width`/
    /// `auto_height` flags -- until `surface`'s own slot is at least
    /// `needed`. Capped at the nearest other reef's edge so one reef's
    /// growth can never reach into another and reintroduce the exact
    /// overlap this path exists to avoid. If growth is disabled or capped
    /// before the slot is big enough, `centered_attached_rect`'s own clamp
    /// is still the backstop that keeps the render rect inside its slot.
    fn grow_reef_to_fit(
        &mut self,
        surface: &WlSurface,
        needed: Size<i32, Logical>,
        gap: i32,
        split_bias: SplitBias,
    ) {
        let Some(reef_index) = self
            .reefs
            .iter()
            .position(|reef| reef.layout.contains(surface))
        else {
            return;
        };
        let (max_w, max_h) = self.growth_ceiling(reef_index);
        // Measure the real BSP slot and grow iteratively; eight rounds bound
        // the work while using the same layout geometry as rendering.
        for _ in 0..8 {
            let reef = &self.reefs[reef_index];
            if !reef.auto_width && !reef.auto_height {
                return;
            }
            let Some(slot_size) = reef
                .layout
                .layout(reef.rect, gap, split_bias)
                .into_iter()
                .find(|(window, _)| {
                    window
                        .toplevel()
                        .is_some_and(|toplevel| toplevel.wl_surface() == surface)
                })
                .map(|(_, rect)| rect.size)
            else {
                return;
            };
            let deficit_w = if reef.auto_width {
                (needed.w - slot_size.w).max(0)
            } else {
                0
            };
            let deficit_h = if reef.auto_height {
                (needed.h - slot_size.h).max(0)
            } else {
                0
            };
            if deficit_w == 0 && deficit_h == 0 {
                return;
            }
            let reef = &mut self.reefs[reef_index];
            let new_w = grown_reef_edge(reef.rect.size.w, deficit_w, max_w);
            let new_h = grown_reef_edge(reef.rect.size.h, deficit_h, max_h);
            if new_w == reef.rect.size.w && new_h == reef.rect.size.h {
                return; // Capped by a neighboring reef; can't grow further.
            }
            reef.rect.size.w = new_w;
            reef.rect.size.h = new_h;
        }
    }

    /// The largest (width, height) `reefs[index]` could grow to, keeping its
    /// `rect.loc` fixed, without reaching another reef that currently spans
    /// its row/column. Deliberately axis-aligned rather than full 2D
    /// expansion math: reefs are user-configured landmarks meant to be laid
    /// out in a simple row or column (this project's own config included),
    /// and solving exact diagonal-neighbor clearance isn't worth it before
    /// that layout is something anyone actually uses.
    fn growth_ceiling(&self, index: usize) -> (i32, i32) {
        let rect = self.reefs[index].rect;
        let owner = self.reefs[index]
            .layout
            .windows()
            .iter()
            .find_map(|window| {
                window
                    .toplevel()
                    .and_then(|t| self.entry_output(t.wl_surface()))
            });
        // All edge and distance arithmetic runs in i64: two reefs at opposite
        // accepted coordinate limits are further apart than an i32 can hold.
        // The growth also stops where the reef's own far edge would pass
        // `i32::MAX`.
        let (x0, y0) = (i64::from(rect.loc.x), i64::from(rect.loc.y));
        let (x1, y1) = (x0 + i64::from(rect.size.w), y0 + i64::from(rect.size.h));
        let mut max_w = i64::from(i32::MAX) - x0;
        let mut max_h = i64::from(i32::MAX) - y0;
        for (other_index, other) in self.reefs.iter().enumerate() {
            if other_index == index {
                continue;
            }
            if owner.is_some_and(|owner| !self.reef_accepts_output(other, owner)) {
                continue;
            }
            let (ox0, oy0) = (i64::from(other.rect.loc.x), i64::from(other.rect.loc.y));
            let (ox1, oy1) = (
                ox0 + i64::from(other.rect.size.w),
                oy0 + i64::from(other.rect.size.h),
            );
            let y_overlap = y0 < oy1 && oy0 < y1;
            if y_overlap && ox0 >= x1 {
                max_w = max_w.min(ox0 - x0);
            }
            let x_overlap = x0 < ox1 && ox0 < x1;
            if x_overlap && oy0 >= y1 {
                max_h = max_h.min(oy0 - y0);
            }
        }
        let clamp = |ceiling: i64, current: i32| {
            i32::try_from(ceiling.max(i64::from(current))).unwrap_or(i32::MAX)
        };
        (clamp(max_w, rect.size.w), clamp(max_h, rect.size.h))
    }

    pub fn tiled_target_at_view(
        &self,
        surface: &WlSurface,
        output: &str,
        pointer_view: Point<f64, Logical>,
        gap: i32,
        split_bias: SplitBias,
    ) -> Option<WlSurface> {
        let camera = self.camera(output);
        let zoom = camera.zoom.max(0.05);
        let world = OceanPoint {
            x: camera.origin.x + pointer_view.x / zoom,
            y: camera.origin.y + pointer_view.y / zoom,
        };
        self.tiled_layouts(gap, split_bias)
            .into_iter()
            .filter_map(|(window, rect)| {
                let target = window.toplevel()?.wl_surface().clone();
                (target != *surface
                    && self.visible_on_output(&target, output)
                    && rectangle_contains_point(rect, world))
                .then_some(target)
            })
            .next()
    }

    pub fn swap_tiled(&mut self, first: &WlSurface, second: &WlSurface) -> bool {
        if first == second {
            return false;
        }
        let Some(first_reef) = self
            .reefs
            .iter()
            .position(|reef| reef.layout.contains(first))
        else {
            return false;
        };
        let Some(second_reef) = self
            .reefs
            .iter()
            .position(|reef| reef.layout.contains(second))
        else {
            return false;
        };
        if first_reef != second_reef {
            return false;
        }
        self.reefs[first_reef].layout.swap(first, second);
        true
    }

    /// Records `OceanTileMoveGrab`'s live drag position and current swap
    /// target for `placements()`/the border highlight to pick up, without
    /// touching the frozen reef tree. `hint` is the surface a release would
    /// swap into right now, or `None` when the pointer isn't over a valid
    /// target.
    pub fn set_tile_drag(
        &mut self,
        surface: WlSurface,
        rect: Rectangle<i32, Logical>,
        hint: Option<WlSurface>,
        output: String,
    ) {
        self.drag_override = Some((surface, rect, output));
        self.drag_hint = hint;
    }

    /// Ends a smart-tiling drag. Must run whenever `OceanTileMoveGrab` ends,
    /// however it ends -- a stale override otherwise pins a window at a
    /// phantom rectangle forever.
    pub fn clear_tile_drag(&mut self) {
        self.drag_override = None;
        self.drag_hint = None;
    }

    /// The surface a smart-tiling drag would swap into on release, for the
    /// magnet-highlight border. `None` outside an active drag or when the
    /// pointer isn't over a valid target.
    pub fn drag_hint(&self) -> Option<&WlSurface> {
        self.drag_hint.as_ref()
    }

    /// Floating windows, topmost first.
    pub fn floating_front_to_back(&self) -> &[WlSurface] {
        &self.floating_stack
    }

    pub fn raise_floating(&mut self, surface: &WlSurface) -> bool {
        if !self.floating.contains_key(surface) {
            return false;
        }
        self.floating_stack.retain(|candidate| candidate != surface);
        self.floating_stack.insert(0, surface.clone());
        true
    }

    fn ensure_floating(&mut self, surface: &WlSurface, gap: i32, split_bias: SplitBias) -> bool {
        self.floating.contains_key(surface) || self.make_floating(surface, gap, split_bias)
    }

    pub fn sink_window(
        &mut self,
        surface: &WlSurface,
        output: &str,
        viewport: Size<i32, Logical>,
        gap: i32,
        split_bias: SplitBias,
    ) -> bool {
        if !self.ensure_floating(surface, gap, split_bias) {
            return false;
        }
        let camera = self.camera(output);
        let Some((_, rect)) = self.floating.get_mut(surface) else {
            return false;
        };
        rect.loc.y =
            (camera.origin.y + viewport.h as f64 / camera.zoom.max(0.05) + gap.max(24) as f64)
                .round() as i32;
        self.screen_pins.remove(surface);
        true
    }

    pub fn surface_window(
        &mut self,
        surface: &WlSurface,
        gap: i32,
        split_bias: SplitBias,
    ) -> Option<Rectangle<i32, Logical>> {
        if !self.ensure_floating(surface, gap, split_bias) {
            return None;
        }
        let (_, rect) = self.floating.get_mut(surface)?;
        rect.loc.y = 0;
        self.screen_pins.remove(surface);
        Some(*rect)
    }

    pub fn dredge_nearest(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        gap: i32,
        split_bias: SplitBias,
    ) -> Option<WlSurface> {
        let camera = self.camera(output);
        let visible_bottom = camera.origin.y + viewport.h as f64 / camera.zoom.max(0.05);
        let view_center_x = camera.origin.x + viewport.w as f64 / camera.zoom.max(0.05) / 2.0;
        let candidate = self
            .world_layouts(gap, split_bias)
            .into_iter()
            .filter_map(|(window, rect, _)| {
                let surface = window.toplevel()?.wl_surface().clone();
                if self.screen_pins.contains_key(&surface)
                    || !self.visible_on_output(&surface, output)
                {
                    return None;
                }
                let dy = rect.loc.y as f64 - visible_bottom;
                (dy >= 0.0).then_some((
                    surface,
                    rect,
                    dy,
                    (rect.loc.x as f64 - view_center_x).abs(),
                ))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.3.total_cmp(&b.3)))?;
        if !self.ensure_floating(&candidate.0, gap, split_bias) {
            return None;
        }
        let (_, rect) = self.floating.get_mut(&candidate.0)?;
        let world_view_w = viewport.w as f64 / camera.zoom.max(0.05);
        let world_view_h = viewport.h as f64 / camera.zoom.max(0.05);
        rect.loc.x = (camera.origin.x + (world_view_w - rect.size.w as f64) / 2.0).round() as i32;
        rect.loc.y = (camera.origin.y + (world_view_h - rect.size.h as f64) / 2.0).round() as i32;
        self.screen_pins.remove(&candidate.0);
        Some(candidate.0)
    }

    pub fn set_floating_rect(
        &mut self,
        surface: &WlSurface,
        rect: Rectangle<i32, Logical>,
    ) -> bool {
        let Some((_, current)) = self.floating.get_mut(surface) else {
            return false;
        };
        *current = rect;
        true
    }

    /// Applies a keyboard resize to the reef BSP tree that owns `surface`.
    /// Reef geometry is the authoritative Ocean tiling area; no output-mode
    /// or camera-space dimensions participate in this world-space update.
    pub fn resize_tiled_by(
        &mut self,
        surface: &WlSurface,
        axis: Axis,
        delta_pixels: f64,
        split_bias: SplitBias,
    ) -> bool {
        let Some(reef) = self
            .reefs
            .iter_mut()
            .find(|reef| reef.layout.contains(surface))
        else {
            return false;
        };
        reef.layout
            .resize_target_by(surface, reef.rect, split_bias, axis, delta_pixels)
    }

    pub fn floating_rect(&self, surface: &WlSurface) -> Option<Rectangle<i32, Logical>> {
        self.floating.get(surface).map(|(_, rect)| *rect)
    }

    /// An explicit monitor move changes ownership without changing a pin's
    /// viewport size or scale. Its dormant world rect follows the new camera.
    pub(crate) fn transfer_floating_to_output(
        &mut self,
        surface: &WlSurface,
        output: &str,
        mut rect: Rectangle<i32, Logical>,
        viewport: Size<i32, Logical>,
    ) -> bool {
        if !self.floating.contains_key(surface) {
            return false;
        }
        let camera = self.camera(output);
        if let Some(pin) = self.screen_pins.get_mut(surface) {
            pin.output = output.to_string();
            self.clamp_screen_pins(output, viewport);
            let pin = &self.screen_pins[surface];
            rect.loc = (
                (camera.origin.x + pin.viewport_loc.x / camera.zoom.max(0.05)).round() as i32,
                (camera.origin.y + pin.viewport_loc.y / camera.zoom.max(0.05)).round() as i32,
            )
                .into();
        }
        self.set_floating_rect(surface, rect);
        self.entry_outputs
            .insert(surface.clone(), output.to_string());
        true
    }

    /// Every surface Ocean currently treats as freely floating (a world
    /// rect, not a reef tile). Read-only iteration for F1 full-tier
    /// float-physics' per-tick candidate scan, which needs to consider
    /// floating windows under either spatial engine uniformly.
    pub fn floating_surfaces(&self) -> impl Iterator<Item = &WlSurface> {
        self.floating.keys()
    }

    pub fn world_rect(
        &self,
        surface: &WlSurface,
        gap: i32,
        split_bias: SplitBias,
    ) -> Option<Rectangle<i32, Logical>> {
        self.floating_rect(surface).or_else(|| {
            self.tiled_layouts(gap, split_bias)
                .into_iter()
                .find_map(|(window, rect)| {
                    window
                        .toplevel()
                        .is_some_and(|toplevel| toplevel.wl_surface() == surface)
                        .then_some(rect)
                })
        })
    }

    pub(crate) fn viewport_world_bounds(
        &self,
        output: &str,
        viewport: Size<i32, Logical>,
    ) -> (f64, f64, f64, f64) {
        let camera = self.camera(output);
        let zoom = camera.zoom.max(0.05);
        (
            camera.origin.x,
            camera.origin.y,
            viewport.w.max(0) as f64 / zoom,
            viewport.h.max(0) as f64 / zoom,
        )
    }

    pub fn pin_to_screen(&mut self, surface: &WlSurface, output: &str) -> bool {
        if self.screen_pins.contains_key(surface) {
            return true;
        }
        let Some((_, rect)) = self.floating.get(surface) else {
            return false;
        };
        let camera = self.camera(output);
        self.screen_pins.insert(
            surface.clone(),
            OceanScreenPin {
                output: output.to_string(),
                viewport_loc: Point::from((
                    (rect.loc.x as f64 - camera.origin.x) * camera.zoom,
                    (rect.loc.y as f64 - camera.origin.y) * camera.zoom,
                )),
                size: Size::from((
                    (rect.size.w as f64 * camera.zoom).round().max(1.0) as i32,
                    (rect.size.h as f64 * camera.zoom).round().max(1.0) as i32,
                )),
                view_scale: camera.zoom,
            },
        );
        true
    }

    pub fn is_screen_pinned(&self, surface: &WlSurface) -> bool {
        self.screen_pins.contains_key(surface)
    }

    pub(crate) fn screen_pin_view_scale(&self, surface: &WlSurface) -> Option<f64> {
        self.screen_pins
            .get(surface)
            .map(|pin| pin.view_scale.max(0.05))
    }

    /// Keeps screen-pinned windows reachable when an output's logical
    /// viewport shrinks after a scale or transform change. Pins are stored
    /// in output-local coordinates, so world geometry and camera state stay
    /// untouched.
    pub(crate) fn clamp_screen_pins(&mut self, output: &str, viewport: Size<i32, Logical>) {
        let bounds = Rectangle::new((0, 0).into(), viewport);
        for pin in self
            .screen_pins
            .values_mut()
            .filter(|pin| pin.output == output)
        {
            let rect = Rectangle::new(
                (
                    pin.viewport_loc.x.round() as i32,
                    pin.viewport_loc.y.round() as i32,
                )
                    .into(),
                pin.size,
            );
            let clamped = crate::state::clamp_rect_visible(rect, bounds);
            pin.viewport_loc = clamped.loc.to_f64();
        }
    }

    /// Rebuilds an existing screen pin from the floating window's current
    /// world rectangle. Unlike `unpin_from_screen`, this deliberately does
    /// not restore the old viewport position first: callers use it after an
    /// interactive move or rule placement has already authored a new rect.
    pub fn refresh_screen_pin(&mut self, surface: &WlSurface, output: &str) -> bool {
        if self.screen_pins.remove(surface).is_none() {
            return false;
        }
        self.pin_to_screen(surface, output)
    }

    pub fn unpin_from_screen(&mut self, surface: &WlSurface) -> bool {
        let Some(pin) = self.screen_pins.remove(surface) else {
            return false;
        };
        let camera = self.camera(&pin.output);
        if let Some((_, rect)) = self.floating.get_mut(surface) {
            rect.loc = Point::from((
                (camera.origin.x + pin.viewport_loc.x / camera.zoom.max(0.05)).round() as i32,
                (camera.origin.y + pin.viewport_loc.y / camera.zoom.max(0.05)).round() as i32,
            ));
        }
        true
    }

    pub(crate) fn world_layouts(
        &self,
        gap: i32,
        split_bias: SplitBias,
    ) -> Vec<(Window, Rectangle<i32, Logical>, PlacementKind)> {
        self.world_layouts_from_tiled(self.tiled_layouts(gap, split_bias))
    }

    pub(crate) fn world_layouts_from_tiled(
        &self,
        tiled: Vec<(Window, Rectangle<i32, Logical>)>,
    ) -> Vec<(Window, Rectangle<i32, Logical>, PlacementKind)> {
        self.floating_stack
            .iter()
            .filter_map(|surface| self.floating.get(surface))
            .map(|(window, rect)| (window.clone(), *rect, PlacementKind::Floating))
            .chain(
                tiled
                    .into_iter()
                    .map(|(window, rect)| (window, rect, PlacementKind::Tiled)),
            )
            .collect()
    }

    /// Produces one output camera's view of the shared world. World geometry
    /// stays unchanged; only `view_offset` translates it into this viewport.
    pub(crate) fn placements(
        &self,
        output: &str,
        output_geo: Rectangle<i32, Logical>,
        gap: i32,
        split_bias: SplitBias,
    ) -> Vec<PlacedWindow> {
        let camera = self.camera(output);
        let tiled = self.tiled_layouts_for_view(output, camera, output_geo.size, gap, split_bias);
        let mut layouts = self.world_layouts_from_tiled(tiled);
        // Floating entries were collected first and are already frontmost.
        // Reverse only the tiled suffix so cascade/BSP tree order mirrors
        // Classic's front-to-back renderer contract.
        let floating_count = layouts
            .iter()
            .take_while(|(_, _, kind)| *kind == PlacementKind::Floating)
            .count();
        debug_assert_eq!(
            floating_count,
            self.floating.len(),
            "Ocean floating map and stack must contain the same live surfaces"
        );
        layouts[floating_count..].reverse();
        // A tiled window mid `OceanTileMoveGrab` drag renders at its live
        // dragged rectangle instead of its frozen reef slot, lifted to the
        // front like a floating window -- the tree itself stays untouched
        // until the gesture ends, see `set_tile_drag`'s doc comment.
        if let Some((surface, rect, drag_output)) = &self.drag_override {
            layouts.retain(|(window, _, _)| {
                window.toplevel().is_none_or(|t| t.wl_surface() != surface)
            });
            if drag_output == output {
                if let Some(window) = self.window(surface) {
                    layouts.insert(0, (window, *rect, PlacementKind::Floating));
                }
            }
        }
        layouts
            .into_iter()
            .filter_map(|(window, rect, kind)| {
                if window.toplevel().is_some_and(|t| {
                    !self.visible_on_output(t.wl_surface(), output)
                        && !self
                            .drag_override
                            .as_ref()
                            .is_some_and(|(surface, _, owner)| {
                                surface == t.wl_surface() && owner == output
                            })
                }) {
                    return None;
                }
                let pin = window
                    .toplevel()
                    .and_then(|toplevel| self.screen_pins.get(toplevel.wl_surface()));
                if let Some(pin) = pin {
                    if pin.output != output {
                        return None;
                    }
                    let rect = Rectangle::new(
                        output_geo.loc
                            + Point::from((
                                pin.viewport_loc.x.round() as i32,
                                pin.viewport_loc.y.round() as i32,
                            )),
                        pin.size,
                    );
                    return Some(
                        PlacedWindow::authoritative(window, rect)
                            .with_view_scale(pin.view_scale)
                            .fit_content_to_placement()
                            .with_kind(kind),
                    );
                }
                visible_through_camera(rect, camera, output_geo.size).then(|| {
                    let view_rect = world_to_view_rect(rect, camera, output_geo.loc);
                    PlacedWindow::authoritative(window, view_rect)
                        .with_view_scale(camera.zoom)
                        .fit_content_to_placement()
                        .with_kind(kind)
                })
            })
            .collect()
    }
}

/// World-space rect -> view-space rect for one output's camera:
/// `output_loc + (rect - camera.origin) * zoom`. Shared by the placement
/// builder and ripple anchoring, so ripples land on the same rendered
/// window the camera actually shows.
pub(crate) fn world_to_view_rect(
    rect: Rectangle<i32, Logical>,
    camera: OceanCamera,
    output_loc: Point<i32, Logical>,
) -> Rectangle<i32, Logical> {
    Rectangle::new(
        Point::from((
            output_loc.x + ((rect.loc.x as f64 - camera.origin.x) * camera.zoom).round() as i32,
            output_loc.y + ((rect.loc.y as f64 - camera.origin.y) * camera.zoom).round() as i32,
        )),
        Size::from((
            (rect.size.w as f64 * camera.zoom).round().max(1.0) as i32,
            (rect.size.h as f64 * camera.zoom).round().max(1.0) as i32,
        )),
    )
}

fn nearest_reef(reefs: &[OceanReef], point: OceanPoint) -> Option<usize> {
    reefs
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            distance_to_rect(a.rect, point).total_cmp(&distance_to_rect(b.rect, point))
        })
        .map(|(index, _)| index)
}

fn distance_to_rect(rect: Rectangle<i32, Logical>, point: OceanPoint) -> f64 {
    let left = rect.loc.x as f64;
    let top = rect.loc.y as f64;
    let right = left + rect.size.w as f64;
    let bottom = top + rect.size.h as f64;
    let dx = if point.x < left {
        left - point.x
    } else if point.x > right {
        point.x - right
    } else {
        0.0
    };
    let dy = if point.y < top {
        top - point.y
    } else if point.y > bottom {
        point.y - bottom
    } else {
        0.0
    };
    dx * dx + dy * dy
}

/// Clamped to `slot`'s own bounds: a preserved floating size larger than the
/// slot it reattached into must never bleed into a neighboring tile's area,
/// even though centering alone would happily do that. Smaller than the slot
/// still centers at its natural size instead of stretching to fill it.
fn centered_attached_rect(
    slot: Rectangle<i32, Logical>,
    size: Size<i32, Logical>,
) -> Rectangle<i32, Logical> {
    let size = Size::from((size.w.min(slot.size.w), size.h.min(slot.size.h)));
    Rectangle::new(
        Point::from((
            slot.loc.x + (slot.size.w - size.w) / 2,
            slot.loc.y + (slot.size.h - size.h) / 2,
        )),
        size,
    )
}

fn rectangle_contains_point(rect: Rectangle<i32, Logical>, point: OceanPoint) -> bool {
    point.x >= rect.loc.x as f64
        && point.y >= rect.loc.y as f64
        && point.x < (rect.loc.x + rect.size.w) as f64
        && point.y < (rect.loc.y + rect.size.h) as f64
}

fn visible_through_camera(
    rect: Rectangle<i32, Logical>,
    camera: OceanCamera,
    viewport: Size<i32, Logical>,
) -> bool {
    let left = (rect.loc.x as f64 - camera.origin.x) * camera.zoom;
    let top = (rect.loc.y as f64 - camera.origin.y) * camera.zoom;
    let right = left + rect.size.w as f64 * camera.zoom;
    let bottom = top + rect.size.h as f64 * camera.zoom;
    right > 0.0 && bottom > 0.0 && left < viewport.w as f64 && top < viewport.h as f64
}

fn reef_may_contribute_to_view(
    rect: Rectangle<i32, Logical>,
    camera: OceanCamera,
    viewport: Size<i32, Logical>,
    contains_dragged_tile: bool,
) -> bool {
    contains_dragged_tile || visible_through_camera(rect, camera, viewport)
}

#[cfg(test)]
#[path = "ocean_test_protocol.rs"]
pub(crate) mod test_protocol;

#[cfg(test)]
mod tests {
    use super::test_protocol::ProtocolFixture;
    use super::*;
    use crate::config::{OceanBookmarkConfig, OceanReefConfig};

    #[test]
    fn reef_growth_saturates_and_caps_each_edge() {
        assert_eq!(
            grown_reef_edge(1920, i32::MAX, i32::MAX),
            MAX_REEF_GROWTH_EDGE
        );
        assert_eq!(grown_reef_edge(1920, 100, i32::MAX), 2020);
        assert_eq!(grown_reef_edge(1920, 100, 1950), 1950);
        assert_eq!(
            grown_reef_edge(i32::MAX - 1, 10, i32::MAX),
            i32::MAX - 1,
            "an edge already past the cap never shrinks"
        );
    }

    fn reef_at(name: &str, x: i32, y: i32, w: i32, h: i32) -> OceanReef {
        OceanReef::new(
            name.to_string(),
            Rectangle::new((x, y).into(), (w, h).into()),
            true,
            true,
            false,
        )
    }

    #[test]
    fn growth_ceiling_survives_reefs_at_opposite_coordinate_limits() {
        let ocean = OceanSpace {
            reefs: vec![
                reef_at("left", -1_073_741_824, 0, 100, 100),
                reef_at("right", 1_073_741_824, 0, 100, 100),
                reef_at("below", -1_073_741_824, 1_073_741_824, 100, 100),
            ],
            ..Default::default()
        };
        // The two reefs are 2147483648 apart on x, which does not fit an i32.
        let (max_w, max_h) = ocean.growth_ceiling(0);
        assert_eq!(max_w, i32::MAX);
        assert_eq!(max_h, 1_073_741_824);
        let (max_w, _) = ocean.growth_ceiling(1);
        assert_eq!(max_w, i32::MAX - 1_073_741_824);
    }

    #[test]
    fn growth_ceiling_stops_where_the_far_edge_would_pass_i32_max() {
        let ocean = OceanSpace {
            reefs: vec![reef_at("edge", i32::MAX - 1000, i32::MAX - 500, 640, 360)],
            ..Default::default()
        };
        assert_eq!(ocean.growth_ceiling(0), (1000, 500));
    }

    #[test]
    fn reattaching_a_huge_floating_window_near_the_coordinate_edge_does_not_overflow() {
        let mut protocol = ProtocolFixture::new();
        let window = protocol.window();
        let surface = window.toplevel().unwrap().wl_surface().clone();
        let mut ocean = OceanSpace::default();
        let home = i32::MAX - 1000;
        ocean.bookmarks.insert(
            "home".to_string(),
            OceanPoint {
                x: f64::from(home),
                y: 0.0,
            },
        );
        ocean.push_migrated_floating(
            surface.clone(),
            window,
            Rectangle::new((0, 0).into(), (1 << 30, 1 << 30).into()),
            "out",
        );
        assert!(ocean.make_tiled_with_size(
            &surface,
            "out",
            (640, 360).into(),
            None,
            true,
            8,
            SplitBias::Auto,
        ));
        for reef in &ocean.reefs {
            assert!(
                reef.rect.loc.x.checked_add(reef.rect.size.w).is_some(),
                "reef {:?} overflows i32 on x",
                reef.rect
            );
            assert!(reef.rect.loc.y.checked_add(reef.rect.size.h).is_some());
        }
    }

    #[test]
    fn tiled_monitor_drag_previews_without_changing_owner_and_preserves_app_metadata() {
        let mut protocol = ProtocolFixture::new();
        let window = protocol.window();
        let surface = window.toplevel().unwrap().wl_surface().clone();
        let mut ocean = OceanSpace::default();
        let viewport = (1280, 720).into();
        ocean.insert("left", viewport, window, None);
        let order = ocean.app_order.clone();
        let geometry = Rectangle::new((1280, 0).into(), viewport);
        let rect = Rectangle::new((50, 50).into(), (400, 300).into());
        ocean.set_tile_drag(surface.clone(), rect, None, "right".into());
        assert_eq!(ocean.entry_outputs.get(&surface).unwrap(), "left");
        let preview = ocean.placements("right", geometry, 8, SplitBias::Auto);
        assert_eq!(preview.len(), 1);
        assert_eq!(preview[0].rect.loc, geometry.loc + rect.loc);
        assert!(ocean
            .placements("left", geometry, 8, SplitBias::Auto)
            .is_empty());
        ocean.clear_tile_drag();
        assert!(ocean
            .placements("right", geometry, 8, SplitBias::Auto)
            .is_empty());
        assert_eq!(ocean.entry_outputs.get(&surface).unwrap(), "left");
        assert!(ocean
            .move_tiled_to_output(&surface, "right", viewport, None)
            .is_some());
        assert_eq!(ocean.entry_outputs.get(&surface).unwrap(), "right");
        assert_eq!(ocean.app_order, order);
        assert!(ocean.is_tiled(&surface));
        assert!(ocean
            .placements("left", geometry, 8, SplitBias::Auto)
            .is_empty());
        assert_eq!(
            ocean
                .placements("right", geometry, 8, SplitBias::Auto)
                .len(),
            1
        );
    }

    #[test]
    fn independent_views_exclude_foreign_tiles_and_floats_and_shared_mode_can_reload() {
        let mut protocol = ProtocolFixture::new();
        let a = protocol.window();
        let b = protocol.window();
        let c = protocol.window();
        let mut ocean = OceanSpace::default();
        let viewport = (2048, 1152).into();
        let geometry = Rectangle::new((1920, 0).into(), viewport);
        ocean.insert("qhd", viewport, a, None);
        ocean.insert("fhd", (1920, 1080).into(), b, None);
        ocean.push_migrated_floating(
            c.toplevel().unwrap().wl_surface().clone(),
            c,
            Rectangle::new((100, 100).into(), (500, 400).into()),
            "fhd",
        );
        assert_eq!(
            ocean.reefs.len(),
            2,
            "each monitor needs a separate BSP tree"
        );
        let camera = OceanCamera {
            origin: OceanPoint {
                x: -1000.0,
                y: -500.0,
            },
            zoom: 0.25,
        };
        ocean.cameras.insert("qhd".to_string(), camera);
        ocean.cameras.insert("fhd".to_string(), camera);
        assert_eq!(
            ocean.placements("qhd", geometry, 8, SplitBias::Auto).len(),
            1
        );
        assert_eq!(
            ocean.placements("fhd", geometry, 8, SplitBias::Auto).len(),
            2
        );
        ocean.set_shared_canvas(true);
        assert_eq!(
            ocean.placements("qhd", geometry, 8, SplitBias::Auto).len(),
            3
        );
        assert_eq!(
            ocean.placements("fhd", geometry, 8, SplitBias::Auto).len(),
            3
        );
        ocean.set_shared_canvas(false);
        assert_eq!(
            ocean.placements("qhd", geometry, 8, SplitBias::Auto).len(),
            1
        );
    }

    #[test]
    fn pinned_migration_keeps_output_and_viewport_rect_after_camera_travel() {
        let mut protocol = ProtocolFixture::new();
        let window = protocol.window();
        let surface = window.toplevel().unwrap().wl_surface().clone();
        let mut ocean = OceanSpace::default();
        ocean.set_camera_origin("fhd", OceanPoint { x: 8000.0, y: 0.0 });
        ocean.push_migrated_floating(
            surface.clone(),
            window,
            Rectangle::new((8100, 50).into(), (600, 400).into()),
            "fhd",
        );
        assert!(ocean.pin_to_screen(&surface, "fhd"));
        ocean.set_camera_origin(
            "fhd",
            OceanPoint {
                x: 14000.0,
                y: 2000.0,
            },
        );
        ocean.set_shared_canvas(true);
        assert!(ocean
            .placements(
                "qhd",
                Rectangle::new((1920, 0).into(), (2048, 1152).into()),
                8,
                SplitBias::Auto
            )
            .is_empty());
        let (_, _, _, _, pins) = ocean.drain_for_classic();
        assert_eq!(
            pins[&surface],
            (
                "fhd".to_string(),
                Rectangle::new((100, 50).into(), (600, 400).into())
            )
        );
    }

    #[test]
    fn configured_start_region_is_available_on_both_independent_monitors() {
        let mut protocol = ProtocolFixture::new();
        let mut ocean = OceanSpace::from_config(&OceanConfig {
            reefs: vec![
                OceanReefConfig {
                    name: "home".into(),
                    x: 0,
                    y: 0,
                    width: Some(1000),
                    height: Some(800),
                },
                OceanReefConfig {
                    name: "code".into(),
                    x: 4000,
                    y: 0,
                    width: Some(1000),
                    height: Some(800),
                },
            ],
            ..Default::default()
        });
        let a = protocol.window();
        let b = protocol.window();
        ocean.insert("left", (1000, 800).into(), a, None);
        ocean.insert("right", (1000, 800).into(), b, None);
        let geometry = Rectangle::new((0, 0).into(), (1000, 800).into());
        assert_eq!(
            ocean.placements("left", geometry, 8, SplitBias::Auto).len(),
            1
        );
        assert_eq!(
            ocean
                .placements("right", geometry, 8, SplitBias::Auto)
                .len(),
            1
        );
        assert_eq!(ocean.reefs.len(), 3);
        let c = protocol.window();
        ocean.insert("right", (1000, 800).into(), c, None);
        assert_eq!(
            ocean.reefs.len(),
            3,
            "later openings reuse the private tree"
        );
        assert_eq!(
            ocean
                .placements("right", geometry, 8, SplitBias::Auto)
                .len(),
            2
        );
        assert_eq!(
            ocean.placements("left", geometry, 8, SplitBias::Auto)[0]
                .rect
                .size,
            (984, 784).into()
        );
    }

    #[test]
    fn shared_view_can_pin_a_foreign_window_then_reload_independent() {
        let mut protocol = ProtocolFixture::new();
        let window = protocol.window();
        let surface = window.toplevel().unwrap().wl_surface().clone();
        let mut ocean = OceanSpace::from_config(&OceanConfig {
            shared_canvas: true,
            ..Default::default()
        });
        ocean.push_migrated_floating(
            surface.clone(),
            window,
            Rectangle::new((100, 100).into(), (600, 400).into()),
            "right",
        );
        assert!(ocean.pin_to_screen(&surface, "left"));
        assert_eq!(ocean.entry_output(&surface), Some("left"));
        let geometry = Rectangle::new((0, 0).into(), (1000, 800).into());
        for shared in [true, false] {
            ocean.set_shared_canvas(shared);
            assert_eq!(
                ocean.placements("left", geometry, 8, SplitBias::Auto).len(),
                1
            );
            assert!(ocean
                .placements("right", geometry, 8, SplitBias::Auto)
                .is_empty());
        }
    }

    #[test]
    fn app_slots_follow_monitor_membership_and_shared_policy() {
        let mut protocol = ProtocolFixture::new();
        let mut ocean = OceanSpace::default();
        let mut surfaces = Vec::new();
        for owner in ["fhd", "qhd", "fhd", "qhd"] {
            let window = protocol.window();
            let surface = window.toplevel().unwrap().wl_surface().clone();
            ocean.insert(owner, (1000, 800).into(), window, None);
            ocean.record_app_opened(surface.clone());
            surfaces.push(surface);
        }
        assert_eq!(ocean.app_slot_on_output("qhd", 1), Some(&surfaces[1]));
        assert_eq!(ocean.app_slot_on_output("fhd", 2), Some(&surfaces[2]));
        assert!(ocean.app_slot_on_output("qhd", 3).is_none());
        ocean.set_shared_canvas(true);
        assert_eq!(ocean.app_slot_on_output("qhd", 1), Some(&surfaces[0]));
    }

    #[test]
    fn switching_a_mixed_shared_tree_to_independent_keeps_future_openings_separate() {
        let mut protocol = ProtocolFixture::new();
        let mut ocean = OceanSpace::from_config(&OceanConfig {
            shared_canvas: true,
            ..Default::default()
        });
        let a = protocol.window();
        let b = protocol.window();
        ocean.insert("qhd", (1000, 800).into(), a, None);
        ocean.insert("fhd", (1000, 800).into(), b, None);
        assert_eq!(ocean.reefs.len(), 1);
        ocean.set_shared_canvas(false);
        assert_eq!(ocean.reefs.len(), 2);
        let c = protocol.window();
        ocean.insert("qhd", (1000, 800).into(), c, None);
        assert_eq!(ocean.reefs.len(), 2);
        let geometry = Rectangle::new((0, 0).into(), (1000, 800).into());
        assert_eq!(
            ocean.placements("qhd", geometry, 8, SplitBias::Auto).len(),
            2
        );
        let fhd = ocean.placements("fhd", geometry, 8, SplitBias::Auto);
        assert_eq!(fhd.len(), 1);
        assert_eq!(
            fhd[0].rect.size,
            (984, 784).into(),
            "foreign openings do not split this monitor's tile"
        );
    }

    #[test]
    fn independent_viewport_growth_and_depth_ignore_foreign_geometry() {
        let mut protocol = ProtocolFixture::new();
        let mut ocean = OceanSpace::default();
        let small = protocol.window();
        let surface = small.toplevel().unwrap().wl_surface().clone();
        ocean.insert("small", (1000, 800).into(), small, None);
        let large = protocol.window();
        ocean.insert("large", (3000, 1800).into(), large, None);
        ocean.ensure_default_reef("large", (3200, 2000).into());
        assert_eq!(
            ocean.world_rect(&surface, 8, SplitBias::Auto).unwrap().size,
            (984, 784).into()
        );
        let small_index = ocean
            .reefs
            .iter()
            .position(|reef| reef.layout.contains(&surface))
            .unwrap();
        let large_index = 1 - small_index;
        ocean.reefs[large_index].rect.loc = (1000, 0).into();
        assert_eq!(ocean.growth_ceiling(small_index).0, i32::MAX);
        ocean.set_shared_canvas(true);
        assert_eq!(ocean.growth_ceiling(small_index).0, 1000);
        ocean.set_shared_canvas(false);
        ocean.reefs[large_index].rect.loc.y = 2400;
        assert!(!ocean.navigate_depth("small", (1000, 800).into(), true, (Duration::ZERO, 0.0)));
        ocean.set_shared_canvas(true);
        assert!(ocean.navigate_depth("small", (1000, 800).into(), true, (Duration::ZERO, 0.0)));
        assert_eq!(ocean.camera("small").origin.y, 2400.0);
    }

    #[test]
    fn shared_group_tabs_stay_in_their_region_after_switching_to_independent() {
        let mut protocol = ProtocolFixture::new();
        let mut ocean = OceanSpace::from_config(&OceanConfig {
            shared_canvas: true,
            ..Default::default()
        });
        let a = protocol.window();
        let b = protocol.window();
        let a_surface = a.toplevel().unwrap().wl_surface().clone();
        let b_surface = b.toplevel().unwrap().wl_surface().clone();
        ocean.insert("left", (1000, 800).into(), a.clone(), None);
        ocean.insert("right", (1000, 800).into(), b.clone(), Some(&a_surface));
        assert!(ocean.detach_tiled_for_group(&b_surface).is_some());
        ocean.set_shared_canvas(false);
        assert!(ocean.replace_tiled_group_leaf(&a_surface, &b));
        assert_eq!(ocean.entry_output(&b_surface), Some("left"));
        let geometry = Rectangle::new((0, 0).into(), (1000, 800).into());
        assert!(ocean
            .placements("right", geometry, 8, SplitBias::Auto)
            .is_empty());
        assert_eq!(
            ocean.placements("left", geometry, 8, SplitBias::Auto).len(),
            1
        );
        assert!(ocean.insert_tiled_next_to(&b_surface, a));
        assert_eq!(
            ocean.placements("left", geometry, 8, SplitBias::Auto).len(),
            2
        );
    }

    #[test]
    fn cameras_are_independent_views_of_one_world() {
        let mut ocean = OceanSpace::from_config(&OceanConfig::default());
        ocean.ensure_default_reef("main", Size::from((1200, 800)));
        ocean.pan("left", 300.0, 40.0);
        ocean.pan("right", -75.0, 900.0);

        assert_eq!(
            ocean.camera("left").origin,
            OceanPoint { x: 300.0, y: 40.0 }
        );
        assert_eq!(
            ocean.camera("right").origin,
            OceanPoint { x: -75.0, y: 900.0 }
        );
    }

    #[test]
    fn camera_animation_continues_only_its_output_and_expires_without_rendering() {
        let mut ocean = OceanSpace::from_config(&OceanConfig::default());
        ocean.set_camera(
            "moving",
            OceanCamera {
                origin: OceanPoint { x: 300.0, y: 40.0 },
                zoom: 1.0,
            },
            Duration::from_secs(1),
            0.0,
            None,
        );
        assert!(ocean.has_active_camera_motion());
        assert!(ocean.has_active_camera_motion_on("moving"));
        assert!(!ocean.has_active_camera_motion_on("idle"));
        ocean.camera_motions.get_mut("moving").unwrap().started =
            Instant::now() - Duration::from_secs(2);
        assert!(!ocean.has_active_camera_motion_on("moving"));
        ocean.prune_completed_camera_motions();
        assert!(ocean.camera_motions.is_empty());
        assert_eq!(
            ocean.camera("moving").origin,
            OceanPoint { x: 300.0, y: 40.0 }
        );
    }

    #[test]
    fn viewport_bounds_are_expressed_in_camera_world_coordinates() {
        let mut ocean = OceanSpace::from_config(&OceanConfig::default());
        ocean.cameras.insert(
            "nested".to_string(),
            OceanCamera {
                origin: OceanPoint { x: 125.0, y: -40.0 },
                zoom: 2.0,
            },
        );

        assert_eq!(
            ocean.viewport_world_bounds("nested", Size::from((1000, 700))),
            (125.0, -40.0, 500.0, 350.0)
        );
    }

    #[test]
    fn named_bookmarks_return_a_camera_without_moving_another() {
        let config = OceanConfig {
            reefs: Vec::new(),
            bookmarks: vec![OceanBookmarkConfig {
                name: "code".to_string(),
                x: 2200.5,
                y: -40.0,
            }],
            ..OceanConfig::default()
        };
        let mut ocean = OceanSpace::from_config(&config);
        ocean.pan("other", 8.0, 9.0);

        assert!(ocean.jump_to_bookmark("main", "code"));
        assert_eq!(
            ocean.camera("main").origin,
            OceanPoint {
                x: 2200.5,
                y: -40.0
            }
        );
        assert_eq!(ocean.camera("other").origin, OceanPoint { x: 8.0, y: 9.0 });
        assert!(!ocean.jump_to_bookmark("main", "missing"));
    }

    #[test]
    fn nearest_reef_uses_world_distance_not_list_order() {
        let ocean = OceanSpace::from_config(&OceanConfig {
            reefs: vec![
                OceanReefConfig {
                    name: "home".to_string(),
                    x: 0,
                    y: 0,
                    width: Some(1000),
                    height: Some(800),
                },
                OceanReefConfig {
                    name: "deep".to_string(),
                    x: 0,
                    y: 2000,
                    width: Some(1000),
                    height: Some(800),
                },
            ],
            bookmarks: Vec::new(),
            ..OceanConfig::default()
        });

        assert_eq!(
            nearest_reef(
                &ocean.reefs,
                OceanPoint {
                    x: 500.0,
                    y: 2300.0
                }
            ),
            Some(1)
        );
    }

    #[test]
    fn growth_ceiling_stops_at_a_neighboring_reef_sharing_its_row() {
        let ocean = OceanSpace::from_config(&OceanConfig {
            reefs: vec![
                OceanReefConfig {
                    name: "home".to_string(),
                    x: 0,
                    y: 0,
                    width: Some(1000),
                    height: Some(800),
                },
                // Same row (y-ranges overlap): caps rightward growth.
                OceanReefConfig {
                    name: "code".to_string(),
                    x: 4000,
                    y: 0,
                    width: Some(1000),
                    height: Some(800),
                },
                // Neither row nor column shared with "home": must not
                // constrain its growth in either axis.
                OceanReefConfig {
                    name: "deep".to_string(),
                    x: 2000,
                    y: 5000,
                    width: Some(1000),
                    height: Some(800),
                },
            ],
            bookmarks: Vec::new(),
            ..OceanConfig::default()
        });

        let (max_w, max_h) = ocean.growth_ceiling(0);
        assert_eq!(max_w, 4000); // stops right at "code"'s left edge
        assert_eq!(max_h, i32::MAX); // "deep" doesn't share home's row
    }

    #[test]
    fn growth_ceiling_is_unbounded_with_no_neighbors() {
        let ocean = OceanSpace::from_config(&OceanConfig {
            reefs: vec![OceanReefConfig {
                name: "home".to_string(),
                x: 0,
                y: 0,
                width: Some(1000),
                height: Some(800),
            }],
            bookmarks: Vec::new(),
            ..OceanConfig::default()
        });

        assert_eq!(ocean.growth_ceiling(0), (i32::MAX, i32::MAX));
    }

    #[test]
    fn auto_dimensions_follow_larger_real_viewports_while_fixed_ones_stay_fixed() {
        let mut ocean = OceanSpace::from_config(&OceanConfig {
            reefs: vec![OceanReefConfig {
                name: "wide".to_string(),
                x: 0,
                y: 0,
                width: None,
                height: Some(1200),
            }],
            bookmarks: Vec::new(),
            ..OceanConfig::default()
        });

        assert!(ocean.ensure_default_reef("main", Size::from((1920, 1080))));
        assert_eq!(ocean.reefs[0].rect.size, Size::from((1920, 1200)));
        assert!(ocean.ensure_default_reef("main", Size::from((3440, 1440))));
        assert_eq!(ocean.reefs[0].rect.size, Size::from((3440, 1200)));
        assert!(!ocean.ensure_default_reef("main", Size::from((2560, 1080))));
    }

    #[test]
    fn home_bookmark_gets_an_implicit_reef_when_configured_reefs_start_elsewhere() {
        let mut ocean = OceanSpace::from_config(&OceanConfig {
            reefs: vec![OceanReefConfig {
                name: "code".to_string(),
                x: 4000,
                y: 0,
                width: None,
                height: None,
            }],
            bookmarks: vec![OceanBookmarkConfig {
                name: "home".to_string(),
                x: 0.0,
                y: 0.0,
            }],
            ..OceanConfig::default()
        });

        assert!(ocean.ensure_default_reef("main", Size::from((1000, 800))));
        assert_eq!(ocean.reefs.len(), 2);
        assert_eq!(ocean.reefs[1].rect.loc, Point::from((0, 0)));
        assert_eq!(ocean.ensure_camera("winit-0").origin, OceanPoint::default());

        ocean.pan("winit-0", 640.0, 320.0);
        let camera = ocean.camera("winit-0");
        assert!(ocean.anchor_empty_reef_to_camera(1, camera));
        assert!(!ocean.ensure_default_reef("main", Size::from((1000, 800))));
        assert_eq!(ocean.reefs.len(), 2);
    }

    #[test]
    fn empty_implicit_reef_follows_the_camera_for_its_first_window() {
        let mut ocean = OceanSpace::from_config(&OceanConfig::default());
        ocean.ensure_default_reef("main", Size::from((1000, 800)));
        ocean.pan("main", 640.0, 320.0);

        let camera = ocean.camera("main");
        assert!(ocean.anchor_empty_reef_to_camera(0, camera));
        assert_eq!(ocean.reefs[0].rect.loc, Point::from((640, 320)));
    }

    #[test]
    fn attached_size_clamps_to_the_slot_instead_of_overlapping_neighbors() {
        let slot = Rectangle::new(Point::from((100, 80)), Size::from((400, 300)));
        let attached = centered_attached_rect(slot, Size::from((600, 500)));

        // Clamped to the slot's own size, not the larger preserved size --
        // a bigger rect here would overlap whatever tile sits next door.
        assert_eq!(attached.size, Size::from((400, 300)));
        assert_eq!(attached.loc, slot.loc);
    }

    #[test]
    fn attached_size_stays_centered_when_smaller_than_the_slot() {
        let slot = Rectangle::new(Point::from((100, 80)), Size::from((400, 300)));
        let attached = centered_attached_rect(slot, Size::from((200, 100)));

        assert_eq!(attached.loc, Point::from((200, 180)));
        assert_eq!(attached.size, Size::from((200, 100)));
    }

    #[test]
    fn visibility_is_camera_relative_in_both_axes() {
        let rect = Rectangle::new(Point::from((2000, 2000)), Size::from((400, 300)));
        let viewport = Size::from((1000, 700));
        assert!(!visible_through_camera(
            rect,
            OceanCamera::default(),
            viewport
        ));
        assert!(visible_through_camera(
            rect,
            OceanCamera {
                origin: OceanPoint {
                    x: 1700.0,
                    y: 1800.0
                },
                zoom: 1.0,
            },
            viewport
        ));
    }

    #[test]
    fn reef_culling_retains_visible_reefs_and_the_live_drag_owner() {
        let reef = Rectangle::new(Point::from((4200, -1300)), Size::from((713, 509)));
        let camera = OceanCamera {
            origin: OceanPoint { x: 17.0, y: 29.0 },
            zoom: 1.25,
        };
        let viewport = Size::from((1379, 811));

        assert!(!reef_may_contribute_to_view(reef, camera, viewport, false));
        assert!(reef_may_contribute_to_view(reef, camera, viewport, true));
        assert!(reef_may_contribute_to_view(
            Rectangle::new(Point::from((200, 100)), Size::from((640, 480))),
            camera,
            viewport,
            false,
        ));
    }

    #[test]
    fn zoom_keeps_the_world_point_under_the_anchor_stable() {
        let mut ocean = OceanSpace::from_config(&OceanConfig::default());
        ocean.pan("main", 100.0, 200.0);
        let anchor = Point::from((400.0, 300.0));
        ocean.zoom_at("main", anchor, 2.0, Duration::ZERO);

        let camera = ocean.camera("main");
        assert_eq!(camera.zoom, 2.0);
        assert_eq!(camera.origin, OceanPoint { x: 300.0, y: 350.0 });
    }

    #[test]
    fn completed_camera_motion_prunes_without_changing_the_target_camera() {
        let mut ocean = OceanSpace::from_config(&OceanConfig::default());
        ocean.animate_pan("main", 80.0, 40.0, Duration::from_millis(1), 0.0);
        ocean.camera_motions.get_mut("main").unwrap().started -= Duration::from_millis(2);
        let completed = ocean.camera("main");

        ocean.prune_completed_camera_motions();

        assert!(ocean.camera_motions.is_empty());
        assert_eq!(ocean.camera("main"), completed);
    }

    #[test]
    fn zoom_motion_keeps_the_anchor_invariant_mid_animation() {
        // The regression this guards: interpolating origin linearly while
        // zoom interpolates geometrically makes the world point under the
        // viewport anchor drift toward smaller world coordinates mid-
        // flight (AM >= GM on the inverse zooms). A rapid wheel event that
        // samples the camera mid-animation would bake that transient bias
        // into the next motion's endpoints, accumulating drift. The
        // anchored-zoom motion derives origin from the anchor + interpolated
        // zoom, so the invariant holds at every instant, not just at t=0
        // and t=duration.
        let mut ocean = OceanSpace::from_config(&OceanConfig::default());
        ocean.pan("main", 100.0, 200.0);
        let anchor = Point::from((400.0, 300.0));
        ocean.zoom_at("main", anchor, 2.0, Duration::from_millis(1000));
        let start = ocean.camera("main");
        let world_under_anchor = OceanPoint {
            x: start.origin.x + anchor.x / start.zoom,
            y: start.origin.y + anchor.y / start.zoom,
        };
        // Sample the in-flight motion at several instants directly from the
        // motion state (no sleeping -- deterministic by constructing the
        // motion and advancing its clock via the private fields).
        let Some(motion) = ocean.camera_motions.get_mut("main") else {
            panic!("zoom_at with a non-zero duration must create a motion");
        };
        for fraction in [0.1, 0.25, 0.5, 0.75, 0.9] {
            motion.started = Instant::now() - Duration::from_secs_f64(1.0 * fraction);
            let sampled = motion.sample();
            let under = OceanPoint {
                x: sampled.origin.x + anchor.x / sampled.zoom,
                y: sampled.origin.y + anchor.y / sampled.zoom,
            };
            assert!(
                (under.x - world_under_anchor.x).abs() < 1e-9
                    && (under.y - world_under_anchor.y).abs() < 1e-9,
                "anchor drifted mid-animation at t={fraction}: \
                 expected {world_under_anchor:?}, got {under:?}"
            );
        }
    }

    #[test]
    fn world_rects_scale_around_the_camera_origin() {
        let rect = Rectangle::new(Point::from((1200, 900)), Size::from((600, 400)));
        let view = world_to_view_rect(
            rect,
            OceanCamera {
                origin: OceanPoint {
                    x: 1000.0,
                    y: 800.0,
                },
                zoom: 0.5,
            },
            Point::from((40, 20)),
        );
        assert_eq!(
            view,
            Rectangle::new(Point::from((140, 70)), Size::from((300, 200)))
        );
    }

    #[test]
    fn depth_navigation_uses_real_reef_coordinates() {
        let mut ocean = OceanSpace::from_config(&OceanConfig {
            reefs: vec![
                OceanReefConfig {
                    name: "surface".to_string(),
                    x: 0,
                    y: 0,
                    width: Some(1000),
                    height: Some(800),
                },
                OceanReefConfig {
                    name: "deep".to_string(),
                    x: 300,
                    y: 2400,
                    width: Some(1000),
                    height: Some(800),
                },
            ],
            ..OceanConfig::default()
        });
        assert!(ocean.navigate_depth("main", Size::from((1000, 800)), true, (Duration::ZERO, 0.0),));
        assert_eq!(ocean.camera("main").origin.y, 2400.0);
        assert!(ocean.navigate_depth(
            "main",
            Size::from((1000, 800)),
            false,
            (Duration::ZERO, 0.0),
        ));
        assert_eq!(ocean.camera("main").origin.y, 0.0);
    }

    #[test]
    fn migrated_reefs_round_trip_through_drain_for_classic() {
        let mut ocean = OceanSpace::default();
        let rect = Rectangle::new((0, 0).into(), (1200, 800).into());
        ocean.push_migrated_reef("ws-1".to_string(), rect, BspLayout::default(), "main");
        ocean.set_camera_origin("left", OceanPoint { x: 0.0, y: 0.0 });

        let (reefs, floating, cameras, entries, pins) = ocean.drain_for_classic();
        assert_eq!(reefs.len(), 1);
        assert_eq!(reefs[0].0, "ws-1");
        assert_eq!(reefs[0].1, rect);
        assert!(floating.is_empty());
        assert_eq!(cameras.get("left"), Some(&OceanCamera::default()));
        assert!(entries.is_empty());
        assert!(pins.is_empty());
        // Everything was cleared for the destination engine.
        assert!(ocean.reefs.is_empty());
        assert!(ocean.cameras.is_empty());
        assert!(ocean.bookmarks.is_empty());
    }

    #[test]
    fn drain_for_classic_is_idempotent_on_empty_state() {
        let mut ocean = OceanSpace::default();
        // A camera that exists is snapshotted (the caller needs it to pick
        // the active workspace) and cleared from the source engine.
        ocean.ensure_camera("left");
        let (reefs, floating, cameras, entries, pins) = ocean.drain_for_classic();
        assert!(reefs.is_empty());
        assert!(floating.is_empty());
        assert_eq!(cameras.get("left"), Some(&OceanCamera::default()));
        assert!(entries.is_empty());
        assert!(pins.is_empty());
        assert!(ocean.cameras.is_empty());
    }

    #[test]
    fn world_rects_apply_zoom_origin_and_output_location() {
        let rect = Rectangle::new(Point::from((10, 20)), Size::from((30, 40)));
        // Identity camera adds only the output location.
        assert_eq!(
            world_to_view_rect(rect, OceanCamera::default(), Point::from((5, 7))),
            Rectangle::new(Point::from((15, 27)), Size::from((30, 40)))
        );
        // A camera origin shifts the world before scaling.
        assert_eq!(
            world_to_view_rect(
                rect,
                OceanCamera {
                    origin: OceanPoint { x: 4.0, y: 6.0 },
                    zoom: 1.0,
                },
                Point::from((0, 0)),
            ),
            Rectangle::new(Point::from((6, 14)), Size::from((30, 40)))
        );
        // Half zoom rounds positions and sizes half away from zero.
        assert_eq!(
            world_to_view_rect(
                Rectangle::new(Point::from((1, -1)), Size::from((3, 1))),
                OceanCamera {
                    origin: OceanPoint::default(),
                    zoom: 0.5,
                },
                Point::from((0, 0)),
            ),
            Rectangle::new(Point::from((1, -1)), Size::from((2, 1)))
        );
        // Double zoom scales around the origin, then adds the location.
        assert_eq!(
            world_to_view_rect(
                rect,
                OceanCamera {
                    origin: OceanPoint { x: 5.0, y: 5.0 },
                    zoom: 2.0,
                },
                Point::from((7, 9)),
            ),
            Rectangle::new(Point::from((17, 39)), Size::from((60, 80)))
        );
        // Negative world coordinates are not clamped.
        assert_eq!(
            world_to_view_rect(
                Rectangle::new(Point::from((-10, -20)), Size::from((30, 40))),
                OceanCamera {
                    origin: OceanPoint { x: -5.0, y: -5.0 },
                    zoom: 1.0,
                },
                Point::from((100, 200)),
            ),
            Rectangle::new(Point::from((95, 185)), Size::from((30, 40)))
        );
        // A tiny zoom still renders at least one pixel per side.
        assert_eq!(
            world_to_view_rect(
                Rectangle::new(Point::from((0, 0)), Size::from((10, 10))),
                OceanCamera {
                    origin: OceanPoint::default(),
                    zoom: 0.001,
                },
                Point::from((0, 0)),
            ),
            Rectangle::new(Point::from((0, 0)), Size::from((1, 1)))
        );
        // Zero and NaN zooms collapse to the one-pixel floor at the location.
        for zoom in [0.0, f64::NAN] {
            assert_eq!(
                world_to_view_rect(
                    rect,
                    OceanCamera {
                        origin: OceanPoint::default(),
                        zoom,
                    },
                    Point::from((7, 9)),
                ),
                Rectangle::new(Point::from((7, 9)), Size::from((1, 1))),
                "{zoom}"
            );
        }
    }

    #[test]
    fn distance_to_rect_is_squared_and_zero_inside_or_on_edges() {
        let rect = Rectangle::new(Point::from((0, 0)), Size::from((10, 10)));
        let at = |x: f64, y: f64| distance_to_rect(rect, OceanPoint { x, y });
        assert_eq!(at(5.0, 5.0), 0.0);
        // Every edge and corner counts as inside.
        assert_eq!(at(0.0, 5.0), 0.0);
        assert_eq!(at(10.0, 5.0), 0.0);
        assert_eq!(at(5.0, 0.0), 0.0);
        assert_eq!(at(5.0, 10.0), 0.0);
        // The result is squared, despite the function name.
        assert_eq!(at(-3.0, 5.0), 9.0);
        assert_eq!(at(5.0, -4.0), 16.0);
        assert_eq!(at(-3.0, -4.0), 25.0);
        assert_eq!(at(13.0, 14.0), 25.0);

        let zero = Rectangle::new(Point::from((2, 3)), Size::from((0, 0)));
        assert_eq!(distance_to_rect(zero, OceanPoint { x: 2.0, y: 3.0 }), 0.0);
        assert_eq!(distance_to_rect(zero, OceanPoint { x: 5.0, y: 7.0 }), 25.0);

        let negative = Rectangle::new(Point::from((-10, -10)), Size::from((5, 5)));
        assert_eq!(
            distance_to_rect(negative, OceanPoint { x: -7.0, y: -7.0 }),
            0.0
        );
        assert_eq!(
            distance_to_rect(negative, OceanPoint { x: -20.0, y: -20.0 }),
            200.0
        );
    }

    #[test]
    fn rectangle_contains_left_and_top_but_not_right_or_bottom() {
        let rect = Rectangle::new(Point::from((10, 20)), Size::from((30, 40)));
        assert!(rectangle_contains_point(
            rect,
            OceanPoint { x: 10.0, y: 20.0 }
        ));
        assert!(rectangle_contains_point(
            rect,
            OceanPoint { x: 39.0, y: 59.0 }
        ));
        assert!(!rectangle_contains_point(
            rect,
            OceanPoint { x: 40.0, y: 30.0 }
        ));
        assert!(!rectangle_contains_point(
            rect,
            OceanPoint { x: 20.0, y: 60.0 }
        ));
        assert!(!rectangle_contains_point(
            rect,
            OceanPoint { x: 9.0, y: 20.0 }
        ));
        assert!(!rectangle_contains_point(
            rect,
            OceanPoint { x: 10.0, y: 19.0 }
        ));

        let zero = Rectangle::new(Point::from((5, 5)), Size::from((0, 0)));
        assert!(!rectangle_contains_point(
            zero,
            OceanPoint { x: 5.0, y: 5.0 }
        ));

        let negative = Rectangle::new(Point::from((-10, -10)), Size::from((5, 5)));
        assert!(rectangle_contains_point(
            negative,
            OceanPoint { x: -10.0, y: -10.0 }
        ));
        assert!(rectangle_contains_point(
            negative,
            OceanPoint { x: -6.0, y: -6.0 }
        ));
        assert!(!rectangle_contains_point(
            negative,
            OceanPoint { x: -5.0, y: -6.0 }
        ));
    }

    #[test]
    fn visibility_strictly_excludes_edges_and_scales_with_zoom() {
        let viewport = Size::from((1000, 800));
        let rect = Rectangle::new(Point::from((0, 0)), Size::from((100, 100)));
        assert!(visible_through_camera(
            rect,
            OceanCamera::default(),
            viewport
        ));

        // Entirely off each side.
        let left = Rectangle::new(Point::from((-100, 0)), Size::from((50, 100)));
        let right = Rectangle::new(Point::from((2000, 0)), Size::from((100, 100)));
        let above = Rectangle::new(Point::from((0, -100)), Size::from((100, 50)));
        let below = Rectangle::new(Point::from((0, 900)), Size::from((100, 100)));
        for hidden in [left, right, above, below] {
            assert!(!visible_through_camera(
                hidden,
                OceanCamera::default(),
                viewport
            ));
        }
        // Ending exactly at the left or top edge is not visible either.
        let touching_left = Rectangle::new(Point::from((-100, 0)), Size::from((100, 100)));
        let touching_top = Rectangle::new(Point::from((0, -100)), Size::from((100, 100)));
        let touching_right = Rectangle::new(Point::from((1000, 0)), Size::from((100, 100)));
        for touching in [touching_left, touching_top, touching_right] {
            assert!(!visible_through_camera(
                touching,
                OceanCamera::default(),
                viewport
            ));
        }

        // Zoom scales the world before the viewport test.
        assert!(!visible_through_camera(
            Rectangle::new(Point::from((2000, 0)), Size::from((100, 100))),
            OceanCamera {
                origin: OceanPoint::default(),
                zoom: 0.5,
            },
            viewport,
        ));
        assert!(visible_through_camera(
            Rectangle::new(Point::from((1998, 0)), Size::from((100, 100))),
            OceanCamera {
                origin: OceanPoint::default(),
                zoom: 0.5,
            },
            viewport,
        ));
        assert!(!visible_through_camera(
            Rectangle::new(Point::from((600, 0)), Size::from((100, 50))),
            OceanCamera {
                origin: OceanPoint::default(),
                zoom: 2.0,
            },
            viewport,
        ));
        assert!(visible_through_camera(
            Rectangle::new(Point::from((400, 0)), Size::from((100, 50))),
            OceanCamera {
                origin: OceanPoint::default(),
                zoom: 2.0,
            },
            viewport,
        ));

        // A camera origin shifts the world under the viewport.
        let camera = OceanCamera {
            origin: OceanPoint {
                x: 2100.0,
                y: 2100.0,
            },
            zoom: 1.0,
        };
        assert!(visible_through_camera(
            Rectangle::new(Point::from((2000, 2000)), Size::from((400, 300))),
            camera,
            viewport,
        ));
        let behind = OceanCamera {
            origin: OceanPoint {
                x: 3000.0,
                y: 3000.0,
            },
            zoom: 1.0,
        };
        assert!(!visible_through_camera(
            Rectangle::new(Point::from((2000, 2000)), Size::from((400, 300))),
            behind,
            viewport,
        ));

        // A zero-sized viewport hides everything to its right or below, but a
        // rect that straddles the origin still passes the strict edge tests.
        let empty = Size::from((0, 0));
        assert!(!visible_through_camera(
            Rectangle::new(Point::from((10, 10)), Size::from((100, 100))),
            OceanCamera::default(),
            empty,
        ));
        assert!(visible_through_camera(
            Rectangle::new(Point::from((-10, -10)), Size::from((20, 20))),
            OceanCamera::default(),
            empty,
        ));
    }

    #[test]
    fn dragged_reefs_contribute_without_being_visible() {
        let hidden = Rectangle::new(Point::from((-5000, -5000)), Size::from((100, 100)));
        let camera = OceanCamera::default();
        let viewport = Size::from((1000, 800));
        assert!(!visible_through_camera(hidden, camera, viewport));
        assert!(!reef_may_contribute_to_view(
            hidden, camera, viewport, false
        ));
        assert!(reef_may_contribute_to_view(hidden, camera, viewport, true));
        let visible = Rectangle::new(Point::from((10, 10)), Size::from((100, 100)));
        assert!(reef_may_contribute_to_view(
            visible, camera, viewport, false
        ));
    }

    #[test]
    fn centered_attachments_clamp_and_round_odd_differences_toward_zero() {
        let slot = Rectangle::new(Point::from((100, 80)), Size::from((401, 301)));
        assert_eq!(centered_attached_rect(slot, Size::from((401, 301))), slot);
        // 201 / 2 rounds toward zero, so the extra pixel stays on the right
        // and bottom.
        assert_eq!(
            centered_attached_rect(slot, Size::from((200, 100))),
            Rectangle::new(Point::from((200, 180)), Size::from((200, 100)))
        );
        assert_eq!(
            centered_attached_rect(slot, Size::from((600, 500))),
            Rectangle::new(Point::from((100, 80)), Size::from((401, 301)))
        );
        // A zero-sized slot keeps the origin and clamps the size away.
        assert_eq!(
            centered_attached_rect(
                Rectangle::new(Point::from((10, 20)), Size::from((0, 0))),
                Size::from((5, 5)),
            ),
            Rectangle::new(Point::from((10, 20)), Size::from((0, 0)))
        );
        // Negative slot origins just shift the centred result.
        assert_eq!(
            centered_attached_rect(
                Rectangle::new(Point::from((-105, -7)), Size::from((400, 300))),
                Size::from((200, 100)),
            ),
            Rectangle::new(Point::from((-5, 93)), Size::from((200, 100)))
        );
    }

    #[test]
    fn nearest_reef_uses_squared_distance_and_keeps_the_first_tie() {
        let reef = |name: &str, x: i32, y: i32| {
            OceanReef::new(
                name.to_string(),
                Rectangle::new(Point::from((x, y)), Size::from((100, 100))),
                false,
                false,
                false,
            )
        };
        assert_eq!(nearest_reef(&[], OceanPoint { x: 0.0, y: 0.0 }), None);

        let reefs = [reef("left", 0, 0), reef("right", 200, 0)];
        let at = |x: f64, y: f64| nearest_reef(&reefs, OceanPoint { x, y });
        assert_eq!(at(120.0, 50.0), Some(0));
        assert_eq!(at(260.0, 50.0), Some(1));
        // Exactly between the two reefs is a tie; the first wins.
        assert_eq!(at(150.0, 50.0), Some(0));

        // A point inside two overlapping reefs is also a tie.
        let overlapping = [reef("a", 0, 0), reef("b", 50, 50)];
        assert_eq!(
            nearest_reef(&overlapping, OceanPoint { x: 60.0, y: 60.0 }),
            Some(0)
        );

        let negative = [reef("negative", -300, -300), reef("origin", 0, 0)];
        assert_eq!(
            nearest_reef(
                &negative,
                OceanPoint {
                    x: -250.0,
                    y: -250.0
                }
            ),
            Some(0)
        );
    }
}
