//! Raw drm-rs atomic async page-flip fast path beside Smithay's `DrmCompositor`.
//!
//! Linux DRM atomic async commits (`DRM_MODE_PAGE_FLIP_ASYNC`) may only update
//! `FB_ID` on the primary plane while keeping format, modifier, crop,
//! destination geometry, transform, and every other plane unchanged. To honor
//! that contract without modifying Smithay:
//!
//! 1. A synchronous `DrmCompositor` direct-scanout frame arms this state with
//!    the exact surface, geometry, format/modifier, and cursor-plane snapshot
//!    already programmed on the CRTC.
//! 2. Subsequent fullscreen frames from the same client with matching geometry
//!    and unchanged cursor state export their new `wl_buffer` via the same
//!    render-node-filtered `GbmFramebufferExporter` and submit a minimal
//!    `FB_ID`-only atomic commit (`NONBLOCK | PAGE_FLIP_EVENT | PAGE_FLIP_ASYNC`).
//! 3. A cursor that only moved (same image) is moved with the legacy
//!    `DRM_IOCTL_MODE_CURSOR` move ioctl before the flip, because the kernel
//!    rejects any `CRTC_X`/`CRTC_Y` change inside an async commit. See
//!    `move_cursor_plane`.
//! 4. Any rejection, scene change, cursor image change, or mode/VRR change
//!    exits back to `DrmCompositor`, holding the last async-flipped buffer
//!    alive until `DrmCompositor`'s next synchronous VBlank completes. See
//!    `async_handoff.rs` for when `DrmCompositor` needs a reset after that.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        allocator::{dmabuf::Dmabuf, gbm::GbmDevice, Buffer as AllocatorBuffer, Format},
        drm::{
            exporter::{
                gbm::{GbmFramebufferExporter, NodeFilter},
                ExportBuffer, ExportFramebuffer,
            },
            gbm::GbmFramebuffer,
            DrmDeviceFd, DrmNode, DrmSurface, Framebuffer,
        },
        renderer::{
            element::{
                Element, Id, Kind, RenderElementPresentationState, RenderElementState,
                RenderElementStates,
            },
            utils::{Buffer as WaylandBuffer, CommitCounter, RendererSurfaceStateUserData},
        },
    },
    desktop::utils::OutputPresentationFeedback,
    reexports::{
        drm::control::{
            atomic::AtomicModeReq, framebuffer, plane, property, AtomicCommitFlags,
            Device as ControlDevice,
        },
        wayland_server::{
            backend::ObjectId,
            protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
            Resource, Weak,
        },
    },
    utils::{Buffer as BufferCoords, Physical, Point, Rectangle, Scale, Size, Transform},
    wayland::{compositor::with_states, dmabuf::get_dmabuf},
};

use super::{
    async_buffers::ClientBuffers,
    async_handoff::ScanoutHandoff,
    perf::{scanout_blocker, ScanoutBlocker},
};

const MAX_CACHED_FBS: usize = 8;

/// Exact primary-plane geometry and format established by the arming
/// synchronous `DrmCompositor` scanout frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AsyncScanoutGeometry {
    pub format: Format,
    pub buffer_size: Size<i32, BufferCoords>,
    pub transform: Transform,
    pub src_bits: [u64; 4],
    pub dst: Rectangle<i32, Physical>,
}

impl AsyncScanoutGeometry {
    pub(crate) fn from_element<E: Element>(
        element: &E,
        scale: Scale<f64>,
        format: Format,
        buffer_size: Size<i32, BufferCoords>,
    ) -> Self {
        let src = element.src();
        Self {
            format,
            buffer_size,
            transform: element.transform(),
            src_bits: [
                src.loc.x.to_bits(),
                src.loc.y.to_bits(),
                src.size.w.to_bits(),
                src.size.h.to_bits(),
            ],
            dst: element.geometry(scale),
        }
    }
}

/// Snapshot of cursor-plane state during an armed fullscreen scanout. Any
/// cursor movement, appearance, disappearance, or image change invalidates the
/// match so one synchronous `DrmCompositor` frame updates the cursor plane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ArmedCursor {
    Hidden,
    HardwarePlane {
        id: Id,
        commit: CommitCounter,
        geometry: Rectangle<i32, Physical>,
        /// `Element::location`, the point Smithay's `DrmCompositor` uses for
        /// the cursor plane's `CRTC_X`/`CRTC_Y`.
        location: Point<i32, Physical>,
    },
}

/// How the cursor changed between the armed snapshot and a candidate frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorChange {
    Unchanged,
    /// Same hardware cursor image (element, commit and size); only its
    /// position differs. Carries the new plane location.
    Moved(Point<i32, Physical>),
    /// Image, commit, size or visibility changed. The cursor plane needs a
    /// new buffer, which only a synchronous `DrmCompositor` frame provides.
    Changed,
}

pub(crate) fn classify_cursor_change(armed: &ArmedCursor, now: &ArmedCursor) -> CursorChange {
    match (armed, now) {
        (ArmedCursor::Hidden, ArmedCursor::Hidden) => CursorChange::Unchanged,
        (
            ArmedCursor::HardwarePlane {
                id: armed_id,
                commit: armed_commit,
                geometry: armed_geometry,
                location: armed_location,
            },
            ArmedCursor::HardwarePlane {
                id,
                commit,
                geometry,
                location,
            },
        ) => {
            if armed_id != id || armed_commit != commit || armed_geometry.size != geometry.size {
                CursorChange::Changed
            } else if armed_geometry.loc == geometry.loc && armed_location == location {
                CursorChange::Unchanged
            } else {
                CursorChange::Moved(*location)
            }
        }
        _ => CursorChange::Changed,
    }
}

/// Why an armed async scanout went back to a synchronous `DrmCompositor`
/// frame. Counted per output in `tidectl perf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsyncExitReason {
    /// Same cursor image at a new position, and the position-only fast path
    /// did not run (disabled, unsupported output transform, plane check or
    /// ioctl failure).
    CursorMoved,
    /// Cursor image, commit, size or visibility changed, or the cursor fell
    /// back to software composition.
    CursorImage,
    /// Anything else: scene, surface, geometry, buffer or tearing policy.
    Other,
}

/// Where the cursor plane's top-left corner goes for a cursor element at
/// `element_location`, computed the way Smithay's
/// `DrmCompositor::try_assign_cursor_plane` computes `cursor_plane_location`:
///
/// ```text
/// t = output_transform.invert()
/// t.transform_point_in(element_location, output_size)
///     - t.transform_point_in((0, 0), cursor_plane_size)
/// ```
///
/// TideWM does not know which `cursor_plane_size` Smithay picked from the
/// plane's size hints, so only `Transform::Normal` is supported. Other
/// transforms return `None` and keep the synchronous path.
pub(crate) fn cursor_plane_location(
    element_location: Point<i32, Physical>,
    output_transform: Transform,
    output_size: Size<i32, Physical>,
) -> Option<Point<i32, Physical>> {
    if output_transform != Transform::Normal {
        return None;
    }
    // `Normal` inverts to itself and `transform_point_in` is the identity for
    // it, so the cursor plane size term is (0, 0) whatever size Smithay chose.
    let transform = output_transform.invert();
    Some(transform.transform_point_in(element_location, &output_size))
}

/// Decide what an armed async frame does about the cursor: keep it, move it
/// with the legacy ioctl to the returned plane location, or leave async mode.
pub(crate) fn plan_cursor(
    change: CursorChange,
    cursor_move_enabled: bool,
    output_transform: Transform,
    output_size: Size<i32, Physical>,
) -> Result<Option<Point<i32, Physical>>, AsyncExitReason> {
    match change {
        CursorChange::Unchanged => Ok(None),
        CursorChange::Changed => Err(AsyncExitReason::CursorImage),
        CursorChange::Moved(location) => cursor_move_enabled
            .then(|| cursor_plane_location(location, output_transform, output_size))
            .flatten()
            .map(Some)
            .ok_or(AsyncExitReason::CursorMoved),
    }
}

/// One attempt to move the cursor plane outside `DrmCompositor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CursorMoveReport {
    pub ok: bool,
    /// Time spent in the move ioctl, when it ran. On NVIDIA it blocks while
    /// a primary flip is still pending, so its maximum shows stalls.
    pub ioctl: Option<Duration>,
}

#[derive(Debug, Clone)]
pub(crate) struct ArmedScanout {
    pub surface: Weak<WlSurface>,
    pub geometry: AsyncScanoutGeometry,
    pub last_buffer: Weak<WlBuffer>,
    pub last_commit: CommitCounter,
    pub cursor: ArmedCursor,
    /// The cursor plane was found lit on this CRTC once in this armed
    /// session, so the legacy move ioctl moves the plane Smithay programmed.
    pub cursor_plane_checked: bool,
    /// `VRR_ENABLED` as the arming `DrmCompositor` frame committed it.
    pub vrr: bool,
}

/// Whether the CRTC still has the state the arming frame committed, so an
/// `FB_ID`-only async commit shows the right thing. A pending modeset, or a
/// VRR change Smithay accepted without one (`use_vrr` then updates its
/// current state at once and `commit_pending` stays false), needs a
/// `DrmCompositor` frame: only that sends `VRR_ENABLED`.
pub(crate) fn crtc_state_unchanged(commit_pending: bool, armed_vrr: bool, vrr: bool) -> bool {
    !commit_pending && armed_vrr == vrr
}

/// What an armed output does with one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArmedFramePlan {
    /// Flip the client's new buffer.
    Flip,
    /// Nothing new to flip: stay armed and skip the frame (moving the
    /// cursor first when it moved).
    Skip,
    /// Hand off to a synchronous `DrmCompositor` frame.
    Exit,
}

/// Plans an armed frame. A redraw while the client has no new buffer (a
/// cursor move, another output's damage, an animation tick) skips the frame
/// instead of leaving tearing for a synchronous commit of the same buffer,
/// unless the client has been quiet long enough that it may be waiting for
/// the arming buffer `DrmCompositor` holds (`release_due`).
pub(crate) fn armed_frame_plan(eligibility: AsyncEligibility, release_due: bool) -> ArmedFramePlan {
    match eligibility {
        AsyncEligibility::Eligible => ArmedFramePlan::Flip,
        AsyncEligibility::SameBuffer if release_due => ArmedFramePlan::Exit,
        AsyncEligibility::SameBuffer => ArmedFramePlan::Skip,
        AsyncEligibility::FallbackToCompositor => ArmedFramePlan::Exit,
    }
}

/// Pure eligibility verdict for one candidate frame against an armed scanout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsyncEligibility {
    Eligible,
    /// Same client buffer/commit as already displayed; let `DrmCompositor`
    /// observe an empty frame rather than re-flipping identical content.
    SameBuffer,
    /// Scene, cursor, surface, or geometry changed; exit async mode cleanly.
    FallbackToCompositor,
}

struct PresentedAsyncFrame {
    /// Retains both the `wl_buffer` and any explicit-sync release point until
    /// another framebuffer has taken over the primary plane.
    _buffer: WaylandBuffer,
    _fb: Arc<GbmFramebuffer>,
}

pub(crate) enum AsyncFlipOutcome {
    /// Minimal atomic `FB_ID` async flip succeeded and will produce a VBlank
    /// page-flip completion event.
    Submitted {
        cursor_plane: bool,
        render_states: RenderElementStates,
    },
    /// Frame is not eligible for async flip (scene/cursor/buffer unchanged or
    /// mismatched); caller should proceed with `DrmCompositor`.
    NotEligible(AsyncExitReason),
    /// DRM rejected the async atomic commit (e.g. `EINVAL` / `EBUSY`); caller
    /// should count the rejection and fall back to `DrmCompositor`.
    Rejected,
    /// The client has no new buffer; the cursor plane was moved if the
    /// cursor moved. Nothing was flipped, so the caller skips this frame and
    /// stays in async mode.
    Skipped {
        cursor_plane: bool,
        render_states: RenderElementStates,
    },
}

pub(crate) struct AsyncFlipState {
    primary_fb_id_prop: Option<property::Handle>,
    /// The only cursor plane usable on this CRTC, if there is exactly one.
    /// The legacy move ioctl acts on the kernel's `crtc->cursor`; with a
    /// single candidate that is the plane Smithay assigns too.
    cursor_plane: Option<plane::Handle>,
    cursor_move_report: Option<CursorMoveReport>,
    logged_cursor_move_error: bool,
    exporter: GbmFramebufferExporter<DrmDeviceFd>,
    fb_cache: Vec<(Weak<WlBuffer>, Arc<GbmFramebuffer>)>,
    pending_arm: Option<ArmedScanout>,
    armed: Option<ArmedScanout>,
    handoff: ScanoutHandoff<PresentedAsyncFrame, OutputPresentationFeedback>,
    /// Buffers the fullscreen client showed, to tell whether it can run out
    /// while `DrmCompositor` holds the arming one.
    client_buffers: ClientBuffers<ObjectId, Weak<WlBuffer>>,
    /// Suppresses repeated rejection ioctls while the same surface, geometry,
    /// and VRR state remain active after a non-EBUSY DRM error.
    rejected_for: Option<(Weak<WlSurface>, AsyncScanoutGeometry, bool)>,
    logged_rejection: bool,
}

impl AsyncFlipState {
    pub(crate) fn new(
        drm_surface: &DrmSurface,
        gbm: GbmDevice<DrmDeviceFd>,
        render_node: DrmNode,
    ) -> Self {
        let primary_fb_id_prop = if drm_surface.is_legacy() {
            None
        } else {
            lookup_primary_fb_id_prop(drm_surface)
        };
        let cursor_plane = match drm_surface.planes().cursor.as_slice() {
            [only] if !drm_surface.is_legacy() => Some(only.handle),
            _ => None,
        };
        Self {
            primary_fb_id_prop,
            cursor_plane,
            cursor_move_report: None,
            logged_cursor_move_error: false,
            exporter: GbmFramebufferExporter::new(gbm, NodeFilter::Node(render_node)),
            fb_cache: Vec::new(),
            pending_arm: None,
            armed: None,
            handoff: ScanoutHandoff::default(),
            client_buffers: ClientBuffers::default(),
            rejected_for: None,
            logged_rejection: false,
        }
    }

    pub(crate) fn is_armed(&self) -> bool {
        self.armed.is_some()
    }

    /// A synchronous `DrmCompositor` frame was just queued. Records arming
    /// metadata when it was a direct-scanout frame, promoted to active
    /// `armed` when its VBlank completes. The frame sent every plane
    /// `DrmCompositor` uses, so KMS matches it again.
    pub(crate) fn note_sync_scanout_queued(&mut self, armed: Option<ArmedScanout>) {
        self.pending_arm = armed;
        self.handoff.compositor_frame_queued();
    }

    /// Clear any unpromoted arming metadata when `queue_frame` fails or returns
    /// `EmptyFrame`.
    pub(crate) fn clear_pending_arm(&mut self) {
        self.pending_arm = None;
    }

    /// Complete a raw drm-rs async flip on `DrmEvent::VBlank(crtc)`.
    /// Returns the `OutputPresentationFeedback` if this VBlank belonged to an
    /// async flip (in which case the caller must NOT call
    /// `compositor.frame_submitted()`).
    pub(crate) fn on_async_vblank(&mut self) -> Option<OutputPresentationFeedback> {
        self.handoff.on_async_vblank(Instant::now())
    }

    /// Time left before an armed output that gets no new client buffer
    /// should hand off, so `DrmCompositor`'s next frame releases the client
    /// buffer it kept from the arming frame. `None` while not armed or while
    /// that buffer is still the one on screen.
    pub(crate) fn arming_buffer_release_in(&self, window: Duration) -> Option<Duration> {
        if !self.is_armed() || !self.client_may_starve() {
            return None;
        }
        self.handoff.release_due_in(window, Instant::now())
    }

    /// The client has not shown enough live buffers to prove it has one to
    /// spare while `DrmCompositor` holds the arming buffer.
    fn client_may_starve(&self) -> bool {
        self.client_buffers.can_starve(|buffer| buffer.is_alive())
    }

    fn note_client_buffer(&mut self, surface: &WlSurface, buffer: &WlBuffer) {
        self.client_buffers
            .note(surface.id(), buffer.downgrade(), |seen| seen.is_alive());
    }

    /// Notify that a synchronous `DrmCompositor` VBlank completed via
    /// `compositor.frame_submitted()`. Drops any buffer held across the handoff
    /// and promotes any freshly scanned-out fullscreen frame to armed.
    pub(crate) fn on_compositor_vblank(&mut self) {
        self.handoff.on_compositor_vblank();
        self.armed = self.pending_arm.take();
        if self.armed.is_none() {
            self.logged_rejection = false;
        }
    }

    /// Prepare to hand control back to `DrmCompositor` for a synchronous frame.
    /// Moves the currently scanned-out async buffer into a hold kept alive
    /// until `DrmCompositor`'s next VBlank.
    pub(crate) fn prepare_for_compositor_frame(&mut self) {
        self.armed = None;
        self.pending_arm = None;
        self.handoff.hand_off();
    }

    /// The handoff frame was empty. Returns `true` once when KMS still shows
    /// state the async path set (a client buffer or a cursor position
    /// `DrmCompositor` never committed); the caller then calls
    /// `compositor.reset_state()` and draws a full frame.
    pub(crate) fn take_compositor_divergence(&mut self) -> bool {
        self.handoff.take_divergence()
    }

    /// `DrmCompositor::use_mode` was just accepted. Leaves async mode without
    /// freeing anything KMS may still scan out or flip to: the old-mode
    /// frame and any async flip in flight stay alive until KMS replaces
    /// them, and the in-flight flip's VBlank is still recognised.
    pub(crate) fn on_mode_change(&mut self) {
        self.armed = None;
        self.pending_arm = None;
        self.handoff.mode_changed();
        // Framebuffers in use stay alive through their own `Arc`.
        self.fb_cache.clear();
        self.rejected_for = None;
        self.logged_rejection = false;
    }

    /// Full teardown on DPMS off, VT switch, or surface reset.
    pub(crate) fn reset_all(&mut self) {
        self.pending_arm = None;
        self.armed = None;
        self.handoff.reset();
        self.client_buffers.clear();
        self.fb_cache.clear();
        self.rejected_for = None;
        self.logged_rejection = false;
        self.cursor_move_report = None;
        self.logged_cursor_move_error = false;
    }

    /// The cursor move attempted by the last `try_async_flip`, if any.
    pub(crate) fn take_cursor_move_report(&mut self) -> Option<CursorMoveReport> {
        self.cursor_move_report.take()
    }

    /// Attempt to present the next frame of an armed fullscreen direct-scanout
    /// window via a minimal raw drm-rs atomic async flip (`FB_ID` only).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_async_flip<E: Element>(
        &mut self,
        drm_surface: &DrmSurface,
        elements: &[E],
        fullscreen_surface: &WlSurface,
        output_phys: Rectangle<i32, Physical>,
        scale: Scale<f64>,
        cursor_snapshot: &ArmedCursor,
        cursor_move_enabled: bool,
        output_transform: Transform,
        release_window: Duration,
        take_feedback: impl FnOnce(&RenderElementStates) -> OutputPresentationFeedback,
    ) -> AsyncFlipOutcome {
        use AsyncExitReason::{CursorMoved, Other};
        self.cursor_move_report = None;
        let Some(fb_id_prop) = self.primary_fb_id_prop else {
            return AsyncFlipOutcome::NotEligible(Other);
        };
        if drm_surface.is_legacy() || self.handoff.flip_pending() {
            return AsyncFlipOutcome::NotEligible(Other);
        }
        let Some(armed) = self.armed.as_ref() else {
            return AsyncFlipOutcome::NotEligible(Other);
        };
        if !crtc_state_unchanged(
            drm_surface.commit_pending(),
            armed.vrr,
            drm_surface.vrr_enabled(),
        ) {
            return AsyncFlipOutcome::NotEligible(Other);
        }
        if armed.surface.upgrade().ok().as_ref() != Some(fullscreen_surface) {
            return AsyncFlipOutcome::NotEligible(Other);
        }
        let cursor_target = match plan_cursor(
            classify_cursor_change(&armed.cursor, cursor_snapshot),
            cursor_move_enabled && self.cursor_plane.is_some(),
            output_transform,
            output_phys.size,
        ) {
            Ok(target) => target,
            Err(reason) => return AsyncFlipOutcome::NotEligible(reason),
        };

        let target_id = Id::from_wayland_resource(fullscreen_surface);
        let cursor_id = match cursor_snapshot {
            ArmedCursor::Hidden => None,
            ArmedCursor::HardwarePlane { id, .. } => Some(id),
        };
        if scanout_blocker(elements, &target_id, output_phys, scale, cursor_id)
            != ScanoutBlocker::Clear
        {
            return AsyncFlipOutcome::NotEligible(Other);
        }

        let Some(element) = elements.iter().find(|element| element.id() == &target_id) else {
            return AsyncFlipOutcome::NotEligible(Other);
        };
        let current_commit = element.current_commit();
        let Some((buffer, dmabuf)) = surface_dmabuf(fullscreen_surface) else {
            return AsyncFlipOutcome::NotEligible(Other);
        };
        let wl_buffer: &WlBuffer = &buffer;
        let Some(fb) = self.export_or_cached_fb(drm_surface, wl_buffer) else {
            return AsyncFlipOutcome::NotEligible(Other);
        };

        let candidate_geometry =
            AsyncScanoutGeometry::from_element(element, scale, fb.format(), dmabuf.size());
        let Some(armed) = self.armed.as_ref() else {
            return AsyncFlipOutcome::NotEligible(Other);
        };
        let eligibility = check_armed_eligibility(
            armed,
            fullscreen_surface,
            wl_buffer,
            current_commit,
            &candidate_geometry,
        );
        // Nothing new from the client for a while means it may be waiting
        // for the arming buffer `DrmCompositor` still holds; one synchronous
        // frame releases it.
        let release_due = self.client_may_starve()
            && self.handoff.release_due_in(release_window, Instant::now()) == Some(Duration::ZERO);
        let plan = armed_frame_plan(eligibility, release_due);
        if plan == ArmedFramePlan::Exit {
            return AsyncFlipOutcome::NotEligible(Other);
        }
        if let Some(location) = cursor_target {
            if !self.move_cursor_plane(drm_surface, location) {
                return AsyncFlipOutcome::NotEligible(CursorMoved);
            }
            if let Some(armed) = self.armed.as_mut() {
                armed.cursor = cursor_snapshot.clone();
            }
            // `DrmCompositor` still records the old cursor position.
            // `move_cursor_plane` marked KMS as diverged: a queued handoff
            // frame sends `DrmCompositor`'s current cursor plane state, and
            // an empty one makes the caller reset it first.
        }
        if plan == ArmedFramePlan::Skip {
            return AsyncFlipOutcome::Skipped {
                cursor_plane: matches!(cursor_snapshot, ArmedCursor::HardwarePlane { .. }),
                render_states: zero_copy_states(target_id, output_phys),
            };
        }

        let fb_handle: framebuffer::Handle = *fb.as_ref().as_ref();
        let mut req = AtomicModeReq::new();
        req.add_property(
            drm_surface.plane(),
            fb_id_prop,
            property::Value::Framebuffer(Some(fb_handle)),
        );
        let flags = AtomicCommitFlags::NONBLOCK
            | AtomicCommitFlags::PAGE_FLIP_EVENT
            | AtomicCommitFlags::PAGE_FLIP_ASYNC;
        match drm_surface.atomic_commit(flags, req) {
            Ok(()) => {
                let render_states = zero_copy_states(target_id, output_phys);
                let feedback = take_feedback(&render_states);
                let cursor_plane = matches!(cursor_snapshot, ArmedCursor::HardwarePlane { .. });
                if let Some(armed) = self.armed.as_mut() {
                    armed.last_buffer = wl_buffer.downgrade();
                    armed.last_commit = current_commit;
                }
                self.note_client_buffer(fullscreen_surface, wl_buffer);
                self.handoff.flip_submitted(
                    PresentedAsyncFrame {
                        _buffer: buffer,
                        _fb: fb,
                    },
                    feedback,
                );
                self.rejected_for = None;
                self.logged_rejection = false;
                AsyncFlipOutcome::Submitted {
                    cursor_plane,
                    render_states,
                }
            }
            Err(error) => {
                if is_permanent_async_rejection(&error) {
                    self.rejected_for = Some((
                        fullscreen_surface.downgrade(),
                        candidate_geometry,
                        drm_surface.vrr_enabled(),
                    ));
                }
                if !self.logged_rejection {
                    tracing::debug!(
                        %error,
                        crtc = ?drm_surface.crtc(),
                        "DRM rejected atomic async page flip; falling back to vsync"
                    );
                    self.logged_rejection = true;
                }
                AsyncFlipOutcome::Rejected
            }
        }
    }

    /// Move the hardware cursor plane that `DrmCompositor` programmed to
    /// `location` without touching anything else on the CRTC.
    ///
    /// The kernel rejects `CRTC_X`/`CRTC_Y` changes in an async atomic commit,
    /// and a separate vblank-synced cursor commit would throttle tearing. The
    /// legacy `DRM_IOCTL_MODE_CURSOR` with only `DRM_MODE_CURSOR_MOVE` keeps
    /// the plane's current framebuffer and size and is accepted from atomic
    /// clients. amdgpu and i915 apply it unsynced; nvidia-drm turns it into a
    /// blocking cursor-only commit, which is quick here because callers only
    /// get this far while no TideWM async flip is pending.
    fn move_cursor_plane(
        &mut self,
        drm_surface: &DrmSurface,
        location: Point<i32, Physical>,
    ) -> bool {
        if !self.cursor_plane_lit(drm_surface) {
            self.cursor_move_report = Some(CursorMoveReport {
                ok: false,
                ioctl: None,
            });
            return false;
        }
        let start = Instant::now();
        // drm-rs deprecates the legacy cursor ioctls in favour of cursor
        // planes. This moves the cursor plane Smithay already set up; no
        // atomic property may carry the move beside an async flip.
        #[allow(deprecated)]
        let result = drm_surface.move_cursor(drm_surface.crtc(), (location.x, location.y));
        let ioctl = start.elapsed();
        // Even a failed move may have reached the plane, so never let
        // `DrmCompositor` reuse its old cursor state after this.
        self.handoff.cursor_moved();
        self.cursor_move_report = Some(CursorMoveReport {
            ok: result.is_ok(),
            ioctl: Some(ioctl),
        });
        match result {
            Ok(()) => true,
            Err(error) => {
                if !self.logged_cursor_move_error {
                    tracing::debug!(
                        %error,
                        crtc = ?drm_surface.crtc(),
                        "Legacy cursor move failed; leaving async flips for this frame"
                    );
                    self.logged_cursor_move_error = true;
                }
                false
            }
        }
    }

    /// Check once per armed session that the single cursor plane is lit on
    /// this CRTC, so the move ioctl targets the plane Smithay programmed.
    fn cursor_plane_lit(&mut self, drm_surface: &DrmSurface) -> bool {
        let Some(plane) = self.cursor_plane else {
            return false;
        };
        let Some(armed) = self.armed.as_mut() else {
            return false;
        };
        if !armed.cursor_plane_checked {
            armed.cursor_plane_checked = drm_surface.get_plane(plane).is_ok_and(|info| {
                info.crtc() == Some(drm_surface.crtc()) && info.framebuffer().is_some()
            });
        }
        armed.cursor_plane_checked
    }

    /// Build arming metadata after a synchronous `DrmCompositor` direct-scanout
    /// frame succeeds for `fullscreen_surface`.
    pub(crate) fn build_armed_scanout<E: Element>(
        &mut self,
        drm_surface: &DrmSurface,
        element: &E,
        fullscreen_surface: &WlSurface,
        scale: Scale<f64>,
        cursor: ArmedCursor,
    ) -> Option<ArmedScanout> {
        self.primary_fb_id_prop?;
        let (buffer, dmabuf) = surface_dmabuf(fullscreen_surface)?;
        let wl_buffer: &WlBuffer = &buffer;
        let fb = self.export_or_cached_fb(drm_surface, wl_buffer)?;
        let geometry =
            AsyncScanoutGeometry::from_element(element, scale, fb.format(), dmabuf.size());
        let vrr_enabled = drm_surface.vrr_enabled();
        if let Some((ref rejected_surf, ref rejected_geo, rejected_vrr)) = self.rejected_for {
            if rejected_surf.upgrade().ok().as_ref() == Some(fullscreen_surface)
                && rejected_geo == &geometry
                && rejected_vrr == vrr_enabled
            {
                return None;
            }
            self.rejected_for = None;
            self.logged_rejection = false;
        }
        self.note_client_buffer(fullscreen_surface, wl_buffer);
        Some(ArmedScanout {
            surface: fullscreen_surface.downgrade(),
            geometry,
            last_buffer: wl_buffer.downgrade(),
            last_commit: element.current_commit(),
            cursor,
            cursor_plane_checked: false,
            vrr: vrr_enabled,
        })
    }

    fn export_or_cached_fb(
        &mut self,
        drm_surface: &DrmSurface,
        wl_buffer: &WlBuffer,
    ) -> Option<Arc<GbmFramebuffer>> {
        self.fb_cache.retain(|(weak, _)| weak.is_alive());
        if let Some((_, fb)) = self
            .fb_cache
            .iter()
            .find(|(weak, _)| weak.upgrade().ok().as_ref() == Some(wl_buffer))
        {
            return Some(Arc::clone(fb));
        }
        let export = ExportBuffer::Wayland(wl_buffer);
        if !self.exporter.can_add_framebuffer(&export) {
            return None;
        }
        // Primary-plane direct scanout in Smithay's `DrmCompositor` always
        // passes `use_opaque = true` so ARGB buffers match opaque primary
        // planes with the same FourCC across sync and async flips.
        let fb = self
            .exporter
            .add_framebuffer(drm_surface.device_fd(), export, true)
            .ok()??;
        let fb = Arc::new(fb);
        if self.fb_cache.len() >= MAX_CACHED_FBS {
            self.fb_cache.remove(0);
        }
        self.fb_cache.push((wl_buffer.downgrade(), Arc::clone(&fb)));
        Some(fb)
    }
}

/// Snapshot the cursor as this output's CRTC shows it. The front-to-back
/// scene starts with `cursor_surface_count` cursor surface elements (drag
/// icons included), then the theme glyph when `has_software_cursor`. Every
/// output builds them wherever the pointer is, and `DrmCompositor` drops the
/// ones that do not touch `output`, so those are left out here too: a pointer
/// on another monitor reads as a hidden cursor. Returns `None` when a
/// software-composited cursor or several cursor elements are on this output
/// (which cannot stay on a single unchanged hardware cursor plane).
pub(crate) fn snapshot_cursor<E: Element>(
    elements: &[E],
    scale: Scale<f64>,
    has_software_cursor: bool,
    cursor_surface_count: usize,
    output: Rectangle<i32, Physical>,
) -> Option<ArmedCursor> {
    let on_output = |element: &E| element.geometry(scale).intersection(output).is_some();
    if has_software_cursor && elements.get(cursor_surface_count).is_none_or(on_output) {
        return None;
    }
    let mut visible = elements
        .get(..cursor_surface_count)?
        .iter()
        .filter(|element| on_output(element));
    let Some(first) = visible.next() else {
        return Some(ArmedCursor::Hidden);
    };
    if visible.next().is_some() || first.kind() != Kind::Cursor {
        return None;
    }
    Some(ArmedCursor::HardwarePlane {
        id: first.id().clone(),
        commit: first.current_commit(),
        geometry: first.geometry(scale),
        location: first.location(scale),
    })
}

fn check_armed_eligibility(
    armed: &ArmedScanout,
    fullscreen_surface: &WlSurface,
    wl_buffer: &WlBuffer,
    current_commit: CommitCounter,
    candidate_geometry: &AsyncScanoutGeometry,
) -> AsyncEligibility {
    if armed.surface.upgrade().ok().as_ref() != Some(fullscreen_surface) {
        return AsyncEligibility::FallbackToCompositor;
    }
    // The cursor is compared separately by `classify_cursor_change`.
    if &armed.geometry != candidate_geometry {
        return AsyncEligibility::FallbackToCompositor;
    }
    if armed.last_commit == current_commit
        || armed.last_buffer.upgrade().ok().as_ref() == Some(wl_buffer)
    {
        return AsyncEligibility::SameBuffer;
    }
    AsyncEligibility::Eligible
}

/// Presentation states for a frame whose only visible content is the
/// fullscreen surface on the primary plane.
fn zero_copy_states(target_id: Id, output_phys: Rectangle<i32, Physical>) -> RenderElementStates {
    let area = output_phys
        .size
        .w
        .max(0)
        .saturating_mul(output_phys.size.h.max(0)) as usize;
    let mut render_states = RenderElementStates::default();
    render_states.states.insert(
        target_id,
        RenderElementState {
            visible_area: area,
            presentation_state: RenderElementPresentationState::ZeroCopy,
            needs_capture: false,
        },
    );
    render_states
}

fn surface_dmabuf(surface: &WlSurface) -> Option<(WaylandBuffer, Dmabuf)> {
    with_states(surface, |states| {
        let renderer_state = states.data_map.get::<RendererSurfaceStateUserData>()?;
        let guard = renderer_state.lock().unwrap();
        let buffer = guard.buffer()?.clone();
        let dmabuf = get_dmabuf(&buffer).ok()?.clone();
        Some((buffer, dmabuf))
    })
}

fn is_permanent_async_rejection(error: &std::io::Error) -> bool {
    error.raw_os_error() != Some(libc::EBUSY) && error.kind() != std::io::ErrorKind::WouldBlock
}

fn lookup_primary_fb_id_prop(drm_surface: &DrmSurface) -> Option<property::Handle> {
    let props = drm_surface.get_properties(drm_surface.plane()).ok()?;
    for &handle in props.as_props_and_values().0 {
        if let Ok(info) = drm_surface.get_property(handle) {
            if info.name().to_str() == Ok("FB_ID") {
                return Some(handle);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::backend::{
        allocator::{Fourcc, Modifier},
        renderer::element::solid::SolidColorRenderElement,
    };

    fn sample_geometry(
        code: Fourcc,
        modifier: Modifier,
        width: i32,
        height: i32,
    ) -> AsyncScanoutGeometry {
        AsyncScanoutGeometry {
            format: Format { code, modifier },
            buffer_size: (width, height).into(),
            transform: Transform::Normal,
            src_bits: [
                0.0_f64.to_bits(),
                0.0_f64.to_bits(),
                (width as f64).to_bits(),
                (height as f64).to_bits(),
            ],
            dst: Rectangle::from_size((width, height).into()),
        }
    }

    #[test]
    fn snapshot_cursor_accepts_hidden_and_single_hw_cursor_only() {
        let scale = Scale::from(1.0);
        let cursor = SolidColorRenderElement::new(
            Id::new(),
            Rectangle::from_size((24, 24).into()),
            CommitCounter::default(),
            [1.0, 1.0, 1.0, 1.0],
            Kind::Cursor,
        );
        let non_cursor = SolidColorRenderElement::new(
            Id::new(),
            Rectangle::from_size((24, 24).into()),
            CommitCounter::default(),
            [1.0, 1.0, 1.0, 1.0],
            Kind::Unspecified,
        );
        assert_eq!(
            snapshot_cursor::<SolidColorRenderElement>(&[], scale, false, 0, output()),
            Some(ArmedCursor::Hidden)
        );
        assert_eq!(
            snapshot_cursor::<SolidColorRenderElement>(&[], scale, true, 0, output()),
            None
        );
        assert_eq!(
            snapshot_cursor(std::slice::from_ref(&cursor), scale, false, 1, output()),
            Some(ArmedCursor::HardwarePlane {
                id: cursor.id().clone(),
                commit: cursor.current_commit(),
                geometry: cursor.geometry(scale),
                location: cursor.location(scale),
            })
        );
        // Drag-and-drop or multi-surface cursor trees exit async mode.
        assert_eq!(
            snapshot_cursor(&[cursor.clone(), cursor], scale, false, 2, output()),
            None
        );
        assert_eq!(
            snapshot_cursor(&[non_cursor], scale, false, 1, output()),
            None
        );
    }

    fn output() -> Rectangle<i32, Physical> {
        Rectangle::from_size((2560, 1440).into())
    }

    fn cursor_element(x: i32, y: i32) -> SolidColorRenderElement {
        SolidColorRenderElement::new(
            Id::new(),
            Rectangle::new((x, y).into(), (24, 24).into()),
            CommitCounter::default(),
            [1.0, 1.0, 1.0, 1.0],
            Kind::Cursor,
        )
    }

    #[test]
    fn snapshot_cursor_reads_a_cursor_on_another_output_as_hidden() {
        let scale = Scale::from(1.0);
        // The pointer sits on a monitor to the right; DrmCompositor drops
        // the element, so this CRTC's cursor plane is off.
        for (x, y) in [(2600, 100), (-40, 100), (100, 1500), (2560, 0)] {
            let off = cursor_element(x, y);
            assert_eq!(
                snapshot_cursor(std::slice::from_ref(&off), scale, false, 1, output()),
                Some(ArmedCursor::Hidden),
                "surface cursor at {x},{y}"
            );
            assert_eq!(
                snapshot_cursor(std::slice::from_ref(&off), scale, true, 0, output()),
                Some(ArmedCursor::Hidden),
                "theme cursor at {x},{y}"
            );
        }
        // Straddling the edge still shows on this CRTC.
        let edge = cursor_element(2550, 100);
        assert!(matches!(
            snapshot_cursor(std::slice::from_ref(&edge), scale, false, 1, output()),
            Some(ArmedCursor::HardwarePlane { .. })
        ));
        assert_eq!(
            snapshot_cursor(std::slice::from_ref(&edge), scale, true, 0, output()),
            None,
            "a composited cursor on this output still blocks async flips"
        );
        // A drag icon on another output does not count against the cursor.
        let cursor = cursor_element(10, 10);
        let icon = cursor_element(3000, 10);
        assert!(matches!(
            snapshot_cursor(&[cursor, icon], scale, false, 2, output()),
            Some(ArmedCursor::HardwarePlane { .. })
        ));
    }

    fn cursor_at(id: &Id, commit: CommitCounter, x: i32, y: i32, size: i32) -> ArmedCursor {
        let element = SolidColorRenderElement::new(
            id.clone(),
            Rectangle::new((x, y).into(), (size, size).into()),
            commit,
            [1.0, 1.0, 1.0, 1.0],
            Kind::Cursor,
        );
        snapshot_cursor(
            std::slice::from_ref(&element),
            Scale::from(1.0),
            false,
            1,
            output(),
        )
        .expect("single hardware cursor")
    }

    #[test]
    fn cursor_change_splits_position_only_from_image_and_visibility_changes() {
        let id = Id::new();
        let commit = CommitCounter::default();
        let armed = cursor_at(&id, commit, 100, 200, 24);

        assert_eq!(
            classify_cursor_change(&armed, &cursor_at(&id, commit, 100, 200, 24)),
            CursorChange::Unchanged
        );
        assert_eq!(
            classify_cursor_change(&ArmedCursor::Hidden, &ArmedCursor::Hidden),
            CursorChange::Unchanged
        );
        // Same image at a new spot, including partly off the top-left edge.
        assert_eq!(
            classify_cursor_change(&armed, &cursor_at(&id, commit, 101, 199, 24)),
            CursorChange::Moved((101, 199).into())
        );
        assert_eq!(
            classify_cursor_change(&armed, &cursor_at(&id, commit, -5, -7, 24)),
            CursorChange::Moved((-5, -7).into())
        );
        // A new commit (animated or hover cursor), a different surface, or a
        // new size needs a fresh cursor buffer.
        let mut next_commit = commit;
        next_commit.increment();
        assert_eq!(
            classify_cursor_change(&armed, &cursor_at(&id, next_commit, 101, 199, 24)),
            CursorChange::Changed
        );
        assert_eq!(
            classify_cursor_change(&armed, &cursor_at(&Id::new(), commit, 100, 200, 24)),
            CursorChange::Changed
        );
        assert_eq!(
            classify_cursor_change(&armed, &cursor_at(&id, commit, 100, 200, 32)),
            CursorChange::Changed
        );
        // Hiding or showing the cursor changes the plane's visibility.
        assert_eq!(
            classify_cursor_change(&armed, &ArmedCursor::Hidden),
            CursorChange::Changed
        );
        assert_eq!(
            classify_cursor_change(&ArmedCursor::Hidden, &armed),
            CursorChange::Changed
        );
    }

    #[test]
    fn cursor_plane_location_matches_smithay_for_normal_outputs_only() {
        let output = Size::from((2560, 1440));
        for location in [(0, 0), (1280, 720), (2550, 1430), (-12, -3)] {
            assert_eq!(
                cursor_plane_location(location.into(), Transform::Normal, output),
                Some(location.into())
            );
        }
        for transform in [
            Transform::_90,
            Transform::_180,
            Transform::_270,
            Transform::Flipped,
            Transform::Flipped90,
            Transform::Flipped180,
            Transform::Flipped270,
        ] {
            assert_eq!(
                cursor_plane_location((10, 10).into(), transform, output),
                None
            );
        }
    }

    #[test]
    fn cursor_plan_moves_only_enabled_position_changes_on_normal_outputs() {
        let output = Size::from((1920, 1080));
        let to = Point::from((40, 50));
        assert_eq!(
            plan_cursor(CursorChange::Unchanged, true, Transform::Normal, output),
            Ok(None)
        );
        assert_eq!(
            plan_cursor(CursorChange::Moved(to), true, Transform::Normal, output),
            Ok(Some(to))
        );
        // Switched off, or a rotated output: leave async mode as before.
        assert_eq!(
            plan_cursor(CursorChange::Moved(to), false, Transform::Normal, output),
            Err(AsyncExitReason::CursorMoved)
        );
        assert_eq!(
            plan_cursor(CursorChange::Moved(to), true, Transform::_90, output),
            Err(AsyncExitReason::CursorMoved)
        );
        // Image changes always need a synchronous frame.
        assert_eq!(
            plan_cursor(CursorChange::Changed, true, Transform::Normal, output),
            Err(AsyncExitReason::CursorImage)
        );
    }

    #[test]
    fn geometry_comparison_catches_format_modifier_size_crop_and_transform_changes() {
        let base = sample_geometry(Fourcc::Xrgb8888, Modifier::Linear, 2560, 1440);
        assert_eq!(
            base,
            sample_geometry(Fourcc::Xrgb8888, Modifier::Linear, 2560, 1440)
        );
        assert_ne!(
            base,
            sample_geometry(Fourcc::Argb8888, Modifier::Linear, 2560, 1440)
        );
        assert_ne!(
            base,
            sample_geometry(Fourcc::Xrgb8888, Modifier::Invalid, 2560, 1440)
        );
        assert_ne!(
            base,
            sample_geometry(Fourcc::Xrgb8888, Modifier::Linear, 1920, 1080)
        );

        let mut rotated = base.clone();
        rotated.transform = Transform::_90;
        assert_ne!(base, rotated);

        let mut cropped = base.clone();
        cropped.src_bits[0] = 1.0_f64.to_bits();
        assert_ne!(base, cropped);

        let mut moved = base.clone();
        moved.dst.loc.x = 1;
        assert_ne!(base, moved);
    }

    #[test]
    fn redraw_without_a_new_client_buffer_stays_armed() {
        use AsyncEligibility::{Eligible, FallbackToCompositor, SameBuffer};
        assert_eq!(armed_frame_plan(Eligible, false), ArmedFramePlan::Flip);
        assert_eq!(armed_frame_plan(Eligible, true), ArmedFramePlan::Flip);
        assert_eq!(armed_frame_plan(SameBuffer, false), ArmedFramePlan::Skip);
        // A quiet client may be starved of the arming buffer.
        assert_eq!(armed_frame_plan(SameBuffer, true), ArmedFramePlan::Exit);
        assert_eq!(
            armed_frame_plan(FallbackToCompositor, false),
            ArmedFramePlan::Exit
        );
    }

    #[test]
    fn async_flips_stop_while_the_crtc_state_differs_from_the_arming_frame() {
        assert!(crtc_state_unchanged(false, false, false));
        assert!(crtc_state_unchanged(false, true, true));
        // A modeset (mode or VRR) is pending.
        assert!(!crtc_state_unchanged(true, false, false));
        // VRR toggled without a modeset: Smithay reports nothing pending,
        // but only a `DrmCompositor` frame sends `VRR_ENABLED`.
        assert!(!crtc_state_unchanged(false, false, true));
        assert!(!crtc_state_unchanged(false, true, false));
    }
}
