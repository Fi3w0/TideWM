use super::{CursorIcon, Theme, FALLBACK_SIZE};

impl Theme {
    /// Largest possible extent from the hotspot, in logical coordinates.
    /// The unscaled frame sizes bound all integer asset scales.
    pub(crate) fn motion_margin(&self, icon: CursorIcon) -> Option<f64> {
        let frames = self
            .cache
            .get(icon.name())?
            .as_ref()
            .or_else(|| self.cache.get(CursorIcon::Default.name())?.as_ref())?;
        let extent = frames
            .iter()
            .map(|frame| {
                frame
                    .width
                    .max(frame.height)
                    .max(frame.xhot)
                    .max(frame.yhot)
            })
            .max()
            .unwrap_or(0);
        Some(f64::from(extent).max(f64::from(FALLBACK_SIZE)))
    }
}
