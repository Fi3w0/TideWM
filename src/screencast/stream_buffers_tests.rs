use super::*;

/// A `pw_buffer` with one data entry as PipeWire hands it to
/// `add_buffer` under `ALLOC_BUFFERS`: types as a mask, no fd yet.
struct FakeBuffer {
    chunk: Box<spa::sys::spa_chunk>,
    data: Box<spa::sys::spa_data>,
    _spa: Box<spa::sys::spa_buffer>,
    pw: Box<pw_buffer>,
}

impl FakeBuffer {
    fn new(type_mask: u32) -> Self {
        // SAFETY: plain C structs for which all-zero is a valid value.
        let mut chunk: Box<spa::sys::spa_chunk> = Box::new(unsafe { std::mem::zeroed() });
        let mut data: Box<spa::sys::spa_data> = Box::new(unsafe { std::mem::zeroed() });
        data.type_ = type_mask;
        data.fd = -1;
        data.chunk = &mut *chunk;
        let mut spa: Box<spa::sys::spa_buffer> = Box::new(unsafe { std::mem::zeroed() });
        spa.n_datas = 1;
        spa.datas = &mut *data;
        let mut pw: Box<pw_buffer> = Box::new(unsafe { std::mem::zeroed() });
        pw.buffer = &mut *spa;
        Self {
            chunk,
            data,
            _spa: spa,
            pw,
        }
    }

    fn raw(&mut self) -> *mut pw_buffer {
        &mut *self.pw
    }
}

fn memfd_mask() -> u32 {
    1 << spa::buffer::DataType::MemFd.as_raw()
}

#[test]
fn memfd_buffers_are_mapped_and_released_with_their_pw_buffer() {
    let mut pool = BufferPool::new(None, 4, 2);
    assert!(pool.modifiers().is_empty());
    pool.negotiate(Negotiated::MemFd);
    let mut buffer = FakeBuffer::new(memfd_mask() | (1 << spa::buffer::DataType::DmaBuf.as_raw()));
    // SAFETY: `buffer` is a complete fake `pw_buffer` that outlives the call.
    unsafe { pool.add(buffer.raw()) }.expect("memfd buffer");
    assert_eq!(buffer.data.type_, spa::buffer::DataType::MemFd.as_raw());
    assert_eq!(buffer.data.maxsize, 32);
    assert_eq!(buffer.chunk.stride, 16);
    assert_eq!(buffer.chunk.size, 0);
    let fd = buffer.data.fd;
    assert!(fd >= 0);
    let bytes = pool.memfd_mut(fd).expect("mapped");
    assert_eq!(bytes.len(), 32);
    bytes.fill(0x7f);
    assert!(pool.dmabuf(fd).is_none());

    // SAFETY: as above.
    unsafe { pool.remove(buffer.raw()) };
    assert!(pool.memfd_mut(fd).is_none());
}

#[test]
fn buffers_are_refused_before_negotiation_or_without_an_allowed_type() {
    let mut pool = BufferPool::new(None, 4, 2);
    let mut buffer = FakeBuffer::new(memfd_mask());
    // SAFETY: a complete fake `pw_buffer`.
    assert!(unsafe { pool.add(buffer.raw()) }.is_err());

    pool.negotiate(Negotiated::MemFd);
    let mut dmabuf_only = FakeBuffer::new(1 << spa::buffer::DataType::DmaBuf.as_raw());
    // SAFETY: a complete fake `pw_buffer`.
    assert!(unsafe { pool.add(dmabuf_only.raw()) }.is_err());
    assert_eq!(dmabuf_only.data.fd, -1);

    // SAFETY: a null buffer is rejected without being read.
    assert!(unsafe { pool.add(std::ptr::null_mut()) }.is_err());
}

#[test]
fn dmabuf_without_a_gbm_device_fails_softly() {
    let mut pool = BufferPool::new(None, 4, 2);
    assert_eq!(pool.test_allocation(&[Modifier::Linear]), None);
    pool.negotiate(Negotiated::DmaBuf(Modifier::Linear));
    let mut buffer = FakeBuffer::new(1 << spa::buffer::DataType::DmaBuf.as_raw());
    // SAFETY: a complete fake `pw_buffer`.
    assert!(unsafe { pool.add(buffer.raw()) }.is_err());
    pool.disable_dmabuf("test");
    assert!(pool.modifiers().is_empty());
    assert_eq!(pool.fixated, None);
}

#[test]
fn an_unopenable_render_node_offers_shared_memory_only() {
    let export = DmabufExport {
        render_node: "/nonexistent/tidewm-render-node".into(),
        modifiers: vec![Modifier::Linear],
    };
    let pool = BufferPool::new(Some(&export), 4, 2);
    assert!(pool.modifiers().is_empty());
}

#[test]
fn repeated_dmabuf_render_failures_ask_for_shared_memory_once() {
    let mut pool = BufferPool::new(None, 4, 2);
    for _ in 1..MAX_DMABUF_FAILURES {
        assert!(!pool.note_dmabuf_render(false));
    }
    // A success resets the run.
    assert!(!pool.note_dmabuf_render(true));
    for _ in 1..MAX_DMABUF_FAILURES {
        assert!(!pool.note_dmabuf_render(false));
    }
    assert!(pool.note_dmabuf_render(false));
    assert!(!pool.note_dmabuf_render(false));
}
