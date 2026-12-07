use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

use smithay::{
    backend::renderer::{
        element::{
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::WaylandSurfaceRenderElement,
            AsRenderElements, Kind,
        },
        gles::{GlesPixelProgram, GlesRenderer, GlesTexProgram, GlesTexture},
    },
    desktop::{layer_map_for_output, space::SpaceRenderElements, WindowSurfaceType},
    output::Output,
    reexports::{calloop::RegistrationToken, wayland_server::protocol::wl_surface::WlSurface},
    utils::{Logical, Physical, Point, Rectangle, Scale, Size},
    wayland::shell::wlr_layer::Layer as WlrLayer,
};

use super::{SessionLock, SnapPreview, Tide};

/// Render-side state, grouped so GPU resources, per-window render
/// properties and animation/redraw state each have one owner (plan
/// step 8d).
pub(crate) struct RenderState {
    pub(crate) gpu: RenderGpuState,
    pub(crate) windows: RenderWindowsState,
    pub(crate) motion: RenderMotionState,
    /// Scratch set for `take_presentation_feedback`, which visits each
    /// window surface once per output frame. Empty between frames; kept
    /// only so the set's allocation is reused at high refresh rates.
    #[allow(clippy::mutable_key_type)] // Stable Wayland protocol identity.
    pub(crate) presentation_visited: HashSet<WlSurface>,
}

#[cfg(test)]
thread_local! {
    /// Counts `render_placements` calls so tests can pin how often one
    /// frame builds the scene.
    pub(crate) static RENDER_PLACEMENTS_CALLS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// GPU programs, the custom-shader cache and per-surface GPU textures:
/// what Ebb accounts for (plan step 8d).
pub(crate) struct RenderGpuState {
    /// Compiled lazily on first use (needs a live renderer, unlike
    /// `toast::font()`'s process-global `OnceLock`); see
    /// `water_glass::water_glass_program`.
    pub(crate) water_glass_program: Option<GlesTexProgram>,
    /// Frost is a separate program over the same capture texture; compiled
    /// lazily only when a rule actually selects `glass = frost`.
    pub(crate) frost_glass_program: Option<GlesTexProgram>,
    /// Analytical window-shadow shader, compiled once on first use.
    pub(crate) shadow_program: Option<GlesPixelProgram>,
    /// Texture override used to clip main toplevel surface trees.
    pub(crate) rounded_surface_program: Option<GlesTexProgram>,
    /// Analytical solid/gradient window-border shader.
    pub(crate) border_program: Option<GlesPixelProgram>,
    /// Compiled lazily on first use; see `ripple::ripple_program`.
    pub(crate) ripple_program: Option<GlesPixelProgram>,
    /// Lazily compiled custom texture shader shared by every output's
    /// transition element.
    pub(crate) workspace_transition_program: Option<GlesTexProgram>,
    pub(crate) depth_transition_program: Option<GlesPixelProgram>,
    pub(crate) ocean_canvas_program: Option<GlesPixelProgram>,
    pub(crate) caustics_program: crate::caustics::CausticsProgramCache,
    pub(crate) compass_program: Option<GlesPixelProgram>,
    /// Last-good compiled program per custom effect definition.
    pub(crate) custom_shader_programs: crate::shader_effect::CustomShaderPrograms,
    /// New custom programs still allowed to compile in this output's frame,
    /// shared by the chain passes, the glass slots and any capture served
    /// before the next frame.
    pub(crate) custom_shader_compile_budget: usize,
    /// `u_time`/`u_delta` clocks for windows currently drawing an effect.
    /// Evicted in `detach_mapped_toplevel`, pruned on reload, cleared on lock.
    pub(crate) custom_shader_instances: HashMap<WlSurface, crate::shader_effect::ShaderInstance>,
    /// Windows refused a custom effect by the instance or payload cap. They
    /// take their normal path until a later capture pass admits them.
    pub(crate) custom_shader_bypassed: HashSet<WlSurface>,
    pub(crate) custom_shader_bypasses: u64,
    /// Captured immediately before a visible frame and sampled by
    /// water/frost glass while building that same frame's elements. The
    /// window-sized texture is reused until its dimensions change. Evicted in
    /// `detach_mapped_toplevel` alongside `window_opacity`; render passes also
    /// drop it after its last output stops presenting the surface.
    pub(crate) backdrop_textures: HashMap<WlSurface, crate::backdrop::BackdropCapture>,
    /// Native alpha captures for blurred layer surfaces whose rule sets
    /// `ignore_alpha`. Kept separate from the backdrop so both textures can
    /// be sampled by the frost shader in one pass.
    pub(crate) layer_alpha_masks: HashMap<WlSurface, crate::backdrop::BackdropCapture>,
    /// Cached full-output solid fill for `layer_rule { dim_around = true }`,
    /// one per output -- same "own buffer per output, dedup only bumps its
    /// commit on real size/color change" shape as `lock_blank`. Pruned on
    /// output disconnect alongside it.
    pub(crate) layer_dim_buffers: HashMap<Output, SolidColorBuffer>,
    /// Last already-imported surface tree for each visible mapped window.
    /// Texture handles are cloned, not framebuffer contents; the entry is
    /// transferred to the bounded close list on unmap.
    pub(crate) window_frame_snapshots:
        HashMap<WlSurface, crate::window_animation::WindowFrameSnapshot>,
}

/// Rule-resolved per-surface render properties and visual attention depth
/// (plan step 8d).
pub(crate) struct RenderWindowsState {
    /// Per-mapped-window base/active/inactive/fullscreen alpha multipliers
    /// resolved from window rules. Missing entries preserve client alpha.
    pub(crate) window_opacity: HashMap<WlSurface, crate::config::WindowOpacity>,
    /// Explicit captured-backdrop mode resolved from window rules. Missing
    /// entries preserve the original behavior: translucent floating windows
    /// use water refraction.
    pub(crate) window_glass_modes: HashMap<WlSurface, crate::config::GlassMode>,
    /// The last matching `rule { shader = ... }`, including an explicit
    /// `none` that opts out of the workspace default. Resolved per frame by
    /// `resolved_shader_assignment`, so toggling `shaders { enabled }`, a
    /// definition or a workspace default needs no per-window re-resolve.
    pub(crate) window_shader_assignments: HashMap<WlSurface, crate::config::ShaderAssignment>,
    /// Assignments from `layer_rule { shader }`, refreshed for each output's
    /// mapped layers during its capture pass and cleared on reload.
    pub(crate) layer_shader_assignments: HashMap<WlSurface, crate::config::ShaderAssignment>,
    /// Per-window water-glass animation state (`water_glass::GlassAnim`):
    /// when the distortion was last disturbed and what frame state that
    /// disturbance was derived from. Only populated for windows taking the
    /// water branch of `glass_frame_elements` while the resolved
    /// `water_glass.animation` isn't `static`; evicted in
    /// `detach_mapped_toplevel` alongside `backdrop_textures`.
    pub(crate) glass_anim: HashMap<WlSurface, crate::water_glass::GlassAnim>,
    /// Per-mapped-window automatic attention depth. Entries are created on
    /// map and removed on unmap/destroy, so time-based sinking cannot grow
    /// state beyond the current mapped toplevel count.
    pub(crate) window_depths: HashMap<WlSurface, crate::depth::WindowDepth>,
    /// Throttles inactivity scans to 10Hz even when a backend ticks faster.
    pub(super) depth_last_tick: Instant,
    /// When each window was last read by a capture or screencast. A window
    /// captured within the last two seconds is busy and does not sleep.
    pub(crate) depth_captured: HashMap<WlSurface, Instant>,
    /// Processes playing or recording audio or video, from PipeWire.
    pub(crate) depth_media: crate::media_activity::MediaActivity,
}

/// Animations, workspace and depth transitions, per-output visuals, view
/// cameras and redraw scheduling (plan step 8d).
pub(crate) struct RenderMotionState {
    /// Active impulse ripples (Phase R1, see `ripple.rs`). Each one lives
    /// on a specific output, decays over its own `duration`, and is
    /// `retain`-pruned once `finished()` inside `ripple_frame_elements`
    /// so this Vec never grows past the in-flight count. Capped at a
    /// small constant by `spawn_ripple` to bound the worst case (rapid
    /// window mapping shouldn't stack unboundedly), matching the same
    /// no-unbounded-growth steady-state discipline every other animation
    /// field in this struct obeys.
    pub(crate) ripples: Vec<crate::ripple::Ripple>,
    /// Short-lived visual state for mapped windows. Logical geometry and
    /// input move immediately; these maps only interpolate what is drawn.
    pub(crate) window_open_animations:
        HashMap<WlSurface, crate::window_animation::WindowVisualAnimation>,
    /// Cascade-only mapped-window pour clocks. Closing clocks move into the
    /// bounded snapshot records below so unmapping never retains a client.
    pub(crate) cascade_window_animations:
        HashMap<WlSurface, crate::cascade_transition::CascadeTransition>,
    pub(crate) window_move_animations:
        HashMap<WlSurface, crate::window_animation::WindowVisualAnimation>,
    /// Detached windows retaining their last drawable GPU snapshot until
    /// the configured close animation finishes.
    pub(crate) closing_window_animations: Vec<crate::window_animation::ClosingWindowAnimation>,
    /// Requested workspace target awaiting an outgoing-frame capture,
    /// keyed by output name. A HashMap deliberately makes this one slot
    /// per output: repeated switches replace the target instead of
    /// accumulating full-output work.
    pub(crate) pending_workspace_transitions: HashMap<String, u32>,
    /// At most one captured outgoing texture per output, dropped as soon
    /// as its wipe completes (see `workspace_transition.rs`).
    pub(crate) workspace_transitions:
        HashMap<String, crate::workspace_transition::WorkspaceTransition>,
    /// At most one non-water outgoing workspace snapshot per output.
    pub(crate) workspace_glides: HashMap<String, crate::workspace_transition::WorkspaceGlide>,
    /// At most one analytical Classic depth switch per output.
    pub(crate) depth_transitions: HashMap<String, crate::depth_transition::DepthTransition>,
    /// Continuous lateral swim camera, one entry per output that has ever
    /// swum. The offset is purely visual (the logical workspace identity is
    /// still `Layouts::active`'s `u32`); at rest it is zero and the entry
    /// asks for no frames.
    pub(crate) swim_cameras: HashMap<String, crate::swim::SwimCamera>,
    /// Vertical workspace-slide camera, one entry per output while a
    /// `workspace-up`/`workspace-down` step settles. At rest the entry is
    /// removed; the logical workspace changes immediately, the camera only
    /// animates the already-applied switch.
    pub(crate) workspace_scroll_cameras: HashMap<String, crate::swim::WorkspaceScrollCamera>,
    /// One stable analytical canvas element per live Ocean output. No
    /// texture/framebuffer; the record only preserves damage identity.
    pub(crate) ocean_canvases: HashMap<String, crate::ocean_canvas::OceanCanvas>,
    /// Per-output ambient caustics state and one shared compiled shader.
    /// Engine-agnostic (works under both Classic and Ocean); gated by
    /// `water_effects` plus `caustics.enabled`. The phase only advances
    /// inside `caustics_frame_element`, so damage-driven idle desktops
    /// freeze the pattern at zero extra frames; `caustics.fps > 0` opts
    /// into deadline-driven constant motion.
    pub(crate) caustics: HashMap<String, crate::caustics::Caustics>,
    /// Per-output compass state and one shared compiled shader (spatial
    /// roadmap S5). Ocean-only and gated by `water_effects`; no element is
    /// produced when nothing sits off-screen.
    pub(crate) compasses: HashMap<String, crate::compass::Compass>,
    /// Shared artwork source, CPU frame and per-renderer texture imports.
    pub(crate) depth_background: crate::depth_background::DepthBackground,
    pub(super) depth_background_timer: Option<RegistrationToken>,
    pub(super) depth_background_deadline: Option<Instant>,
    /// One bounded analytical fill while a Classic floating drag is inside
    /// a configured edge/corner snap zone. Dropped on every grab teardown.
    pub(crate) snap_preview: Option<SnapPreview>,
    pub(super) redraw_requests: crate::redraw::RedrawRequests,
    /// Optional backend wake-up used by native DRM to propagate damage as
    /// an event instead of waiting for a fixed polling interval. The winit
    /// backend keeps its host-refresh timer and leaves this unset.
    pub(super) redraw_wakeup: Option<smithay::reexports::calloop::ping::Ping>,
    pub(crate) native_render_stats: HashMap<Output, crate::backend::perf::OutputRenderStats>,
    pub(crate) native_maintenance: crate::backend::perf::MaintenanceStats,
    /// Border animation steps per output (`border.animation_fps`).
    pub(super) border_pacing: super::BorderPacing,
}

impl Tide {
    fn base_window_visual_sample(
        &self,
        surface: Option<&WlSurface>,
    ) -> crate::window_animation::VisualSample {
        let mut sample = crate::window_animation::VisualSample::default();
        if let Some(surface) = surface {
            let (buoyancy_sink, buoyancy_flow_scale) = self
                .physics
                .window_buoyancy
                .get(surface)
                .map(|state| {
                    let config = self.config.buoyancy;
                    state.sample(config.max_sink as f64, config.flow_reduction as f64)
                })
                .unwrap_or((0.0, 1.0));
            // Weight changes flow only in Ocean. Classic deliberately keeps
            // its existing physics feel and receives just the visual sink.
            let flow_scale =
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    buoyancy_flow_scale
                } else {
                    1.0
                };
            if let Some(open) = self.render.motion.window_open_animations.get(surface) {
                let current = open.sample();
                sample.offset += current.offset;
                sample.opacity *= current.opacity;
            }
            if let Some(viscosity) = self.physics.window_viscosity.get(surface) {
                if let Some(window) = self.mapped_toplevel_window(surface) {
                    if let Some(location) = self.space.element_location(&window) {
                        let current = viscosity.sample();
                        sample.offset += Point::from((
                            current.loc.x - location.x as f64,
                            current.loc.y - location.y as f64,
                        ));
                        sample.size = Some(current.size);
                    }
                }
            } else if let Some(movement) = self.render.motion.window_move_animations.get(surface) {
                let current = movement.sample();
                sample.offset += current.offset;
                sample.size = current.size;
                sample.opacity *= current.opacity;
            }
            if let Some(sway) = self.physics.window_sway.get(surface) {
                sample.offset.x += sway.sample();
            }
            if let Some(physics) = self.physics.window_float_physics.get(surface) {
                let (ox, oy) = physics.sample();
                sample.offset.x += ox * flow_scale;
                sample.offset.y += oy * flow_scale;
            }
            if let Some(body) = self.physics.window_float_bodies.get(surface) {
                sample.offset.x += body.offset.0 * flow_scale;
                sample.offset.y += body.offset.1 * flow_scale;
            }
            // Ambient sway is a continuous function of elapsed time, not a
            // pruned/decaying record like the two above -- sampled fresh
            // every frame straight from `Instant::now()`, no per-frame tick
            // needed to drive it. `is_floating` re-checked here (not just
            // at toggle time) so a window that stops floating after being
            // toggled on doesn't keep swaying off its tile.
            if let Some(start) = self.physics.window_float_ambient.get(surface) {
                if self.is_floating(surface) {
                    let config = self.config.float_physics;
                    let (ax, ay) = crate::float_physics::ambient_sample(
                        start.elapsed().as_secs_f64(),
                        config.max_offset as f64,
                        config.ambient_period_s as f64,
                    );
                    sample.offset.x += ax * flow_scale;
                    sample.offset.y += ay * flow_scale;
                }
            }
            if self.config.water_effects
                && self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
                && self.config.currents.enabled
            {
                if let Some(current) = self.physics.window_currents.get(surface) {
                    let config = self.config.currents;
                    let (cx, cy) = current.sample(
                        config.direction_degrees as f64,
                        config.strength as f64,
                        config.period_ms as f64 / 1000.0,
                    );
                    sample.offset.x += cx * flow_scale;
                    sample.offset.y += cy * flow_scale;
                }
            }
            sample.offset.y += buoyancy_sink;
        }
        sample
    }

    /// Combines lifecycle/mechanical animation with the spatial engine's
    /// model-neutral camera transform for one render placement.
    pub(super) fn placement_visual_sample(
        &self,
        placement: &crate::placement::PlacedWindow,
    ) -> crate::window_animation::VisualSample {
        let mut sample = self.base_window_visual_sample(placement.surface());
        // Ocean's interactive viscosity is sampled in world coordinates,
        // while this shared renderer consumes view pixels. The ordinary
        // placement already applies the camera transform to `rect`; apply
        // the same transform to the temporary viscosity correction or a
        // zoomed-out drag makes the window grow and a zoomed-in drag makes it
        // shrink for the duration of the grab.
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            if let Some(surface) = placement.surface() {
                if let Some(viscosity) = self.physics.window_viscosity.get(surface) {
                    if let Some(window) = self.mapped_toplevel_window(surface) {
                        if let Some(location) = self.space.element_location(&window) {
                            let current = viscosity.sample();
                            let scale = placement.view_scale.max(0.05);
                            let world_offset: Point<f64, Logical> = Point::from((
                                current.loc.x - location.x as f64,
                                current.loc.y - location.y as f64,
                            ));
                            sample.offset += Point::from((
                                world_offset.x * (scale - 1.0),
                                world_offset.y * (scale - 1.0),
                            ));
                            sample.size =
                                Some(Size::from((current.size.w * scale, current.size.h * scale)));
                        }
                    }
                }
            }
        }
        sample.offset += placement.view_offset;
        if placement.fits_content_to_placement() && sample.size.is_none() {
            sample.size = Some(placement.rect.size.to_f64());
        }
        sample
    }

    /// Produces Classic's complete front-to-back window scene through the
    /// model-neutral placement boundary. Active `Space` windows are
    /// authoritative; bounded swim neighbors are previews and remain absent
    /// from input/IPC ownership.
    fn classic_render_placements(
        &self,
        output: &Output,
    ) -> Option<Vec<crate::placement::PlacedWindow>> {
        let output_name = output.name();
        let output_geo = self.space.output_geometry(output)?;
        let camera_offset = self
            .render
            .motion
            .swim_cameras
            .get(&output_name)
            .filter(|_| self.swim_enabled())
            .map(|camera| camera.current_offset())
            .unwrap_or(0.0);
        let output_width = output_geo.size.w as f64;
        let output_height = output_geo.size.h as f64;
        let vertical_offset = self
            .render
            .motion
            .workspace_scroll_cameras
            .get(&output_name)
            .map(|camera| camera.current_offset())
            .unwrap_or(0.0);
        let active_view_offset = Point::from((
            -(camera_offset as f64) * output_width,
            -(vertical_offset as f64) * output_height,
        ));
        let scrolling =
            self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll);
        let mut result: Vec<crate::placement::PlacedWindow> = self
            .space
            .elements_for_output(output)
            .filter(|_| !scrolling)
            .chain(self.space.elements().filter(|_| scrolling))
            .rev()
            .filter_map(|window| {
                let location = self.space.element_location(window)?;
                let surface = window.toplevel().map(|toplevel| toplevel.wl_surface());
                let kind = if surface.is_some_and(|surface| {
                    self.spatial
                        .workspaces
                        .floating_workspace
                        .contains_key(surface)
                }) {
                    crate::placement::PlacementKind::Floating
                } else {
                    crate::placement::PlacementKind::Tiled
                };
                // A tiled window belongs to exactly one output's layout.
                // Its Space geometry is location + last committed size, so
                // until it commits the tile size a large first buffer near
                // an edge overlaps the neighbor output and would flash there.
                if kind == crate::placement::PlacementKind::Tiled
                    && surface != self.input.classic_tile_drag.as_ref()
                    && surface
                        .and_then(|surface| self.spatial.workspaces.layout.output_of(surface))
                        .is_some_and(|owner| owner != output_name)
                {
                    return None;
                }
                // A strip-anchored floater scrolled off its own output must
                // not appear on the neighbor, exactly like a tile -- unless
                // it is being dragged there.
                if kind == crate::placement::PlacementKind::Floating
                    && scrolling
                    && surface.is_some_and(|surface| {
                        !self.input.floating_dragging.contains(surface)
                            && self.scroll_strip_floater(surface)
                            && self
                                .spatial
                                .workspaces
                                .floating_workspace
                                .get(surface)
                                .is_some_and(|tag| tag.output != output_name)
                    })
                {
                    return None;
                }
                let stack = if surface.is_some_and(|surface| self.fullscreen.contains_key(surface))
                {
                    crate::placement::PlacementStack::Fullscreen
                } else {
                    crate::placement::PlacementStack::Normal
                };
                // Pinned windows stay on screen through every workspace
                // change, so a vertical workspace slide must not carry them
                // out of view. (Horizontal swim offset is left untouched,
                // matching its existing behavior.)
                let view_offset = if surface
                    .is_some_and(|surface| self.spatial.workspaces.pinned.contains(surface))
                {
                    Point::from((active_view_offset.x, 0.0))
                } else {
                    active_view_offset
                };
                let placement = crate::placement::PlacedWindow::authoritative(
                    window.clone(),
                    Rectangle::new(location, window.geometry().size),
                )
                .with_view_offset(view_offset)
                .with_kind(kind)
                .with_stack(stack);
                // Space's cached output membership is refreshed later in the
                // backend loop and tracks final geometry, not moving columns.
                // Scroll resolves its current visible rectangle directly.
                if scrolling && !self.placement_input_rect(&placement).overlaps(output_geo) {
                    return None;
                }
                Some(placement)
            })
            .collect();

        let vertical_camera = self
            .render
            .motion
            .workspace_scroll_cameras
            .get(&output_name);
        if !self.swim_enabled() && vertical_camera.is_none() {
            return Some(result);
        }
        let Some(area) = self.output_tiling_area(output) else {
            return Some(result);
        };
        if self.swim_enabled() {
            let neighbors = crate::swim::visible_neighbors(
                self.spatial
                    .workspaces
                    .layout
                    .active_workspace(&output_name),
                camera_offset,
                self.config.swim.neighbors,
            );
            for neighbor in neighbors {
                let view_offset = Point::from((
                    (neighbor.delta as f64 - camera_offset as f64) * output_width,
                    0.0,
                ));
                self.append_workspace_previews(
                    &output_name,
                    neighbor.workspace,
                    area,
                    output_geo,
                    view_offset,
                    &mut result,
                );
            }
        }
        if let Some(camera) = vertical_camera {
            if let Some(previous) = camera.neighbor() {
                let active = self
                    .spatial
                    .workspaces
                    .layout
                    .active_workspace(&output_name);
                let delta = i64::from(previous) - i64::from(active);
                if delta != 0 {
                    let view_offset = Point::from((
                        0.0,
                        (delta as f64 - camera.current_offset() as f64) * output_height,
                    ));
                    self.append_workspace_previews(
                        &output_name,
                        previous,
                        area,
                        output_geo,
                        view_offset,
                        &mut result,
                    );
                }
            }
        }
        Some(result)
    }

    /// Appends one workspace's floating and tiled windows as non-interactive
    /// preview placements at `view_offset`. Shared by horizontal swim and the
    /// vertical workspace slide so both render the same live content.
    fn append_workspace_previews(
        &self,
        output_name: &str,
        workspace: u32,
        area: Rectangle<i32, Logical>,
        output_geo: Rectangle<i32, Logical>,
        view_offset: Point<f64, Logical>,
        result: &mut Vec<crate::placement::PlacedWindow>,
    ) {
        // Floating windows are frontmost among ordinary windows. Their
        // relative order is already not retained while hidden (the
        // workspace-switch map pass reads this same bounded tag map),
        // so using its iteration order matches the existing model.
        result.extend(
            self.spatial
                .workspaces
                .floating_workspace
                .iter()
                .filter(|(surface, tag)| {
                    tag.output == output_name
                        && tag.workspace == workspace
                        && !self.spatial.workspaces.pinned.contains(*surface)
                })
                .map(|(surface, tag)| {
                    let mut rect = tag.rect;
                    if self
                        .fullscreen
                        .get(surface)
                        .is_some_and(|entry| entry.output == output_name)
                    {
                        rect = output_geo;
                    } else if self
                        .maximized
                        .get(surface)
                        .is_some_and(|entry| entry.output == output_name)
                    {
                        rect = crate::layout::inset(area, self.gaps_for(output_name, workspace));
                    }
                    let stack = if self
                        .fullscreen
                        .get(surface)
                        .is_some_and(|entry| entry.output == output_name)
                    {
                        crate::placement::PlacementStack::Fullscreen
                    } else {
                        crate::placement::PlacementStack::Normal
                    };
                    crate::placement::PlacedWindow::preview(tag.window.clone(), rect)
                        .with_view_offset(view_offset)
                        .with_kind(crate::placement::PlacementKind::Floating)
                        .with_stack(stack)
                }),
        );

        let mut tiled = self.spatial.workspaces.layout.layout(
            output_name,
            workspace,
            area,
            self.gaps_for(output_name, workspace),
        );
        // Mirror the active `Space` walk's front-to-back direction.
        // Tiled windows usually do not overlap, but cascade does.
        tiled.reverse();
        result.extend(tiled.into_iter().map(|(window, mut rect)| {
            let mut stack = crate::placement::PlacementStack::Normal;
            if let Some(surface) = window.toplevel().map(|toplevel| toplevel.wl_surface()) {
                if self
                    .fullscreen
                    .get(surface)
                    .is_some_and(|entry| entry.output == output_name)
                {
                    rect = output_geo;
                    stack = crate::placement::PlacementStack::Fullscreen;
                } else if self.spatial.workspaces.pseudo_tiled.contains(surface) {
                    rect = crate::layout::scale_centered(rect, self.config.pseudo_tile_scale);
                } else {
                    rect = self.group_tab_reserve(surface, rect);
                }
            }
            crate::placement::PlacedWindow::preview(window, rect)
                .with_view_offset(view_offset)
                .with_stack(stack)
        }));
    }

    /// Spatial-engine boundary consumed by the shared renderer. Classic and
    /// Ocean own different spatial state but produce the same scene contract.
    pub(crate) fn render_placements(
        &self,
        output: &Output,
    ) -> Option<Vec<crate::placement::PlacedWindow>> {
        #[cfg(test)]
        RENDER_PLACEMENTS_CALLS.with(|calls| calls.set(calls.get() + 1));
        match self.spatial.engine.ownership() {
            crate::config::SpatialOwnership::Workspaces => self.classic_render_placements(output),
            crate::config::SpatialOwnership::Ocean => {
                let output_geo = self.space.output_geometry(output)?;
                let mut placements = self.spatial.ocean.placements(
                    &output.name(),
                    output_geo,
                    self.config.gaps,
                    self.config.bsp_split_bias,
                );
                placements.retain_mut(|placement| {
                    let Some(surface) = placement.surface() else {
                        return true;
                    };
                    if let Some(fullscreen) = self.fullscreen.get(surface) {
                        if fullscreen.output != output.name() {
                            return false;
                        }
                        placement.rect = output_geo;
                        placement.view_offset = Point::from((0.0, 0.0));
                        placement.view_scale = 1.0;
                        placement.stack = crate::placement::PlacementStack::Fullscreen;
                        return true;
                    }
                    if self
                        .maximized
                        .get(surface)
                        .is_some_and(|entry| entry.output == output.name())
                    {
                        let area = self.output_tiling_area(output).unwrap_or(output_geo);
                        placement.rect = crate::layout::inset(area, self.config.gaps);
                        placement.view_offset = Point::from((0.0, 0.0));
                        placement.view_scale = 1.0;
                    }
                    true
                });
                Some(placements)
            }
        }
    }

    /// Builds the front-to-back desktop stack with explicit fullscreen/layer
    /// ordering. `skip` removes window surfaces during backdrop capture;
    /// `glass_layers` are reinserted immediately behind their owning windows.
    #[allow(clippy::mutable_key_type, clippy::too_many_arguments)] // WlSurface-keyed scene layers
    pub(crate) fn desktop_render_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        placements: &[crate::placement::PlacedWindow],
        skip: &[WlSurface],
        depth_layers: &mut HashMap<WlSurface, Vec<crate::backend::udev::OutputRenderElements>>,
        glass_layers: &mut HashMap<WlSurface, Vec<crate::backend::udev::OutputRenderElements>>,
        backdrop: Vec<crate::backend::udev::OutputRenderElements>,
        with_tab_frost: bool,
    ) -> Option<Vec<crate::backend::udev::OutputRenderElements>> {
        self.space.output_geometry(output)?;
        let mut result = Vec::new();
        let mut tab_frost_regions = Vec::new();
        let with_tab_frost = with_tab_frost && self.config.tabs.frost;
        #[allow(clippy::mutable_key_type)]
        let mut tab_layers = self.group_tab_elements(renderer, output, placements, with_tab_frost);
        let shadow_program = self
            .shadows_possible()
            .then(|| crate::shadow::shadow_program(&mut self.render.gpu.shadow_program, renderer))
            .flatten();
        let rounded_program = self
            .rounding_or_cascade_shader_possible()
            .then(|| {
                crate::decoration::rounded_surface_program(
                    &mut self.render.gpu.rounded_surface_program,
                    renderer,
                )
            })
            .flatten();
        let border_program = self
            .borders_possible()
            .then(|| {
                crate::decoration::border_program(&mut self.render.gpu.border_program, renderer)
            })
            .flatten();
        #[allow(clippy::too_many_arguments, clippy::mutable_key_type)]
        fn append_windows(
            state: &mut Tide,
            renderer: &mut GlesRenderer,
            output: &Output,
            fullscreen: bool,
            skip: &[WlSurface],
            shadow_program: Option<&GlesPixelProgram>,
            rounded_program: Option<&GlesTexProgram>,
            border_program: Option<&GlesPixelProgram>,
            placements: &[crate::placement::PlacedWindow],
            depth_layers: &mut HashMap<WlSurface, Vec<crate::backend::udev::OutputRenderElements>>,
            glass_layers: &mut HashMap<WlSurface, Vec<crate::backend::udev::OutputRenderElements>>,
            tab_layers: &mut HashMap<WlSurface, super::group_tabs::GroupTabElements>,
            tab_frost_regions: &mut Vec<(usize, super::group_tab_frost::TabFrostRegion)>,
            result: &mut Vec<crate::backend::udev::OutputRenderElements>,
        ) {
            let Some(output_geo) = state.space.output_geometry(output) else {
                return;
            };
            let output_scale = output.current_scale().fractional_scale();
            let scale = Scale::from(output_scale);
            for entry in placements {
                let window = &entry.window;
                let surface = entry.surface();
                if entry.is_fullscreen() != fullscreen {
                    continue;
                }
                // A sleeping window's Depth look sits between its border and
                // its surface. `skip` contains active-space surfaces rebuilt
                // by depth or glass passes. Neighbor previews have no
                // replacement pass; a stale cached glass surface can still
                // appear in that list, so never suppress a render-only
                // neighbor with it.
                let eligible = entry.replacement_eligible();
                let depth_look = surface
                    .filter(|_| eligible)
                    .and_then(|surface| depth_layers.remove(surface))
                    .unwrap_or_default();
                let skipped = eligible && surface.is_some_and(|surface| skip.contains(surface));
                let depth_covered = skipped && surface.is_some_and(|s| state.depth_covers(s));
                if skipped && !depth_covered {
                    result.extend(depth_look);
                    continue;
                }
                let visual = state.placement_visual_sample(entry);
                if depth_covered {
                    // The cover replaces only the client pixels; the window
                    // keeps its own border and shadow around it.
                    if let (Some(surface), Some(program)) = (surface, border_program) {
                        if let Some(border) = state.window_border_element(
                            output,
                            entry,
                            surface,
                            program.clone(),
                            visual,
                        ) {
                            result.push(crate::backend::udev::OutputRenderElements::Border(border));
                        }
                    }
                    result.extend(depth_look);
                    if let (Some(surface), Some(program)) = (surface, shadow_program) {
                        if let Some(shadow) = state.window_shadow_element(
                            output,
                            entry,
                            surface,
                            program.clone(),
                            visual,
                        ) {
                            result.push(crate::backend::udev::OutputRenderElements::Shadow(shadow));
                        }
                    }
                    continue;
                }
                let alpha = surface
                    .map(|surface| state.window_render_alpha_for(surface, entry.is_fullscreen()))
                    .unwrap_or(1.0)
                    * visual.opacity;
                let visual_offset: Point<i32, Logical> = Point::from((
                    visual.offset.x.round() as i32,
                    visual.offset.y.round() as i32,
                ));
                let visual_size = visual.rounded_size_or(window.geometry().size);
                let render_location =
                    entry.rect.loc - output_geo.loc - window.geometry().loc + visual_offset;
                if let Some(surface) = surface {
                    let (popups, main) = state.window_surface_elements(
                        renderer,
                        output,
                        window,
                        surface,
                        render_location,
                        visual_size,
                        alpha,
                        rounded_program.cloned(),
                        entry.is_floating(),
                        entry.is_fullscreen(),
                    );
                    result.extend(popups);
                    // A group's tabs sit above its own window and below
                    // anything stacked over that window.
                    if let Some(tabs) = tab_layers.remove(surface) {
                        result.push(crate::backend::udev::OutputRenderElements::Composited(
                            tabs.strip,
                        ));
                        if let Some(region) = tabs.frost {
                            tab_frost_regions.push((result.len(), region));
                        }
                        result.extend(
                            tabs.shadow
                                .map(crate::backend::udev::OutputRenderElements::Shadow),
                        );
                    }
                    if let Some(program) = border_program {
                        if let Some(border) = state.window_border_element(
                            output,
                            entry,
                            surface,
                            program.clone(),
                            visual,
                        ) {
                            result.push(crate::backend::udev::OutputRenderElements::Border(border));
                        }
                    }
                    result.extend(depth_look);
                    result.extend(main);
                } else {
                    result.extend(
                        window
                            .render_elements::<WaylandSurfaceRenderElement<GlesRenderer>>(
                                renderer,
                                render_location.to_physical_precise_round(output_scale),
                                scale,
                                alpha,
                            )
                            .into_iter()
                            .map(SpaceRenderElements::Surface)
                            .map(crate::backend::udev::OutputRenderElements::Space),
                    );
                }
                // The glass layer sits directly behind its own window's
                // surface, in the window's real z-slot -- not hoisted above
                // everything. Front-to-back (index 0 topmost): surface,
                // then glass, then shadow. Skipped windows (depth-replaced)
                // have no glass layer here; their replacement pass owns them.
                if let Some(layers) = surface.and_then(|s| glass_layers.remove(s)) {
                    result.extend(layers);
                }
                if let (Some(surface), Some(program)) = (surface, shadow_program) {
                    if let Some(shadow) =
                        state.window_shadow_element(output, entry, surface, program.clone(), visual)
                    {
                        result.push(crate::backend::udev::OutputRenderElements::Shadow(shadow));
                    }
                }
            }
        }

        #[allow(clippy::too_many_arguments, clippy::mutable_key_type)]
        fn append_layers(
            state: &Tide,
            renderer: &mut GlesRenderer,
            output: &Output,
            kinds: &[WlrLayer],
            skip: &[WlSurface],
            glass_layers: &mut HashMap<WlSurface, Vec<crate::backend::udev::OutputRenderElements>>,
            result: &mut Vec<crate::backend::udev::OutputRenderElements>,
        ) {
            let output_scale = output.current_scale().fractional_scale();
            let scale = Scale::from(output_scale);
            let layer_map = layer_map_for_output(output);
            for kind in kinds {
                // Natural stacking order (last-mapped topmost) unless a
                // `layer_rule { z_order = N }` overrides it -- stable sort
                // so untouched namespaces (the common case, all default 0)
                // keep exactly the order `.rev()` already gave them.
                let mut layers: Vec<_> = layer_map.layers_on(*kind).rev().collect();
                layers.sort_by_key(|layer| {
                    std::cmp::Reverse(state.config.layer_z_order(layer.namespace()).unwrap_or(0))
                });
                for layer in layers {
                    if state.unmapped_layer_surfaces.contains(layer.wl_surface())
                        || skip.contains(layer.wl_surface())
                    {
                        continue;
                    }
                    let Some(geometry) = layer_map.layer_geometry(layer) else {
                        continue;
                    };
                    result.extend(
                        layer
                            .render_elements::<WaylandSurfaceRenderElement<GlesRenderer>>(
                                renderer,
                                geometry.loc.to_physical_precise_round(output_scale),
                                scale,
                                1.0,
                            )
                            .into_iter()
                            .map(SpaceRenderElements::Surface)
                            .map(crate::backend::udev::OutputRenderElements::Space),
                    );
                    // The frost layer for `layer_rule { blur = true }` sits
                    // directly behind the surface's own real per-pixel
                    // alpha, same "surface, then glass" order windows
                    // already use -- ordinary GL blending shows it through
                    // wherever the surface itself is translucent.
                    if let Some(layers) = glass_layers.remove(layer.wl_surface()) {
                        result.extend(layers);
                    }
                }
            }
        }

        append_windows(
            self,
            renderer,
            output,
            true,
            skip,
            shadow_program.as_ref(),
            rounded_program.as_ref(),
            border_program.as_ref(),
            placements,
            &mut *depth_layers,
            &mut *glass_layers,
            &mut tab_layers,
            &mut tab_frost_regions,
            &mut result,
        );
        append_layers(
            self,
            renderer,
            output,
            &[WlrLayer::Overlay, WlrLayer::Top],
            skip,
            &mut *glass_layers,
            &mut result,
        );
        if let Some(amount) = self.layer_dim_amount(output) {
            if let Some(size) = self.space.output_geometry(output).map(|geo| geo.size) {
                let scale = output.current_scale().fractional_scale();
                let buffer = self
                    .render
                    .gpu
                    .layer_dim_buffers
                    .entry(output.clone())
                    .or_insert_with(|| SolidColorBuffer::new((0, 0), [0.0, 0.0, 0.0, 1.0]));
                buffer.update(size, [0.0, 0.0, 0.0, 1.0]);
                result.push(crate::backend::udev::OutputRenderElements::Dim(
                    SolidColorRenderElement::from_buffer(
                        buffer,
                        (0, 0),
                        Scale::from(scale),
                        amount,
                        Kind::Unspecified,
                    ),
                ));
            }
        }
        append_windows(
            self,
            renderer,
            output,
            false,
            skip,
            shadow_program.as_ref(),
            rounded_program.as_ref(),
            border_program.as_ref(),
            placements,
            &mut *depth_layers,
            &mut *glass_layers,
            &mut tab_layers,
            &mut tab_frost_regions,
            &mut result,
        );
        // The canvas grid and caustics sit between windows and the
        // layer-shell wallpaper: awww/swaybg attach at the Background layer
        // inside the layer map, so they must be pushed BEFORE that layer
        // here (front-to-back, index 0 topmost) or the wallpaper would
        // cover them -- exactly what happened when these were spliced after
        // `space_elements` by the backends.
        result.extend(backdrop);
        append_layers(
            self,
            renderer,
            output,
            &[WlrLayer::Bottom, WlrLayer::Background],
            skip,
            &mut *glass_layers,
            &mut result,
        );
        if with_tab_frost {
            self.add_tab_frost(renderer, output, tab_frost_regions, &mut result);
        }
        Some(result)
    }

    /// The live output displaying the largest visible share of `surface`.
    /// Classic can use its authoritative `Space` geometry directly. Ocean
    /// must resolve through camera placements because world coordinates and
    /// physical output coordinates intentionally do not share an origin.
    pub(crate) fn rendered_output_for_surface(&self, surface: &WlSurface) -> Option<Output> {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Workspaces {
            let window = self.mapped_toplevel_window(surface)?;
            return self.output_for_window(&window);
        }

        self.space
            .outputs()
            .filter_map(|output| {
                let output_geo = self.space.output_geometry(output)?;
                let placement = self
                    .render_placements(output)?
                    .into_iter()
                    .find(|placement| {
                        placement
                            .surface()
                            .is_some_and(|candidate| candidate == surface)
                    })?;
                let rect = crate::placement::translated_rect(placement.rect, placement.view_offset);
                let intersection = output_geo.intersection(rect)?;
                let area = i64::from(intersection.size.w) * i64::from(intersection.size.h);
                Some((output.clone(), area))
            })
            .max_by(|(output_a, area_a), (output_b, area_b)| {
                area_a
                    .cmp(area_b)
                    .then_with(|| output_b.name().cmp(&output_a.name()))
            })
            .map(|(output, _)| output)
    }

    /// The compositor-owned rectangle at which `surface` is actually drawn
    /// on `output`. In Ocean this includes camera translation and screen-pin
    /// placement; callers must not substitute the window's world `Space`
    /// geometry when anchoring output-local effects.
    pub(super) fn rendered_rect_on_output(
        &self,
        surface: &WlSurface,
        output: &Output,
    ) -> Option<Rectangle<i32, Logical>> {
        self.render_placements(output)?
            .into_iter()
            .find(|placement| {
                placement
                    .surface()
                    .is_some_and(|candidate| candidate == surface)
            })
            .map(|placement| {
                crate::placement::translated_rect(placement.rect, placement.view_offset)
            })
    }

    /// Marks that something changed and a frame needs to be composited.
    /// Backends should render only when this is true (or a toast is active)
    /// rather than redrawing every frame regardless of damage.
    pub fn request_redraw(&mut self) {
        self.render.motion.redraw_requests.request_all();
        if let Some(wakeup) = &self.render.motion.redraw_wakeup {
            wakeup.ping();
        }
        #[cfg(feature = "accessibility")]
        self.schedule_accessibility_sync();
    }

    /// Scope backend work to a live output. Capture and animation wakeups
    /// change pixels, not the accessibility tree. Coalescing is bounded by
    /// the live output set rather than a hardware-specific output count.
    pub(crate) fn request_output_redraw(&mut self, output: &Output) {
        if !self.space.outputs().any(|mapped| mapped == output) {
            return;
        }
        self.render.motion.redraw_requests.request_output(output);
        if let Some(wakeup) = &self.render.motion.redraw_wakeup {
            wakeup.ping();
        }
    }

    /// Damage a committed surface's current scene. The compositor calls this
    /// before and after role/geometry handling so both old and new extents
    /// are cleared. Lifecycle/layout/focus changes may still request global
    /// damage through their existing paths; unknown roles retain that fallback.
    #[allow(clippy::mutable_key_type)] // Stable Wayland protocol identity.
    pub(crate) fn request_surface_commit_redraw(&mut self, root: &WlSurface) {
        #[cfg(feature = "accessibility")]
        self.schedule_accessibility_sync();
        if self.mapped_toplevel_window(root).is_some() {
            self.request_surface_redraws(&HashSet::from([root.clone()]));
            return;
        }
        let output = self
            .space
            .outputs()
            .find(|output| {
                layer_map_for_output(output)
                    .layer_for_surface(root, WindowSurfaceType::TOPLEVEL)
                    .is_some()
            })
            .cloned();
        if let Some(output) = output {
            self.request_output_redraw(&output);
        } else {
            self.request_redraw();
        }
    }

    /// Queue cosmetic physics changes on every output that renders an
    /// affected window. Placement filtering preserves independent/shared Ocean
    /// views, screen pins, and Classic floating overlap without an owner cache.
    #[allow(clippy::mutable_key_type)] // Bounded set of stable Wayland protocol identities.
    pub(super) fn request_surface_redraws(&mut self, surfaces: &HashSet<WlSurface>) {
        if surfaces.is_empty()
            || self.render.motion.redraw_requests.is_global()
            || !matches!(self.session_lock, SessionLock::Unlocked)
        {
            return;
        }
        // Mapping may have happened since the last backend frame; Classic's
        // per-output Space cache must reflect those live windows before use.
        self.refresh_space();
        let outputs: Vec<Output> = self.space.outputs().cloned().collect();
        let mut requested = false;
        for output in outputs {
            let Some(placements) = self.render_placements(&output) else {
                continue;
            };
            requested |= self.render.motion.redraw_requests.request_surface_changes(
                &output,
                &placements,
                surfaces,
            );
        }
        if requested {
            if let Some(wakeup) = &self.render.motion.redraw_wakeup {
                wakeup.ping();
            }
        }
    }

    pub(crate) fn install_redraw_wakeup(
        &mut self,
        wakeup: smithay::reexports::calloop::ping::Ping,
    ) {
        self.render.motion.redraw_wakeup = Some(wakeup);
    }

    /// Whether a frame was explicitly marked dirty. Timed toasts request
    /// their next frame from the backend after each successful render;
    /// treating every live toast as implicitly dirty here would make a
    /// persistent error toast redraw forever at the timer's full rate.
    /// Clears the flag as a side effect, since the caller is about to render.
    pub(crate) fn take_redraw_requests(&mut self) -> crate::redraw::RedrawRequests {
        self.render.motion.redraw_requests.take()
    }

    /// The area tiled windows lay out into on `output`: the output's own
    /// geometry with any layer-shell exclusive zone (a bar's height, say)
    /// subtracted, translated from `non_exclusive_zone()`'s output-local
    /// coordinates into `space`-global ones. Not yet gap-inset -- callers
    /// that want a single rect filling this whole area (maximize) apply
    /// `layout::inset` themselves; `Layouts::layout` does it per-leaf.
    pub(crate) fn output_tiling_area(&self, output: &Output) -> Option<Rectangle<i32, Logical>> {
        let output_geo = self.space.output_geometry(output)?;
        let mut area = layer_map_for_output(output).non_exclusive_zone();
        if let Some(error) = &self.config_error_overlay {
            let reserved = error.reserved_height().min(area.size.h.max(0));
            area.loc.y += reserved;
            area.size.h -= reserved;
        }
        area.loc += output_geo.loc;
        Some(area)
    }

    /// The output-local physical rectangle produced by the shared placement
    /// and visual-animation contract. Backdrop capture and glass rendering
    /// use this same helper so they cannot drift from the window itself when
    /// the active spatial engine applies a camera transform.
    pub(super) fn placement_physical_rect(
        &self,
        placement: &crate::placement::PlacedWindow,
        output: &Output,
    ) -> Option<Rectangle<i32, Physical>> {
        let output_geo = self.space.output_geometry(output)?;
        let output_scale = output.current_scale().fractional_scale();
        let visual = self.placement_visual_sample(placement);
        let visual_offset: Point<i32, Logical> = Point::from((
            visual.offset.x.round() as i32,
            visual.offset.y.round() as i32,
        ));
        let size = visual.rounded_size_or(placement.window.geometry().size);
        let logical_rect =
            Rectangle::new(placement.rect.loc - output_geo.loc + visual_offset, size);
        Some(logical_rect.to_physical_precise_round(output_scale))
    }

    fn capture_workspace_desktop(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        geometry: Rectangle<i32, Physical>,
    ) -> Option<GlesTexture> {
        let placements = self.render_placements(output)?;
        let glass_surfaces = self.glass_eligible_surfaces(&placements);
        #[allow(clippy::mutable_key_type)]
        let mut glass_layers =
            self.glass_layer_elements(renderer, output, &placements, &glass_surfaces);
        let (mut depth_elements, depth_surfaces) =
            self.depth_frame_elements(renderer, output, &placements);
        // Glass windows render in their normal z-slot; only depth-replaced
        // windows are skipped.
        let skip = depth_surfaces;
        // The canvas grid, caustics, and BelowWindows ripples ride inside
        // the walk so a layer-shell wallpaper engine can't cover them.
        let ocean_canvas = self.ocean_canvas_frame_element(renderer, output);
        let caustics = self.caustics_frame_element(renderer, output);
        let backdrop: Vec<crate::backend::udev::OutputRenderElements> =
            ocean_canvas.into_iter().chain(caustics).collect();
        let space_elements = self.desktop_render_elements(
            renderer,
            output,
            &placements,
            &skip,
            &mut depth_elements,
            &mut glass_layers,
            backdrop,
            false,
        )?;
        let closing_windows = self.closing_window_frame_elements(renderer, output);
        let elements: Vec<crate::backend::udev::OutputRenderElements> = closing_windows
            .into_iter()
            .chain(space_elements)
            .chain(
                self.wallpaper_capture_element(output, renderer)
                    .map(crate::backend::udev::OutputRenderElements::Wallpaper),
            )
            .collect();
        crate::backdrop::capture_once(
            renderer,
            geometry,
            &elements,
            output.current_scale().fractional_scale(),
        )
    }

    /// Captures the currently-visible desktop for a queued workspace
    /// switch, applies the switch, optionally captures the incoming desktop
    /// for synchronized motion, then starts the transition.
    ///
    /// Both backends call this only after submitting the visible outgoing
    /// frame. Captures contain the desktop and wallpaper, while compositor
    /// chrome (cursor, toast, overview, tab strip) remains live above the
    /// transition. If the optional incoming capture fails, the effect falls
    /// back to the one-texture wipe. If the outgoing capture fails, the
    /// workspace still switches immediately rather than leaving input
    /// apparently ignored.
    pub(crate) fn capture_pending_workspace_transition(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) {
        let output_name = output.name();
        let Some(target) = self
            .render
            .motion
            .pending_workspace_transitions
            .remove(&output_name)
        else {
            return;
        };
        let current = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output_name);
        if current == target {
            return;
        }
        let water_transition =
            self.config.water_effects && self.config.workspace_transition.enabled;
        let smooth_transition =
            self.config.animations.enabled && self.config.animations.workspace.enabled;
        if !water_transition && !smooth_transition {
            self.apply_workspace_switch(output, current, target);
            return;
        }

        let direction_mode = if water_transition {
            self.config.workspace_transition.direction
        } else {
            crate::config::WorkspaceTransitionDirectionMode::Auto
        };
        let direction = match direction_mode {
            crate::config::WorkspaceTransitionDirectionMode::Auto if target > current => {
                crate::workspace_transition::WorkspaceTransitionDirection::RightToLeft
            }
            crate::config::WorkspaceTransitionDirectionMode::Auto => {
                crate::workspace_transition::WorkspaceTransitionDirection::LeftToRight
            }
            crate::config::WorkspaceTransitionDirectionMode::LeftToRight => {
                crate::workspace_transition::WorkspaceTransitionDirection::LeftToRight
            }
            crate::config::WorkspaceTransitionDirectionMode::RightToLeft => {
                crate::workspace_transition::WorkspaceTransitionDirection::RightToLeft
            }
        };
        let geometry = output
            .current_mode()
            .map(|mode| Rectangle::from_size(mode.size));

        let outgoing_texture = geometry
            .and_then(|geometry| self.capture_workspace_desktop(renderer, output, geometry));
        let workspace_motion =
            water_transition && self.config.workspace_transition.workspace_motion;

        self.apply_workspace_switch(output, current, target);

        let incoming_texture = if workspace_motion && outgoing_texture.is_some() {
            geometry.and_then(|geometry| self.capture_workspace_desktop(renderer, output, geometry))
        } else {
            None
        };

        if let (Some(outgoing_texture), Some(geometry)) = (outgoing_texture, geometry) {
            if water_transition {
                self.render.motion.workspace_transitions.insert(
                    output_name,
                    crate::workspace_transition::WorkspaceTransition::new(
                        outgoing_texture,
                        incoming_texture,
                        direction,
                        geometry,
                        &self.config.workspace_transition,
                    ),
                );
            } else {
                self.render.motion.workspace_glides.insert(
                    output_name,
                    crate::workspace_transition::WorkspaceGlide::new(
                        outgoing_texture,
                        direction,
                        geometry,
                        &self.config.animations.workspace,
                        self.config.animations.slowdown,
                    ),
                );
                return;
            }
            // Cosmetic float-physics disturbance (F1 `light`): every float
            // on the output rocks as the wave passes, kicked from the
            // output's center in the wave's travel direction. Only fires
            // alongside the real wave visual above, not on the early-return
            // discrete-switch path. Fixed synthetic magnitude, same
            // tuning-owed caveat as the map kick.
            const WAVE_KICK_IMPULSE: f64 = 120.0;
            if let Some(output_geo) = self.space.output_geometry(output) {
                let center = (
                    output_geo.loc.x as f64 + output_geo.size.w as f64 / 2.0,
                    output_geo.loc.y as f64 + output_geo.size.h as f64 / 2.0,
                );
                let dx = match direction {
                    crate::workspace_transition::WorkspaceTransitionDirection::LeftToRight => {
                        WAVE_KICK_IMPULSE
                    }
                    crate::workspace_transition::WorkspaceTransitionDirection::RightToLeft => {
                        -WAVE_KICK_IMPULSE
                    }
                };
                self.float_physics_kick_near(output, center, (dx, 0.0));
            }
        }
    }

    /// Builds this output's active wipe element and eagerly evicts its
    /// texture once the animation has finished.
    pub(crate) fn workspace_transition_frame_element(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) -> Option<crate::backend::udev::OutputRenderElements> {
        if !self.config.water_effects
            || !self.config.workspace_transition.enabled
            || !matches!(self.session_lock, SessionLock::Unlocked)
        {
            return None;
        }
        let output_name = output.name();
        if self
            .render
            .motion
            .workspace_transitions
            .get(&output_name)
            .is_some_and(|transition| transition.finished())
        {
            self.render
                .motion
                .workspace_transitions
                .remove(&output_name);
            return None;
        }
        if !self
            .render
            .motion
            .workspace_transitions
            .contains_key(&output_name)
        {
            return None;
        }
        let program = crate::workspace_transition::workspace_transition_program(
            &mut self.render.gpu.workspace_transition_program,
            renderer,
        )?;
        self.render
            .motion
            .workspace_transitions
            .get_mut(&output_name)
            .map(|transition| {
                crate::backend::udev::OutputRenderElements::WorkspaceTransition(
                    transition.frame_element(program),
                )
            })
    }

    pub(crate) fn workspace_glide_frame_element(
        &mut self,
        output: &Output,
    ) -> Option<crate::backend::udev::OutputRenderElements> {
        if !self.config.animations.enabled
            || !self.config.animations.workspace.enabled
            || !matches!(self.session_lock, SessionLock::Unlocked)
        {
            return None;
        }
        let output_name = output.name();
        if self
            .render
            .motion
            .workspace_glides
            .get(&output_name)
            .is_some_and(|transition| transition.finished())
        {
            self.render.motion.workspace_glides.remove(&output_name);
            return None;
        }
        self.render
            .motion
            .workspace_glides
            .get_mut(&output_name)
            .map(|transition| {
                crate::backend::udev::OutputRenderElements::WorkspaceGlide(
                    transition.frame_element(),
                )
            })
    }

    /// Drops transient render state for a disconnected output. In
    /// particular, this releases a full-output texture immediately instead
    /// of retaining VRAM under an orphaned connector name, and drops that
    /// output's swim camera rather than leaving a dead entry keyed by a
    /// connector name that will never come back (or means something else
    /// entirely if a differently-wired connector reuses the same name).
    pub(crate) fn remove_workspace_transition_output(&mut self, output_name: &str) {
        self.render
            .motion
            .pending_workspace_transitions
            .remove(output_name);
        self.render.motion.workspace_transitions.remove(output_name);
        self.render.motion.workspace_glides.remove(output_name);
        self.render.motion.depth_transitions.remove(output_name);
        self.render.motion.ocean_canvases.remove(output_name);
        self.render.motion.compasses.remove(output_name);
        self.render.motion.swim_cameras.remove(output_name);
        self.render
            .motion
            .workspace_scroll_cameras
            .remove(output_name);
        if self.spatial.workspaces.workspace_step_output.as_deref() == Some(output_name) {
            self.spatial.workspaces.workspace_step_output = None;
        }
        self.render.motion.caustics.remove(output_name);
        // Same "connector name might mean something else entirely on
        // replug" reasoning as the rest of this function: a fired
        // on_created_empty for this output's workspace numbers shouldn't
        // silently suppress the command if a different monitor is later
        // plugged into the same port and gets the same connector name.
        self.spatial
            .workspaces
            .workspace_created_empty_fired
            .retain(|(o, _)| o != output_name);
        if self
            .minimap_peek
            .as_ref()
            .is_some_and(|peek| peek.output_name() == output_name)
        {
            self.minimap_peek = None;
        }
    }
}
