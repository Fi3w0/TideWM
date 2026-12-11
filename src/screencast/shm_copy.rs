//! Copies a captured frame into a memfd stream buffer.

use super::ScreencastFrame;

/// Publish only a complete captured frame. A requested capture is asynchronous;
/// until it arrives, a zero-sized chunk tells the consumer no image is ready.
/// Validate every row before writing so malformed/truncated frames cannot
/// publish partly initialized video, while valid black images remain valid.
pub(super) fn copy_shm_frame(
    frame: Option<&ScreencastFrame>,
    width: u32,
    height: u32,
    destination: &mut [u8],
) -> usize {
    let Some(frame) = frame else {
        return 0;
    };
    if width == 0 || height == 0 || frame.width != width || frame.height != height {
        return 0;
    }
    let Some(row_bytes) = (width as usize).checked_mul(4) else {
        return 0;
    };
    let stride = frame.stride as usize;
    let Some(total_bytes) = row_bytes.checked_mul(height as usize) else {
        return 0;
    };
    let Some(source_bytes) = (height as usize - 1)
        .checked_mul(stride)
        .and_then(|offset| offset.checked_add(row_bytes))
    else {
        return 0;
    };
    if stride < row_bytes || source_bytes > frame.pixels.len() || total_bytes > destination.len() {
        return 0;
    }
    for row in 0..height as usize {
        let source = row * stride;
        let target = row * row_bytes;
        destination[target..target + row_bytes]
            .copy_from_slice(&frame.pixels[source..source + row_bytes]);
    }
    total_bytes
}

#[cfg(test)]
#[path = "shm_copy_tests.rs"]
mod tests;
