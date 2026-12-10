//! How many retained close snapshots to evict to admit a new one.

/// Number of oldest retained snapshots to evict before admitting `incoming`.
/// `None` means the incoming snapshot cannot fit even by itself.
pub(crate) fn close_snapshot_evictions(
    retained_pixels: &[u64],
    incoming: u64,
    max_count: usize,
    pixel_budget: u64,
) -> Option<usize> {
    if max_count == 0 || pixel_budget == 0 || incoming > pixel_budget {
        return None;
    }
    let mut pixels = retained_pixels
        .iter()
        .fold(0_u64, |total, pixels| total.saturating_add(*pixels));
    let mut evictions = 0;
    while retained_pixels.len() - evictions >= max_count
        || pixels.saturating_add(incoming) > pixel_budget
    {
        pixels = pixels.saturating_sub(retained_pixels[evictions]);
        evictions += 1;
    }
    Some(evictions)
}

#[cfg(test)]
mod tests {
    use super::close_snapshot_evictions;

    #[test]
    fn close_snapshot_budget_evicts_oldest_by_count_and_live_output_area() {
        assert_eq!(close_snapshot_evictions(&[30, 30, 30], 20, 3, 100), Some(1));
        assert_eq!(close_snapshot_evictions(&[60, 30], 40, 8, 100), Some(1));
        assert_eq!(close_snapshot_evictions(&[10], 101, 8, 100), None);
        assert_eq!(close_snapshot_evictions(&[], 1, 0, 100), None);
    }
}
