//! What a screencast may offer as DMA-BUF: the render node of the GPU that
//! renders captures and the modifiers it can render ARGB8888 into.
//!
//! The backend publishes this once its renderer exists; streams start on
//! DBus worker threads that cannot reach the renderer, so it crosses the
//! thread boundary here, like the configured frame cap. A stream reads it
//! once when it starts.

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, PoisonError,
    },
};

use smithay::backend::{
    allocator::{format::FormatSet, Fourcc, Modifier},
    egl::EGLDevice,
    renderer::gles::GlesRenderer,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct DmabufExport {
    /// Where a stream opens its own GBM device for the same GPU.
    pub(super) render_node: PathBuf,
    /// Modifiers the renderer can draw ARGB8888 into, in its order.
    pub(super) modifiers: Vec<Modifier>,
}

static EXPORT: Mutex<Option<Arc<DmabufExport>>> = Mutex::new(None);

/// Set while a `block_capture` layer rule exists. Output captures then need
/// the CPU readback that blacks those layers out, so new streams offer
/// shared memory only.
static CAPTURE_EXCLUSIONS: AtomicBool = AtomicBool::new(false);

/// Controlled by `screencast { dmabuf }`. When false, new streams offer
/// shared memory (MemFd) only.
static DMABUF_ENABLED: AtomicBool = AtomicBool::new(true);

/// Publishes the renderer that draws captures. Streams started from now on
/// offer DMA-BUF in its render formats; without a render node they offer
/// shared memory only.
pub(crate) fn publish_renderer(renderer: &GlesRenderer) {
    let context = renderer.egl_context();
    let node = EGLDevice::device_for_display(context.display())
        .ok()
        .and_then(|device| device.try_get_render_node().ok().flatten())
        .and_then(|node| node.dev_path());
    let export = node.map(|render_node| DmabufExport {
        render_node,
        modifiers: argb_modifiers(context.dmabuf_render_formats()),
    });
    match &export {
        Some(export) if !export.modifiers.is_empty() => tracing::debug!(
            node = %export.render_node.display(),
            modifiers = export.modifiers.len(),
            "Screencasts can offer DMA-BUF"
        ),
        _ => tracing::info!("Screencasts offer shared memory only: no DMA-BUF render target"),
    }
    *EXPORT.lock().unwrap_or_else(PoisonError::into_inner) = export
        .filter(|export| !export.modifiers.is_empty())
        .map(Arc::new);
}

/// Records whether any layer rule blocks capture.
pub(crate) fn set_capture_exclusions(present: bool) {
    CAPTURE_EXCLUSIONS.store(present, Ordering::Relaxed);
}

/// Records whether new streams may offer DMA-BUF buffers.
pub(crate) fn set_dmabuf_enabled(enabled: bool) {
    DMABUF_ENABLED.store(enabled, Ordering::Relaxed);
}

/// What a stream starting now may offer, `None` for shared memory only.
pub(super) fn current(window: bool) -> Option<Arc<DmabufExport>> {
    let enabled = DMABUF_ENABLED.load(Ordering::Relaxed);
    let exclusions = CAPTURE_EXCLUSIONS.load(Ordering::Relaxed);
    let export = EXPORT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    offer(export, enabled, exclusions, window)
}

/// [`current`] for a stream of `source`. A region needs the CPU readback
/// that crops it, so it always gets shared memory.
pub(super) fn for_source(source: &super::ScreencastSource) -> Option<Arc<DmabufExport>> {
    match source {
        super::ScreencastSource::Output(_) => current(false),
        super::ScreencastSource::Window(_) => current(true),
        super::ScreencastSource::Region { .. } => None,
    }
}

fn offer(
    export: Option<Arc<DmabufExport>>,
    enabled: bool,
    exclusions: bool,
    window: bool,
) -> Option<Arc<DmabufExport>> {
    if !enabled {
        return None;
    }
    if !window && exclusions {
        return None;
    }
    export
}

/// The ARGB8888 modifiers of a render format set, in its order.
fn argb_modifiers(formats: &FormatSet) -> Vec<Modifier> {
    formats
        .iter()
        .filter(|format| format.code == Fourcc::Argb8888)
        .map(|format| format.modifier)
        .collect()
}

#[cfg(test)]
#[path = "dmabuf_caps_tests.rs"]
mod tests;
