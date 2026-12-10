//! Buffers a screencast stream allocates itself (`ALLOC_BUFFERS`): GBM
//! DMA-BUFs on the render GPU, which the compositor renders captures into
//! directly, or mapped memfds that receive a copied CPU readback.
//!
//! Lives on the stream's PipeWire thread only. Each stream opens its own
//! GBM device on the published render node so no GBM state is shared with
//! the compositor thread.

use std::{
    collections::HashMap,
    fs::OpenOptions,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr::NonNull,
};

use pipewire::{spa, sys::pw_buffer};
use smithay::backend::allocator::{
    dmabuf::{AsDmabuf, Dmabuf},
    gbm::{GbmBuffer, GbmBufferFlags, GbmDevice},
    Buffer, Fourcc, Modifier,
};

use super::{
    dmabuf_caps::DmabufExport, stream_cursor_meta::CursorMetas, stream_negotiation::Allocation,
    stream_pods,
};

/// DMA-BUF frames in a row the compositor may fail to render (a driver that
/// allocates a layout it cannot draw into) before the stream moves to
/// shared memory.
const MAX_DMABUF_FAILURES: u32 = 10;

/// The buffer type a negotiated format asks `add_buffer` for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Negotiated {
    MemFd,
    DmaBuf(Modifier),
}

pub(super) struct BufferPool {
    gbm: Option<GbmDevice<OwnedFd>>,
    /// Modifiers this stream offers; empty once DMA-BUF is off for it.
    modifiers: Vec<Modifier>,
    width: u32,
    height: u32,
    negotiated: Option<Negotiated>,
    /// The modifier offered back to the consumer, awaiting confirmation.
    pub(super) fixated: Option<Allocation>,
    fallback_logged: bool,
    dmabuf_failures: u32,
    /// Keyed by the fd of each buffer's first plane, the one PipeWire hands
    /// back in `process`.
    dmabufs: HashMap<i64, Dmabuf>,
    memfds: HashMap<i64, Memfd>,
    /// Cursor meta regions of the buffers that have one.
    cursor_metas: CursorMetas,
}

impl BufferPool {
    /// Opens a GBM device on the render node when DMA-BUF is available.
    /// Failure leaves the stream on shared memory.
    pub(super) fn new(export: Option<&DmabufExport>, width: u32, height: u32) -> Self {
        let gbm = export.and_then(|export| {
            let opened = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&export.render_node)
                .and_then(|file| GbmDevice::new(OwnedFd::from(file)));
            opened
                .map_err(|err| {
                    tracing::warn!(
                        %err,
                        node = %export.render_node.display(),
                        "Screencast cannot open the render node; offering shared memory only"
                    )
                })
                .ok()
        });
        let modifiers = match (&gbm, export) {
            (Some(_), Some(export)) => export.modifiers.clone(),
            _ => Vec::new(),
        };
        Self {
            gbm,
            modifiers,
            width,
            height,
            negotiated: None,
            fixated: None,
            fallback_logged: false,
            dmabuf_failures: 0,
            dmabufs: HashMap::new(),
            memfds: HashMap::new(),
            cursor_metas: CursorMetas::default(),
        }
    }

    pub(super) fn modifiers(&self) -> &[Modifier] {
        &self.modifiers
    }

    /// Moves the pool to a new frame size. Buffers of the old size stay until
    /// the consumer's new format replaces them; `add` makes the new ones.
    pub(super) fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.fixated = None;
    }

    pub(super) fn negotiate(&mut self, negotiated: Negotiated) {
        tracing::debug!(?negotiated, "Screencast buffer type negotiated");
        self.negotiated = Some(negotiated);
        self.dmabuf_failures = 0;
    }

    /// Records whether the compositor rendered a DMA-BUF frame. True once
    /// renders have failed `MAX_DMABUF_FAILURES` times in a row, when the
    /// stream should fall back to shared memory.
    pub(super) fn note_dmabuf_render(&mut self, rendered: bool) -> bool {
        if rendered {
            self.dmabuf_failures = 0;
            return false;
        }
        self.dmabuf_failures = self.dmabuf_failures.saturating_add(1);
        self.dmabuf_failures == MAX_DMABUF_FAILURES
    }

    /// Stops offering DMA-BUF on this stream. Logged once per stream.
    pub(super) fn disable_dmabuf(&mut self, reason: &str) {
        self.modifiers.clear();
        self.fixated = None;
        if !std::mem::replace(&mut self.fallback_logged, true) {
            tracing::warn!(
                reason,
                "Screencast DMA-BUF unavailable; using shared memory"
            );
        }
    }

    /// Allocates one buffer in any of `modifiers` to learn which modifier
    /// the allocator picks and how many planes it has.
    pub(super) fn test_allocation(&self, modifiers: &[Modifier]) -> Option<Allocation> {
        match self.allocate(modifiers) {
            Ok((dmabuf, modifier)) => Some(Allocation {
                modifier,
                planes: dmabuf.num_planes(),
            }),
            Err(err) => {
                tracing::debug!(%err, ?modifiers, "Screencast test allocation failed");
                None
            }
        }
    }

    fn allocate(&self, modifiers: &[Modifier]) -> io::Result<(Dmabuf, Modifier)> {
        let gbm = self
            .gbm
            .as_ref()
            .ok_or_else(|| io::Error::other("no GBM device"))?;
        let (width, height) = (self.width, self.height);
        let explicit: Vec<Modifier> = modifiers
            .iter()
            .copied()
            .filter(|&modifier| modifier != Modifier::Invalid)
            .collect();
        let implicit_allowed = modifiers.contains(&Modifier::Invalid);
        let explicit_bo = (!explicit.is_empty()).then(|| {
            gbm.create_buffer_object_with_modifiers2::<()>(
                width,
                height,
                Fourcc::Argb8888,
                explicit.into_iter(),
                GbmBufferFlags::RENDERING,
            )
        });
        let buffer = match explicit_bo {
            Some(Ok(bo)) => GbmBuffer::from_bo(bo, false),
            // The implicit modifier lets the driver pick a layout both
            // sides agree on without naming it.
            Some(Err(_)) | None if implicit_allowed => GbmBuffer::from_bo(
                gbm.create_buffer_object::<()>(
                    width,
                    height,
                    Fourcc::Argb8888,
                    GbmBufferFlags::RENDERING,
                )?,
                true,
            ),
            Some(Err(err)) => return Err(err),
            None => return Err(io::Error::other("no modifier to allocate")),
        };
        let modifier = buffer.format().modifier;
        let dmabuf = buffer.export().map_err(io::Error::other)?;
        Ok((dmabuf, modifier))
    }

    /// Fills a buffer PipeWire created for this stream.
    ///
    /// # Safety
    /// `buffer` must be the live `pw_buffer` of an `add_buffer` callback.
    pub(super) unsafe fn add(&mut self, buffer: *mut pw_buffer) -> Result<(), String> {
        // SAFETY: the caller passes the buffer PipeWire is adding; its
        // `spa_buffer` and `n_datas` data entries stay valid until the
        // matching `remove_buffer`.
        let datas = unsafe { buffer_datas(buffer) }.ok_or("buffer has no data planes")?;
        match self.negotiated.ok_or("no format negotiated")? {
            Negotiated::MemFd => {
                let (size, stride) = stream_pods::memfd_layout(self.width, self.height);
                let memfd = Memfd::new(size as usize).map_err(|err| err.to_string())?;
                let data = datas.first_mut().ok_or("buffer has no data planes")?;
                claim(data, spa::buffer::DataType::MemFd)?;
                data.fd = i64::from(memfd.fd.as_raw_fd());
                data.mapoffset = 0;
                data.maxsize = size as u32;
                // SAFETY: PipeWire points every data entry at its chunk.
                unsafe { set_chunk(data, 0, stride) };
                self.memfds.insert(data.fd, memfd);
                // SAFETY: `buffer` is the live buffer of this `add_buffer` call.
                unsafe { self.cursor_metas.record(data.fd, buffer) };
            }
            Negotiated::DmaBuf(modifier) => {
                let (dmabuf, _) = self.allocate(&[modifier]).map_err(|err| err.to_string())?;
                if dmabuf.num_planes() != datas.len() {
                    return Err(format!(
                        "buffer has {} data planes, the DMA-BUF {}",
                        datas.len(),
                        dmabuf.num_planes()
                    ));
                }
                let planes = dmabuf.handles().zip(dmabuf.offsets().zip(dmabuf.strides()));
                for (data, (fd, (offset, stride))) in datas.iter_mut().zip(planes) {
                    claim(data, spa::buffer::DataType::DmaBuf)?;
                    data.fd = i64::from(fd.as_raw_fd());
                    data.mapoffset = 0;
                    // Consumers ignore `maxsize` for DMA-BUF.
                    data.maxsize = stride.saturating_mul(self.height);
                    // SAFETY: PipeWire points every data entry at its chunk.
                    unsafe { set_chunk(data, offset, stride as i32) };
                }
                self.dmabufs.insert(datas[0].fd, dmabuf);
                // SAFETY: `buffer` is the live buffer of this `add_buffer` call.
                unsafe { self.cursor_metas.record(datas[0].fd, buffer) };
            }
        }
        Ok(())
    }

    /// Frees what `add` allocated for a buffer PipeWire is removing.
    ///
    /// # Safety
    /// `buffer` must be the live `pw_buffer` of a `remove_buffer` callback.
    pub(super) unsafe fn remove(&mut self, buffer: *mut pw_buffer) {
        // SAFETY: as in `add`; the buffer is still valid during removal.
        if let Some(data) = unsafe { buffer_datas(buffer) }.and_then(|datas| datas.first()) {
            self.dmabufs.remove(&data.fd);
            self.memfds.remove(&data.fd);
            self.cursor_metas.forget(data.fd);
        }
    }

    /// The DMA-BUF behind the buffer whose first plane is `fd`.
    pub(super) fn dmabuf(&self, fd: i64) -> Option<&Dmabuf> {
        self.dmabufs.get(&fd)
    }

    /// The cursor meta bytes of the buffer whose first plane is `fd`, when
    /// the consumer negotiated one.
    pub(super) fn cursor_meta_mut(&mut self, fd: i64) -> Option<&mut [u8]> {
        self.cursor_metas.get_mut(fd)
    }

    /// The length of the memfd buffer `fd`, in bytes.
    pub(super) fn memfd_len(&self, fd: i64) -> Option<usize> {
        self.memfds.get(&fd).map(|memfd| memfd.len)
    }

    /// The mapped memory behind the memfd buffer `fd`.
    pub(super) fn memfd_mut(&mut self, fd: i64) -> Option<&mut [u8]> {
        self.memfds.get_mut(&fd).map(Memfd::bytes_mut)
    }
}

/// The data entries of a PipeWire buffer.
///
/// # Safety
/// `buffer` must be null or a valid `pw_buffer` whose `spa_buffer` lists
/// `n_datas` valid entries for the returned lifetime.
unsafe fn buffer_datas<'a>(buffer: *mut pw_buffer) -> Option<&'a mut [spa::sys::spa_data]> {
    // SAFETY: guaranteed by the caller; null pointers are rejected first.
    unsafe {
        let spa_buffer = buffer.as_ref()?.buffer.as_mut()?;
        if spa_buffer.datas.is_null() || spa_buffer.n_datas == 0 {
            return None;
        }
        Some(std::slice::from_raw_parts_mut(
            spa_buffer.datas,
            spa_buffer.n_datas as usize,
        ))
    }
}

/// Picks `kind` from the data types PipeWire allows for this entry.
fn claim(data: &mut spa::sys::spa_data, kind: spa::buffer::DataType) -> Result<(), String> {
    if data.type_ & (1 << kind.as_raw()) == 0 {
        return Err(format!("buffer does not allow {kind:?}"));
    }
    data.type_ = kind.as_raw();
    data.flags = spa::sys::SPA_DATA_FLAG_READWRITE;
    Ok(())
}

/// Sets a data entry's chunk layout and marks it empty.
///
/// # Safety
/// `data.chunk` must be null or point at the entry's live chunk.
unsafe fn set_chunk(data: &mut spa::sys::spa_data, offset: u32, stride: i32) {
    // SAFETY: guaranteed by the caller.
    if let Some(chunk) = unsafe { data.chunk.as_mut() } {
        chunk.offset = offset;
        chunk.stride = stride;
        chunk.size = 0;
    }
}

/// A sealed memfd mapped read-write for the stream's lifetime.
struct Memfd {
    fd: OwnedFd,
    map: NonNull<u8>,
    len: usize,
}

impl Memfd {
    fn new(len: usize) -> io::Result<Self> {
        if len == 0 {
            return Err(io::Error::other("empty memfd buffer"));
        }
        // SAFETY: a valid C string and constant flags; the result is checked.
        let raw = unsafe {
            libc::memfd_create(
                c"tidewm-screencast".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `memfd_create` returned a new descriptor nobody else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let length = libc::off_t::try_from(len).map_err(io::Error::other)?;
        // SAFETY: plain syscalls on the descriptor owned above.
        unsafe {
            if libc::ftruncate(fd.as_raw_fd(), length) < 0 {
                return Err(io::Error::last_os_error());
            }
            // The consumer maps the same file; sealing its size keeps a
            // mapping from ever reaching past the end.
            let seals = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
            if libc::fcntl(fd.as_raw_fd(), libc::F_ADD_SEALS, seals) < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        // SAFETY: maps `len` bytes of a file just sized to `len`; checked
        // against MAP_FAILED and unmapped in `Drop`.
        let map = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let map = NonNull::new(map.cast()).ok_or_else(io::Error::last_os_error)?;
        Ok(Self { fd, map, len })
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: the mapping is `len` bytes, lives until `Drop`, and this
        // process writes it only through this exclusive borrow.
        unsafe { std::slice::from_raw_parts_mut(self.map.as_ptr(), self.len) }
    }
}

impl Drop for Memfd {
    fn drop(&mut self) {
        // SAFETY: unmaps exactly the mapping created in `new`.
        unsafe {
            libc::munmap(self.map.as_ptr().cast(), self.len);
        }
    }
}

#[cfg(test)]
#[path = "stream_buffers_tests.rs"]
mod tests;
