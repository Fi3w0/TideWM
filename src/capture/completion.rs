//! How a drained capture reports completion to its consumer.

use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_buffer::WlBuffer,
    wayland::image_copy_capture::{CaptureFailureReason, Frame},
};
use wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1;

/// How a drained capture reports completion to its client. Everything up to
/// this point (render, readback, SHM write) is protocol-independent.
pub enum CaptureCompletion {
    /// ext-image-copy-capture-v1: buffer is attached to the frame itself.
    Ext(Frame),
    /// wlr-screencopy-unstable-v1: buffer arrives with the `copy` request;
    /// `report_damage` asks for the v2 full-damage event before `ready`.
    Wlr {
        frame: ZwlrScreencopyFrameV1,
        buffer: WlBuffer,
        report_damage: bool,
    },
    /// hyprland-toplevel-export-v1: one window into an SHM buffer that
    /// arrives with `copy`; `report_damage` unless the client set
    /// `ignore_damage`.
    HyprlandToplevel {
        frame: crate::protocols::hyprland_toplevel_export::server::hyprland_toplevel_export_frame_v1::HyprlandToplevelExportFrameV1,
        buffer: WlBuffer,
        report_damage: bool,
    },
    /// wlr-screencopy targeting a client-owned DMA-BUF. The compositor
    /// renders straight into this buffer and never maps/copies it through
    /// CPU memory.
    WlrDmabuf {
        frame: ZwlrScreencopyFrameV1,
        dmabuf: smithay::backend::allocator::dmabuf::Dmabuf,
        report_damage: bool,
    },
    /// PipeWire-owned DMA-BUF rendered in place. Completion is signalled
    /// only after the GL fence, before PipeWire requeues the buffer.
    #[cfg(feature = "screencast")]
    PipewireDmabuf {
        dmabuf: smithay::backend::allocator::dmabuf::Dmabuf,
        done: std::sync::mpsc::SyncSender<crate::screencast::DmabufOutcome>,
    },
    /// PipeWire monitor stream: the target is compositor-owned memory, not
    /// an untrusted Wayland buffer, but it intentionally shares the entire
    /// render/readback/privacy-exclusion path above the final copy.
    #[cfg(feature = "screencast")]
    Screencast(Vec<crate::screencast::FrameTarget>),
    /// `pick-color`: a one-pixel region of a full output render, read back
    /// on its own and answered over IPC. Shares the composition, lock and
    /// `block_capture` handling of every other output capture.
    ColorPick(crate::color_pick::ColorSample),
    /// Monitor mirroring: the frame is kept as the picture of `target`
    /// instead of being read back. See `state::output_heads::mirror`.
    Mirror { target: Output },
}

impl CaptureCompletion {
    pub(super) fn fail(self, reason: CaptureFailureReason) {
        match self {
            Self::Ext(frame) => frame.fail(reason),
            Self::Wlr { frame, .. } => frame.failed(),
            Self::HyprlandToplevel { frame, .. } => frame.failed(),
            Self::WlrDmabuf { frame, .. } => frame.failed(),
            #[cfg(feature = "screencast")]
            Self::PipewireDmabuf { done, .. } => {
                let _ = done.send(crate::screencast::DmabufOutcome::Failed);
            }
            #[cfg(feature = "screencast")]
            Self::Screencast(targets) => {
                for target in targets {
                    target.complete(None);
                }
            }
            Self::ColorPick(sample) => sample.fail(),
            // The target keeps showing the previous frame.
            Self::Mirror { .. } => {}
        }
    }

    pub(super) fn output_unavailable(self) {
        match self {
            Self::Ext(frame) => frame.fail(CaptureFailureReason::Unknown),
            Self::Wlr { frame, .. } => frame.failed(),
            Self::HyprlandToplevel { frame, .. } => frame.failed(),
            Self::WlrDmabuf { frame, .. } => frame.failed(),
            #[cfg(feature = "screencast")]
            Self::PipewireDmabuf { done, .. } => {
                let _ = done.send(crate::screencast::DmabufOutcome::Failed);
            }
            #[cfg(feature = "screencast")]
            Self::Screencast(targets) => {
                for target in targets {
                    target.close();
                }
            }
            Self::ColorPick(sample) => sample.output_unavailable(),
            Self::Mirror { .. } => {}
        }
    }
}
