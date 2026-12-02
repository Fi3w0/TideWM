//! Ordered scrolling geometry. Output/workspace membership stays in Layouts;
//! only viewport offsets, column widths and column stacking belong to this
//! policy.
//!
//! Columns are derived from the workspace's window order: a window marked
//! `stacked` joins the column of the window before it, so a column is a
//! contiguous run whose first window (its head) carries the column width.
//! Classic ignores this metadata, which keeps engine switches lossless.
use std::collections::{HashMap, HashSet};

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WorkspaceMode {
    #[default]
    Separate,
    Sections,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

/// How a Scroll column's windows share the vertical axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StackMode {
    /// Divide the column height between the windows; the column always fits.
    #[default]
    Fit,
    /// Give every window `stack_height` of the column area; the column may
    /// extend past the viewport and the stack camera scrolls it.
    Scroll,
    /// Divide while the share stays at least `stack_min_height`; below that,
    /// keep the minimum and scroll the stack instead.
    Hybrid,
}

/// When revealing a column centers it (niri's `center-focused-column`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CenterMode {
    /// Move only as far as needed.
    #[default]
    Never,
    /// Always center the revealed column.
    Always,
    /// Center only when the column is not already fully visible.
    OnOverflow,
}

/// Most preset widths a config can list.
pub const MAX_PRESET_WIDTHS: usize = 16;

/// Ascending column widths for `switch-preset-width`, stored inline so the
/// config stays `Copy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetWidths {
    values: [f64; MAX_PRESET_WIDTHS],
    len: usize,
}
impl PresetWidths {
    /// Sorted, deduplicated widths; `None` when empty or too many.
    pub fn new(widths: &[f64]) -> Option<Self> {
        let mut sorted = widths.to_vec();
        sorted.sort_by(f64::total_cmp);
        sorted.dedup();
        if sorted.is_empty() || sorted.len() > MAX_PRESET_WIDTHS {
            return None;
        }
        let mut values = [0.0; MAX_PRESET_WIDTHS];
        values[..sorted.len()].copy_from_slice(&sorted);
        Some(Self {
            values,
            len: sorted.len(),
        })
    }
    pub fn as_slice(&self) -> &[f64] {
        &self.values[..self.len]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ScrollConfig {
    pub workspaces: WorkspaceMode,
    pub orientation: Orientation,
    pub tile_proportion: f64,
    pub center_focused: CenterMode,
    /// Center a workspace's only column regardless of `center_focused`.
    pub always_center_single: bool,
    /// Widths `switch-preset-width` cycles through.
    pub preset_widths: PresetWidths,
    /// Shares of the column `switch-preset-height` cycles through.
    pub preset_heights: PresetWidths,
    pub gesture_distance: f64,
    /// Flip the touchpad swipe direction that pans the strip.
    pub gesture_invert: bool,
    /// Whether floating windows follow the camera or stay on the strip.
    pub float_anchor: FloatAnchor,
    /// With `float_anchor = strip`, move a floater the strip can no longer
    /// scroll to (its columns closed) back onto the screen.
    pub float_rescue: bool,
    /// How a column's windows share the vertical axis: fit, scroll, or a
    /// hybrid that fits until a minimum readable height then scrolls.
    pub stack: StackMode,
    /// Share of the column area a window takes in `scroll` mode.
    pub stack_height: f64,
    /// Minimum share a window keeps in `hybrid` before the stack scrolls.
    pub stack_min_height: f64,
    /// Animate `workspace-up`/`workspace-down` as a vertical camera slide
    /// across the workspace stack. Columns keep their horizontal strip; the
    /// outgoing workspace stays visible as a live preview while the incoming
    /// one slides in. Only meaningful with `workspaces = separate`.
    pub workspace_scroll: bool,
    /// Vertical workspace-slide duration, milliseconds.
    pub workspace_scroll_duration_ms: u32,
    /// Paged strip: every column is one page (as wide as any column, so
    /// `tile_proportion` and centering still apply) holding up to
    /// `PAGE_WINDOWS` windows side by side along the strip, and the view
    /// always shows whole pages.
    pub pages: bool,
}

/// Most windows one page holds with `scroll.pages`.
pub const PAGE_WINDOWS: usize = 2;
/// Smallest share of a page one of its windows can be resized to.
pub const PAGE_MIN_SHARE: f64 = 0.2;

/// A column width or window height change: `50%`, `+10%`, `-10%`,
/// `800` or `+40` (logical pixels). Percentages are kept in hundredths so
/// the action stays `Eq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeChange {
    Percent { hundredths: i32, relative: bool },
    Pixels { pixels: i32, relative: bool },
}
impl SizeChange {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let relative = text.starts_with(['+', '-']);
        if let Some(number) = text.strip_suffix('%') {
            let value = number
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())?;
            if !relative && value <= 0.0 {
                return None;
            }
            let hundredths = (value * 100.0).round();
            (hundredths.abs() <= 100_000.0).then_some(Self::Percent {
                hundredths: hundredths as i32,
                relative,
            })
        } else {
            let pixels = text.parse::<i32>().ok()?;
            (relative || pixels > 0).then_some(Self::Pixels { pixels, relative })
        }
    }

    /// The new share of `viewport` (logical pixels) starting from
    /// `current`, bounded like every other column width.
    pub fn apply(self, current: f64, viewport: f64) -> f64 {
        let viewport = viewport.max(1.0);
        let next = match self {
            Self::Percent {
                hundredths,
                relative,
            } => {
                let share = f64::from(hundredths) / 10_000.0;
                if relative {
                    current + share
                } else {
                    share
                }
            }
            Self::Pixels { pixels, relative } => {
                let share = f64::from(pixels) / viewport;
                if relative {
                    current + share
                } else {
                    share
                }
            }
        };
        next.clamp(0.1, 1.0)
    }
}

/// What a floating window is fixed to while the strip scrolls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FloatAnchor {
    /// Floating windows stay put on screen; the strip slides under them.
    #[default]
    Screen,
    /// Floating windows keep their place on the strip and scroll with it.
    Strip,
}
impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            workspaces: WorkspaceMode::Separate,
            orientation: Orientation::Horizontal,
            tile_proportion: 0.5,
            center_focused: CenterMode::Never,
            always_center_single: false,
            preset_widths: PresetWidths::new(&[1.0 / 3.0, 0.5, 2.0 / 3.0])
                .expect("default presets are valid"),
            preset_heights: PresetWidths::new(&[1.0 / 3.0, 0.5, 2.0 / 3.0])
                .expect("default presets are valid"),
            gesture_distance: 1200.0,
            gesture_invert: false,
            float_anchor: FloatAnchor::Screen,
            float_rescue: true,
            stack: StackMode::Hybrid,
            stack_height: 0.5,
            stack_min_height: 0.33,
            workspace_scroll: true,
            workspace_scroll_duration_ms: 220,
            pages: false,
        }
    }
}

/// The preset after `current` (the first one wider by more than a pixel's
/// worth), wrapping to the narrowest.
pub fn next_preset(presets: &[f64], current: f64) -> Option<f64> {
    presets
        .iter()
        .copied()
        .find(|preset| *preset > current + 1e-3)
        .or_else(|| presets.first().copied())
}

/// `next_preset` backwards: the last preset narrower than `current`,
/// wrapping to the widest.
pub fn previous_preset(presets: &[f64], current: f64) -> Option<f64> {
    presets
        .iter()
        .rev()
        .copied()
        .find(|preset| *preset < current - 1e-3)
        .or_else(|| presets.last().copied())
}

#[derive(Default)]
pub struct ScrollState {
    pub config: Option<ScrollConfig>,
    /// Per-retile snapshot of full-output extents; FullscreenEntry remains authoritative.
    pub fullscreen_extents: HashMap<WlSurface, f64>,
    offsets: HashMap<(String, u32), f64>,
    proportions: HashMap<WlSurface, f64>,
    /// Windows that continue the column of the window before them.
    stacked: HashSet<WlSurface>,
    /// Relative height (or width, for vertical strips) inside a column.
    weights: HashMap<WlSurface, f64>,
    /// Width a maximized column returns to, keyed by its head.
    restore_widths: HashMap<WlSurface, f64>,
    /// Strips an explicit `center-column` left with end margins.
    margins: HashSet<(String, u32)>,
    /// Offset, in whole pixels, floating windows were last placed against.
    float_offsets: HashMap<(String, u32), i32>,
    /// Vertical stack camera, keyed by the column head. Only used when
    /// `scroll.stack` is not `Fit`.
    stack_offsets: HashMap<WlSurface, f64>,
    /// A window about to be revealed for the first time after mapping.
    pending_open: Option<WlSurface>,
    /// The window that last opened as a column, with its strip's view before
    /// and after that first reveal. Leaving the strip while the view is still
    /// the one the open produced puts the earlier view back.
    opened: Option<OpenedColumn>,
}

struct OpenedColumn {
    surface: WlSurface,
    strip: (String, u32),
    before: f64,
    after: f64,
}

impl ScrollState {
    /// The next reveal of `surface` is its first as a new window.
    pub(crate) fn expect_open(&mut self, surface: &WlSurface) {
        self.pending_open = Some(surface.clone());
    }

    /// Records a first reveal; revealing any other window ends the episode.
    pub(crate) fn note_reveal(
        &mut self,
        surface: &WlSurface,
        output: &str,
        workspace: u32,
        before: f64,
        after: f64,
    ) {
        if self.pending_open.as_ref() == Some(surface) {
            self.pending_open = None;
            self.opened = Some(OpenedColumn {
                surface: surface.clone(),
                strip: (output.to_string(), workspace),
                before,
                after,
            });
        } else if self
            .opened
            .as_ref()
            .is_some_and(|opened| opened.surface != *surface)
        {
            self.opened = None;
        }
    }

    fn forget_opened_strip(&mut self, output: &str, workspace: u32) {
        self.opened
            .take_if(|opened| opened.strip.0 == output && opened.strip.1 == workspace);
    }

    pub(crate) fn forget_strip(&mut self, output: &str, workspace: u32) {
        self.forget_opened_strip(output, workspace);
        let key = (output.to_string(), workspace);
        self.offsets.remove(&key);
        self.float_offsets.remove(&key);
        self.margins.remove(&key);
    }

    /// Move one independent strip's remembered view. Sectioned workspaces
    /// share an output-wide key and are handled by their caller instead.
    pub(crate) fn move_strip(&mut self, from: &str, workspace: u32, to: &str, target: u32) {
        self.forget_opened_strip(from, workspace);
        self.forget_opened_strip(to, target);
        let source = (from.to_string(), workspace);
        let destination = (to.to_string(), target);
        let offset = self.offsets.remove(&source);
        let float_offset = self.float_offsets.remove(&source);
        let margins = self.margins.remove(&source);
        self.offsets.remove(&destination);
        self.float_offsets.remove(&destination);
        self.margins.remove(&destination);
        if let Some(offset) = offset {
            self.offsets.insert(destination.clone(), offset);
        }
        if let Some(offset) = float_offset {
            self.float_offsets.insert(destination.clone(), offset);
        }
        if margins {
            self.margins.insert(destination);
        }
    }

    /// Records `offset` as the one floating windows now sit against and
    /// returns how far they must move, or `None` the first time a strip is
    /// seen. Whole pixels so repeated small pans cannot drift.
    pub fn float_shift(&mut self, output: &str, workspace: u32, offset: f64) -> Option<i32> {
        let offset = offset
            .round()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
        let previous = self
            .float_offsets
            .insert((output.to_string(), workspace), offset)?;
        Some(previous.saturating_sub(offset)).filter(|shift| *shift != 0)
    }

    pub fn offset(&self, output: &str, workspace: u32) -> f64 {
        self.offsets
            .get(&(output.to_owned(), workspace))
            .copied()
            .unwrap_or(0.0)
    }
    /// Whether a non-zero view offset is remembered for this strip.
    pub fn has_offset(&self, output: &str, workspace: u32) -> bool {
        self.offsets.contains_key(&(output.to_owned(), workspace))
    }
    pub fn set_offset(&mut self, output: &str, workspace: u32, value: f64) {
        if value.is_finite() {
            let key = (output.to_owned(), workspace);
            if value == 0.0 {
                self.offsets.remove(&key);
            } else {
                self.offsets.insert(key, value);
            }
        }
    }
    pub fn has_margins(&self, output: &str, workspace: u32) -> bool {
        self.margins.contains(&(output.to_owned(), workspace))
    }
    pub fn set_margins(&mut self, output: &str, workspace: u32, on: bool) {
        if on {
            self.margins.insert((output.to_owned(), workspace));
        } else {
            self.margins.remove(&(output.to_owned(), workspace));
        }
    }
    pub fn proportion(&self, surface: &WlSurface) -> f64 {
        self.proportions
            .get(surface)
            .copied()
            .unwrap_or_else(|| self.config.unwrap_or_default().tile_proportion)
    }
    pub fn resize(&mut self, surface: WlSurface, proportion: f64) {
        if proportion.is_finite() {
            self.proportions.insert(surface, proportion.clamp(0.1, 1.0));
        }
    }
    pub fn has_proportion(&self, surface: &WlSurface) -> bool {
        self.proportions.contains_key(surface)
    }
    pub fn clear_proportion(&mut self, surface: &WlSurface) {
        self.proportions.remove(surface);
    }
    pub fn stack_offset(&self, head: &WlSurface) -> f64 {
        self.stack_offsets.get(head).copied().unwrap_or(0.0)
    }
    pub fn set_stack_offset(&mut self, head: &WlSurface, value: f64) {
        if !value.is_finite() {
            return;
        }
        if value.abs() < 0.001 {
            self.stack_offsets.remove(head);
        } else {
            self.stack_offsets.insert(head.clone(), value.max(0.0));
        }
    }
    pub fn clear_stack_offset(&mut self, head: &WlSurface) {
        self.stack_offsets.remove(head);
    }
    pub fn transfer_stack_offset(&mut self, old: &WlSurface, new: &WlSurface) {
        if let Some(offset) = self.stack_offsets.remove(old) {
            self.stack_offsets.insert(new.clone(), offset);
        }
    }
    pub fn is_stacked(&self, surface: &WlSurface) -> bool {
        self.stacked.contains(surface)
    }
    pub fn set_stacked(&mut self, surface: &WlSurface, stacked: bool) {
        if stacked {
            self.stacked.insert(surface.clone());
        } else {
            self.stacked.remove(surface);
        }
    }
    pub fn weight(&self, surface: &WlSurface) -> f64 {
        self.weights.get(surface).copied().unwrap_or(1.0)
    }
    pub fn set_weight(&mut self, surface: &WlSurface, weight: f64) {
        if weight.is_finite() {
            let weight = weight.clamp(0.1, 10.0);
            if (weight - 1.0).abs() < f64::EPSILON {
                self.weights.remove(surface);
            } else {
                self.weights.insert(surface.clone(), weight);
            }
        }
    }
    pub fn replace_slot(&mut self, old: &WlSurface, new: WlSurface) {
        if let Some(proportion) = self.proportions.get(old).copied() {
            self.proportions.insert(new.clone(), proportion);
        } else {
            self.proportions.remove(&new);
        }
        let stacked = self.stacked.contains(old);
        self.set_stacked(&new, stacked);
        let weight = self.weight(old);
        self.weights.remove(&new);
        self.set_weight(&new, weight);
        self.transfer_stack_offset(old, &new);
    }
    /// Two windows trade places: each takes the other's column slot
    /// (stacking, width, row share).
    pub fn swap_slots(&mut self, a: &WlSurface, b: &WlSurface) {
        let (stacked_a, stacked_b) = (self.is_stacked(a), self.is_stacked(b));
        self.set_stacked(a, stacked_b);
        self.set_stacked(b, stacked_a);
        let (width_a, width_b) = (self.proportions.remove(a), self.proportions.remove(b));
        if let Some(width) = width_b {
            self.proportions.insert(a.clone(), width);
        }
        if let Some(width) = width_a {
            self.proportions.insert(b.clone(), width);
        }
        let (weight_a, weight_b) = (self.weight(a), self.weight(b));
        self.weights.remove(a);
        self.weights.remove(b);
        self.set_weight(a, weight_b);
        self.set_weight(b, weight_a);
        let (offset_a, offset_b) = (self.stack_offsets.remove(a), self.stack_offsets.remove(b));
        if let Some(offset) = offset_b {
            self.stack_offsets.insert(a.clone(), offset);
        }
        if let Some(offset) = offset_a {
            self.stack_offsets.insert(b.clone(), offset);
        }
    }
    /// Toggles `head`'s column between full width and its previous width.
    pub fn toggle_maximized(&mut self, head: &WlSurface) {
        match self.restore_widths.remove(head) {
            Some(width) if self.proportion(head) >= 1.0 - 1e-6 => self.resize(head.clone(), width),
            _ => {
                self.restore_widths
                    .insert(head.clone(), self.proportion(head));
                self.resize(head.clone(), 1.0);
            }
        }
    }
    pub fn clear_columns(&mut self) {
        self.stacked.clear();
        self.weights.clear();
    }
    pub fn forget(&mut self, surface: &WlSurface) {
        self.pending_open.take_if(|pending| pending == surface);
        if let Some(opened) = self.opened.take_if(|opened| opened.surface == *surface) {
            let (output, workspace) = &opened.strip;
            // Any pan, resize or other reveal since the open changed the
            // view; then it is the user's and stays.
            if self.offset(output, *workspace) == opened.after {
                self.set_offset(output, *workspace, opened.before);
            }
        }
        self.proportions.remove(surface);
        self.fullscreen_extents.remove(surface);
        self.stacked.remove(surface);
        self.weights.remove(surface);
        self.restore_widths.remove(surface);
        self.clear_stack_offset(surface);
    }
    pub fn prune(&mut self, populated: &[(String, u32)]) {
        self.margins.retain(|(output, workspace)| {
            populated
                .iter()
                .any(|(name, number)| name == output && (*workspace == 0 || number == workspace))
        });
        self.offsets.retain(|(output, workspace), _| {
            populated
                .iter()
                .any(|(name, number)| name == output && (*workspace == 0 || number == workspace))
        });
        // Stack offsets are keyed by live column heads; `forget`/detach
        // already drop them when a head goes away, so nothing to scan here.
    }
}

/// Where a dragged tile lands relative to the tile under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropZone {
    /// A new column before the target's column.
    ColumnBefore,
    /// A new column after the target's column.
    ColumnAfter,
    /// Into the target's column, before the target.
    Before,
    /// Into the target's column, after the target.
    After,
    /// Trade places with the target.
    Swap,
}

/// The zone of `rect` under `point`: the outer quarters along the strip
/// make new columns, the outer quarters across it join the column, and the
/// middle swaps.
pub fn drop_zone(
    rect: Rectangle<i32, Logical>,
    point: smithay::utils::Point<f64, Logical>,
    orientation: Orientation,
) -> DropZone {
    let fraction =
        |value: f64, start: i32, size: i32| (value - f64::from(start)) / f64::from(size.max(1));
    let (along, across) = match orientation {
        Orientation::Horizontal => (
            fraction(point.x, rect.loc.x, rect.size.w),
            fraction(point.y, rect.loc.y, rect.size.h),
        ),
        Orientation::Vertical => (
            fraction(point.y, rect.loc.y, rect.size.h),
            fraction(point.x, rect.loc.x, rect.size.w),
        ),
    };
    if along < 0.25 {
        DropZone::ColumnBefore
    } else if along > 0.75 {
        DropZone::ColumnAfter
    } else if across < 0.25 {
        DropZone::Before
    } else if across > 0.75 {
        DropZone::After
    } else {
        DropZone::Swap
    }
}

/// The preview a drop zone shows: a bar on the target's landing edge, or
/// the whole target for a swap.
pub fn drop_hint(
    rect: Rectangle<i32, Logical>,
    zone: DropZone,
    orientation: Orientation,
    thickness: i32,
) -> Rectangle<i32, Logical> {
    let t = thickness.max(2);
    let horizontal = orientation == Orientation::Horizontal;
    let (x, y, w, h) = (rect.loc.x, rect.loc.y, rect.size.w, rect.size.h);
    let (x, y, w, h) = match (zone, horizontal) {
        (DropZone::Swap, _) => (x, y, w, h),
        (DropZone::ColumnBefore, true) | (DropZone::Before, false) => (x, y, t, h),
        (DropZone::ColumnAfter, true) | (DropZone::After, false) => (x + w - t, y, t, h),
        (DropZone::Before, true) | (DropZone::ColumnBefore, false) => (x, y, w, t),
        (DropZone::After, true) | (DropZone::ColumnAfter, false) => (x, y + h - t, w, t),
    };
    Rectangle::new((x, y).into(), (w.max(1), h.max(1)).into())
}

/// Find the smallest viewport movement that reveals a tile, or center it.
/// Oversized tiles align their leading edge instead of oscillating sides.
pub fn reveal(offset: f64, start: f64, extent: f64, viewport: f64, center: bool) -> f64 {
    if viewport <= 0.0
        || ![offset, start, extent, viewport]
            .iter()
            .all(|v| v.is_finite())
    {
        return offset;
    }
    if extent >= viewport {
        return start.max(0.0);
    }
    if center {
        return start - (viewport - extent) / 2.0;
    }
    if start < offset {
        start.max(0.0)
    } else if start + extent > offset + viewport {
        (start + extent - viewport).max(0.0)
    } else {
        offset
    }
}

/// Convert strip coordinates only at the final logical-pixel boundary.
/// Saturation keeps distant, non-visible content inside Smithay's i32 domain.
pub fn tile_rect(
    area: Rectangle<i32, Logical>,
    start: f64,
    extent: f64,
    offset: f64,
    gap: i32,
    orientation: Orientation,
) -> Rectangle<i32, Logical> {
    column_tile_rect(area, start, extent, offset, gap, orientation, (0, &[1.0]))
}

/// The rect of row `row` in a column whose rows share the cross axis by
/// `weights` (`rows = (row, weights)`), with `gap` between rows. A one-row
/// column fills the cross axis.
pub fn column_tile_rect(
    area: Rectangle<i32, Logical>,
    start: f64,
    extent: f64,
    offset: f64,
    gap: i32,
    orientation: Orientation,
    (row, weights): (usize, &[f64]),
) -> Rectangle<i32, Logical> {
    let gap = gap
        .max(0)
        .min(area.size.w.min(area.size.h).saturating_sub(1) / 2);
    let full = match orientation {
        Orientation::Horizontal => area.size.h,
        Orientation::Vertical => area.size.w,
    };
    let rows = weights.len().max(1);
    let row = row.min(rows - 1);
    let available = (f64::from(full - 2 * gap) - f64::from(gap) * (rows - 1) as f64).max(1.0);
    let total: f64 = weights
        .iter()
        .map(|w| w.max(0.0))
        .sum::<f64>()
        .max(f64::EPSILON);
    let edge = |index: usize| {
        let before: f64 = weights[..index].iter().map(|w| w.max(0.0)).sum();
        (available * before / total).round() + f64::from(gap) * index as f64
    };
    let cross_start = edge(row);
    let cross_end = if row + 1 == rows {
        available + f64::from(gap) * (rows - 1) as f64
    } else {
        edge(row + 1) - f64::from(gap)
    };
    let cross = ((cross_end - cross_start).round() as i32).max(1);
    let x = f64::from(area.loc.x) + f64::from(gap);
    let y = f64::from(area.loc.y) + f64::from(gap);
    // Leave space for the size when clamping the position, so rect edges do not overflow.
    let bounded = |value: f64, size: i32| {
        value
            .round()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX - size.max(1))) as i32
    };
    match orientation {
        Orientation::Horizontal => {
            let size = ((extent.round() as i32).max(1), cross);
            Rectangle::new(
                (
                    bounded(x + start - offset, size.0),
                    bounded(y + cross_start, size.1),
                )
                    .into(),
                size.into(),
            )
        }
        Orientation::Vertical => {
            let size = (cross, (extent.round() as i32).max(1));
            Rectangle::new(
                (
                    bounded(x + cross_start, size.0),
                    bounded(y + start - offset, size.1),
                )
                    .into(),
                size.into(),
            )
        }
    }
}

/// The rect of window `row` in a page: the page (a column) is split along
/// the strip by `weights`, with `gap` between windows,
/// and every window fills the cross axis.
pub fn page_tile_rect(
    area: Rectangle<i32, Logical>,
    start: f64,
    extent: f64,
    offset: f64,
    gap: i32,
    orientation: Orientation,
    (row, weights): (usize, &[f64]),
) -> Rectangle<i32, Logical> {
    let rows = weights.len().max(1);
    let row = row.min(rows - 1);
    let inner = f64::from(
        gap.max(0)
            .min(area.size.w.min(area.size.h).saturating_sub(1) / 2),
    );
    let available = (extent - inner * (rows - 1) as f64).max(1.0);
    let total: f64 = weights
        .iter()
        .map(|w| w.max(0.0))
        .sum::<f64>()
        .max(f64::EPSILON);
    let edge = |index: usize| {
        let before: f64 = weights[..index].iter().map(|w| w.max(0.0)).sum();
        (available * before / total).round() + inner * index as f64
    };
    let from = edge(row);
    let to = if row + 1 == rows {
        extent
    } else {
        edge(row + 1) - inner
    };
    tile_rect(
        area,
        start + from,
        (to - from).max(1.0),
        offset,
        gap,
        orientation,
    )
}

/// Whether a column's rows can be resized vertically. A shared column
/// always can; a single-window column only when the stack camera is enabled
/// (`scroll` or `hybrid`), because with `fit` the window already fills it.
pub fn row_resize_enabled(rows: usize, mode: StackMode) -> bool {
    rows > 1 || mode != StackMode::Fit
}

/// Absolute row heights for one Scroll column, before gaps.
///
/// `available` is the column's cross-axis size minus the outer gaps and the
/// gaps between rows. `Fit` normalizes the weights to exactly fill it;
/// `Scroll` gives each window `stack_height` of it (but never less than an
/// equal share, so one window still fills); `Hybrid` does the same with
/// `stack_min_height`, which keeps dividing until the minimum would be
/// crossed and only then lets the column overflow.
pub fn column_row_heights(
    available: f64,
    weights: &[f64],
    mode: StackMode,
    stack_height: f64,
    stack_min_height: f64,
) -> Vec<f64> {
    let n = weights.len().max(1);
    let available = available.max(1.0);
    let sum_w: f64 = weights
        .iter()
        .map(|w| w.max(0.0))
        .sum::<f64>()
        .max(f64::EPSILON);
    let base = match mode {
        StackMode::Fit => available / n as f64,
        StackMode::Scroll => available * stack_height.max(1.0 / n as f64),
        StackMode::Hybrid => available * stack_min_height.max(1.0 / n as f64),
    };
    weights
        .iter()
        .map(|w| {
            let w = w.max(0.0);
            let height = match mode {
                StackMode::Fit => available * w / sum_w,
                StackMode::Scroll | StackMode::Hybrid => base * w,
            };
            height.max(1.0)
        })
        .collect()
}

/// The rect of row `row` in a horizontally scrolling column at `y_offset`.
/// Unlike [`column_tile_rect`], heights are absolute and may add up past the
/// viewport, which is what lets the stack camera scroll a tall column.
#[allow(clippy::too_many_arguments)] // Mirrors column_tile_rect plus heights/y_offset.
pub fn column_tile_rect_stacked(
    area: Rectangle<i32, Logical>,
    start: f64,
    extent: f64,
    offset: f64,
    gap: i32,
    heights: &[f64],
    row: usize,
    y_offset: f64,
) -> Rectangle<i32, Logical> {
    let gap = gap
        .max(0)
        .min(area.size.w.min(area.size.h).saturating_sub(1) / 2);
    let rows = heights.len().max(1);
    let row = row.min(rows - 1);
    let x = f64::from(area.loc.x) + f64::from(gap);
    let y = f64::from(area.loc.y) + f64::from(gap);
    let above: f64 = heights
        .iter()
        .take(row)
        .map(|height| height.max(1.0) + f64::from(gap))
        .sum();
    let bounded = |value: f64, size: i32| {
        value
            .round()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX - size.max(1))) as i32
    };
    let width = (extent.round() as i32).max(1);
    let height = (heights.get(row).copied().unwrap_or(1.0).round() as i32).max(1);
    Rectangle::new(
        (
            bounded(x + start - offset, width),
            bounded(y + above - y_offset, height),
        )
            .into(),
        (width, height).into(),
    )
}

#[cfg(test)]
mod tests {

    #[test]
    fn size_change_forms() {
        let parse = |t| SizeChange::parse(t).unwrap().apply(0.5, 1000.0);
        assert!((parse("+10%") - 0.6).abs() < 1e-9);
        assert!((parse("-10%") - 0.4).abs() < 1e-9);
        assert!((parse("33.3%") - 0.333).abs() < 1e-9);
        assert!((parse("800") - 0.8).abs() < 1e-9);
        assert!((parse("+100") - 0.6).abs() < 1e-9);
        assert_eq!(parse("-90%"), 0.1);
        assert_eq!(parse("5000"), 1.0);
        for bad in ["", "abc", "0", "0%", "%", "nan%", "50px"] {
            assert_eq!(SizeChange::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn float_shift_tracks_whole_pixels() {
        let mut state = ScrollState::default();
        assert_eq!(state.float_shift("out", 1, 0.0), None);
        assert_eq!(state.float_shift("out", 1, 0.4), None);
        assert_eq!(state.float_shift("out", 1, 300.6), Some(-301));
        assert_eq!(state.float_shift("out", 1, 100.0), Some(201));
        assert_eq!(state.float_shift("out", 2, 500.0), None);
    }

    use super::*;
    #[test]
    fn reveal_preserves_visible_windows_and_handles_oversized_content() {
        assert_eq!(reveal(200., 250., 300., 800., false), 200.);
        assert_eq!(reveal(200., 100., 300., 800., false), 100.);
        assert_eq!(reveal(0., 700., 400., 800., false), 300.);
        assert_eq!(reveal(200., 100., 900., 800., false), 100.);
        assert_eq!(reveal(0., 900., 400., 800., true), 700.);
        assert_eq!(reveal(200., f64::NAN, 300., 800., false), 200.);
    }
    #[test]
    fn vertical_geometry_uses_live_dimensions_and_negative_output_origin() {
        let area = Rectangle::new((-900, 45).into(), (753, 1201).into());
        let rect = tile_rect(area, 800., 500., 700., 7, Orientation::Vertical);
        assert_eq!(rect, Rectangle::new((-893, 152).into(), (739, 500).into()));
        let tiny = tile_rect(
            Rectangle::new((0, 0).into(), (1, 1).into()),
            0.,
            1.,
            0.,
            100,
            Orientation::Horizontal,
        );
        assert_eq!(tiny.size, (1, 1).into());
        let distant = tile_rect(area, 1e30, 500., 0., 7, Orientation::Horizontal);
        assert!(distant.loc.x.checked_add(distant.size.w).is_some());
    }
    #[test]
    fn drop_zones_split_tiles_into_edges_and_middle() {
        use smithay::utils::Point;
        let rect = Rectangle::new((100, 0).into(), (400, 800).into());
        let at = |x: f64, y: f64| drop_zone(rect, Point::from((x, y)), Orientation::Horizontal);
        assert_eq!(at(150.0, 400.0), DropZone::ColumnBefore);
        assert_eq!(at(450.0, 400.0), DropZone::ColumnAfter);
        assert_eq!(at(300.0, 100.0), DropZone::Before);
        assert_eq!(at(300.0, 700.0), DropZone::After);
        assert_eq!(at(300.0, 400.0), DropZone::Swap);
        // Vertical strips swap the axes.
        assert_eq!(
            drop_zone(rect, Point::from((300.0, 100.0)), Orientation::Vertical),
            DropZone::ColumnBefore
        );
        assert_eq!(
            drop_hint(rect, DropZone::ColumnAfter, Orientation::Horizontal, 6),
            Rectangle::new((494, 0).into(), (6, 800).into())
        );
        assert_eq!(
            drop_hint(rect, DropZone::Before, Orientation::Horizontal, 6),
            Rectangle::new((100, 0).into(), (400, 6).into())
        );
        assert_eq!(
            drop_hint(rect, DropZone::Swap, Orientation::Horizontal, 6),
            rect
        );
    }

    #[test]
    fn presets_cycle_upward_and_wrap() {
        let presets = PresetWidths::new(&[0.5, 1.0 / 3.0, 2.0 / 3.0, 0.5]).unwrap();
        assert_eq!(presets.as_slice().len(), 3);
        assert_eq!(next_preset(presets.as_slice(), 0.4), Some(0.5));
        assert_eq!(next_preset(presets.as_slice(), 0.5), Some(2.0 / 3.0));
        assert_eq!(next_preset(presets.as_slice(), 0.9), Some(1.0 / 3.0));
        assert_eq!(previous_preset(presets.as_slice(), 0.6), Some(0.5));
        assert_eq!(previous_preset(presets.as_slice(), 0.5), Some(1.0 / 3.0));
        assert_eq!(previous_preset(presets.as_slice(), 0.2), Some(2.0 / 3.0));
        assert!(PresetWidths::new(&[]).is_none());
        // Duplicates collapse before the size limit applies.
        assert!(PresetWidths::new(&[0.5; 17]).is_some());
        let too_many: Vec<f64> = (0..17).map(|i| 0.1 + f64::from(i) * 0.05).collect();
        assert!(PresetWidths::new(&too_many).is_none());
    }

    #[test]
    fn maximize_toggles_back_to_the_previous_width() {
        let mut fixture = crate::ocean::test_protocol::ProtocolFixture::new();
        let head = fixture.window().toplevel().unwrap().wl_surface().clone();
        let mut state = ScrollState::default();
        state.resize(head.clone(), 0.4);
        state.toggle_maximized(&head);
        assert_eq!(state.proportion(&head), 1.0);
        state.toggle_maximized(&head);
        assert_eq!(state.proportion(&head), 0.4);
        // A manual resize after maximizing starts a fresh maximize.
        state.toggle_maximized(&head);
        state.resize(head.clone(), 0.7);
        state.toggle_maximized(&head);
        assert_eq!(state.proportion(&head), 1.0);
    }

    #[test]
    fn column_rows_split_the_cross_axis_by_weight_with_gaps() {
        let area = Rectangle::new((10, 20).into(), (1000, 616).into());
        let weights = [1.0, 2.0, 1.0];
        let rows: Vec<_> = (0..3)
            .map(|row| {
                column_tile_rect(
                    area,
                    0.,
                    400.,
                    0.,
                    8,
                    Orientation::Horizontal,
                    (row, &weights),
                )
            })
            .collect();
        // 616 - 2*8 outer - 2*8 between rows = 584 split 1:2:1.
        assert_eq!(rows[0], Rectangle::new((18, 28).into(), (400, 146).into()));
        assert_eq!(rows[1], Rectangle::new((18, 182).into(), (400, 292).into()));
        assert_eq!(rows[2], Rectangle::new((18, 482).into(), (400, 146).into()));
        assert_eq!(rows[2].loc.y + rows[2].size.h, area.loc.y + area.size.h - 8);
        let sole = column_tile_rect(area, 0., 400., 0., 8, Orientation::Horizontal, (0, &[3.0]));
        assert_eq!(
            sole,
            tile_rect(area, 0., 400., 0., 8, Orientation::Horizontal)
        );
        let vertical = column_tile_rect(
            area,
            0.,
            300.,
            0.,
            8,
            Orientation::Vertical,
            (1, &[1.0, 1.0]),
        );
        assert_eq!(
            vertical.loc.x + vertical.size.w,
            area.loc.x + area.size.w - 8
        );
    }

    #[test]
    fn single_window_row_resize_only_with_a_stack_camera() {
        assert!(!row_resize_enabled(1, StackMode::Fit));
        assert!(row_resize_enabled(2, StackMode::Fit));
        assert!(row_resize_enabled(1, StackMode::Scroll));
        assert!(row_resize_enabled(1, StackMode::Hybrid));
    }

    #[test]
    fn stack_modes_compute_fit_scroll_and_hybrid_heights() {
        let fit = column_row_heights(300.0, &[1.0; 3], StackMode::Fit, 0.5, 0.33);
        assert!((fit.iter().sum::<f64>() - 300.0).abs() < 1e-6);
        let scroll = column_row_heights(300.0, &[1.0; 3], StackMode::Scroll, 0.5, 0.33);
        assert!((scroll[0] - 150.0).abs() < 1e-6);
        assert!((scroll.iter().sum::<f64>() - 450.0).abs() < 1e-6);
        let hybrid_fit = column_row_heights(300.0, &[1.0; 3], StackMode::Hybrid, 0.5, 0.33);
        assert!((hybrid_fit[0] - 100.0).abs() < 1e-6);
        let hybrid_overflow = column_row_heights(300.0, &[1.0; 4], StackMode::Hybrid, 0.5, 0.33);
        assert!((hybrid_overflow[0] - 99.0).abs() < 1e-6);
        assert!((hybrid_overflow.iter().sum::<f64>() - 396.0).abs() < 1e-6);
    }

    #[test]
    fn stacked_rect_places_rows_by_absolute_height_and_camera_offset() {
        let area = Rectangle::new((0, 0).into(), (400, 300).into());
        let heights = [120.0, 120.0, 120.0];
        let first = column_tile_rect_stacked(area, 0., 400., 0., 8, &heights, 0, 0.);
        let second = column_tile_rect_stacked(area, 0., 400., 0., 8, &heights, 1, 0.);
        let third = column_tile_rect_stacked(area, 0., 400., 0., 8, &heights, 2, 50.);
        assert_eq!(first.loc.y, 8);
        assert_eq!(second.loc.y, 8 + 128);
        assert_eq!(third.loc.y, 8 + 2 * 128 - 50);
        assert_eq!(third.size.h, 120);
    }
    #[test]
    fn moving_strip_view_replaces_stale_destination_and_moves_float_clock() {
        let mut state = ScrollState::default();
        state.set_offset("from", 4, 128.0);
        state.set_margins("from", 4, true);
        state.float_shift("from", 4, 128.0);
        state.set_offset("to", 5, 999.0);
        state.float_shift("to", 5, 999.0);
        state.move_strip("from", 4, "to", 5);
        assert!(!state.has_offset("from", 4));
        assert!(!state.has_margins("from", 4));
        assert_eq!(state.offset("to", 5), 128.0);
        assert!(state.has_margins("to", 5));
        assert_eq!(state.float_shift("to", 5, 138.0), Some(-10));
        assert_eq!(state.float_shift("from", 4, 1.0), None);
    }

    #[test]
    fn preset_widths_sort_dedupe_and_enforce_the_size_limit() {
        let presets =
            PresetWidths::new(&[0.75, 0.25, 0.5, 0.5]).expect("sorted and deduped widths");
        assert_eq!(presets.as_slice(), &[0.25, 0.5, 0.75]);
        assert!(PresetWidths::new(&[]).is_none());

        let maximum: Vec<f64> = (0..MAX_PRESET_WIDTHS)
            .map(|index| 0.05 + index as f64 * 0.05)
            .collect();
        assert!(PresetWidths::new(&maximum).is_some());
        let mut too_many = maximum;
        too_many.push(0.99);
        assert!(PresetWidths::new(&too_many).is_none());

        // No range check here; the config parser validates widths separately.
        let loose =
            PresetWidths::new(&[0.0, -0.5, 0.5]).expect("unchecked negative and zero widths");
        assert_eq!(loose.as_slice(), &[-0.5, 0.0, 0.5]);

        // `total_cmp` sorts NaN last but `dedup` cannot see two NaNs as
        // equal, so NaN reaches the stored list. The config parser rejects
        // non-finite widths before this point, so configs cannot trigger it.
        let nan = PresetWidths::new(&[0.5, f64::NAN]).expect("finite and NaN widths");
        assert_eq!(nan.as_slice().len(), 2);
        assert!(nan.as_slice()[1].is_nan());
        let nans = PresetWidths::new(&[f64::NAN, f64::NAN]).expect("duplicate NaN widths");
        assert_eq!(nans.as_slice().len(), 2);
        assert!(nans.as_slice().iter().all(|width| width.is_nan()));
    }

    #[test]
    fn size_change_parses_percent_and_pixel_forms() {
        let parse = SizeChange::parse;
        assert_eq!(
            parse("50%"),
            Some(SizeChange::Percent {
                hundredths: 5000,
                relative: false,
            })
        );
        assert_eq!(
            parse("+10%"),
            Some(SizeChange::Percent {
                hundredths: 1000,
                relative: true,
            })
        );
        assert_eq!(
            parse("-10%"),
            Some(SizeChange::Percent {
                hundredths: -1000,
                relative: true,
            })
        );
        assert_eq!(
            parse("-0%"),
            Some(SizeChange::Percent {
                hundredths: 0,
                relative: true,
            })
        );
        assert_eq!(
            parse("+0%"),
            Some(SizeChange::Percent {
                hundredths: 0,
                relative: true,
            })
        );
        assert_eq!(parse("0%"), None);
        // A leading sign wins over the zero check, so this is a relative 0.
        assert_eq!(
            parse("-0.0%"),
            Some(SizeChange::Percent {
                hundredths: 0,
                relative: true,
            })
        );
        // Hundredths round half away from zero.
        assert_eq!(
            parse("12.345%"),
            Some(SizeChange::Percent {
                hundredths: 1235,
                relative: false,
            })
        );
        assert_eq!(
            parse("1000%"),
            Some(SizeChange::Percent {
                hundredths: 100_000,
                relative: false,
            })
        );
        assert_eq!(parse("1000.01%"), None);

        assert_eq!(
            parse("800"),
            Some(SizeChange::Pixels {
                pixels: 800,
                relative: false,
            })
        );
        assert_eq!(
            parse("+80"),
            Some(SizeChange::Pixels {
                pixels: 80,
                relative: true,
            })
        );
        assert_eq!(
            parse("-80"),
            Some(SizeChange::Pixels {
                pixels: -80,
                relative: true,
            })
        );
        assert_eq!(parse("0"), None);
        // "-0" starts with a sign, so it is accepted as a relative zero.
        assert_eq!(
            parse("-0"),
            Some(SizeChange::Pixels {
                pixels: 0,
                relative: true,
            })
        );

        // Surrounding spaces and spaces before '%' are trimmed.
        assert_eq!(parse(" 50% "), parse("50%"));
        assert_eq!(parse("50 %"), parse("50%"));
        // `parse::<f64>` accepts an exponent.
        assert_eq!(
            parse("1e2%"),
            Some(SizeChange::Percent {
                hundredths: 10_000,
                relative: false,
            })
        );
        for bad in ["%", "abc", "NaN%", "inf%", "2147483648", "+2147483648"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn size_change_applies_absolute_and_relative_shares_with_bounds() {
        let percent = SizeChange::Percent {
            hundredths: 5000,
            relative: false,
        };
        assert!((percent.apply(0.3, 800.0) - 0.5).abs() < 1e-9);

        let wider = SizeChange::Percent {
            hundredths: 1000,
            relative: true,
        };
        assert!((wider.apply(0.3, 800.0) - 0.4).abs() < 1e-9);
        let narrower = SizeChange::Percent {
            hundredths: -1000,
            relative: true,
        };
        assert!((narrower.apply(0.3, 800.0) - 0.2).abs() < 1e-9);
        assert_eq!(wider.apply(0.95, 800.0), 1.0);
        assert_eq!(narrower.apply(0.1, 800.0), 0.1);

        let pixels = SizeChange::Pixels {
            pixels: 400,
            relative: false,
        };
        assert!((pixels.apply(0.2, 800.0) - 0.5).abs() < 1e-9);
        let wide_pixels = SizeChange::Pixels {
            pixels: 800,
            relative: false,
        };
        // A zero or negative viewport is raised to one pixel.
        assert_eq!(wide_pixels.apply(0.2, 0.0), 1.0);
        assert_eq!(wide_pixels.apply(0.2, -50.0), 1.0);

        // NaN `current` is not reachable from config; `clamp` keeps it NaN.
        assert!(wider.apply(f64::NAN, 800.0).is_nan());
    }

    #[test]
    fn preset_navigation_handles_ends_tolerance_and_empty_lists() {
        let presets = [0.25, 0.5, 0.75];
        assert_eq!(next_preset(&[], 0.5), None);
        assert_eq!(previous_preset(&[], 0.5), None);

        // A one-element list answers from any current width.
        for current in [0.0, 0.4, 5.0] {
            assert_eq!(next_preset(&[0.4], current), Some(0.4));
            assert_eq!(previous_preset(&[0.4], current), Some(0.4));
        }

        // A current width equal to a preset moves past it.
        assert_eq!(next_preset(&presets, 0.5), Some(0.75));
        assert_eq!(previous_preset(&presets, 0.5), Some(0.25));
        // A current width between presets picks the neighbour.
        assert_eq!(next_preset(&presets, 0.4), Some(0.5));
        assert_eq!(previous_preset(&presets, 0.6), Some(0.5));
        // Past the ends wraps around.
        assert_eq!(next_preset(&presets, 0.9), Some(0.25));
        assert_eq!(previous_preset(&presets, 0.1), Some(0.75));

        // Within 1e-3 of a preset counts as equal and is skipped.
        assert_eq!(next_preset(&presets, 0.4995), Some(0.75));
        assert_eq!(previous_preset(&presets, 0.5005), Some(0.25));
        // Further away counts as below or above it.
        assert_eq!(next_preset(&presets, 0.498), Some(0.5));
        assert_eq!(previous_preset(&presets, 0.502), Some(0.5));

        // NaN compares false everywhere, so both directions wrap.
        assert_eq!(next_preset(&presets, f64::NAN), Some(0.25));
        assert_eq!(previous_preset(&presets, f64::NAN), Some(0.75));
    }

    #[test]
    fn drop_zone_boundaries_fall_through_to_the_cross_axis() {
        use smithay::utils::Point;
        let rect = Rectangle::new((100, 0).into(), (400, 800).into());
        let at = |x: f64, y: f64| drop_zone(rect, Point::from((x, y)), Orientation::Horizontal);
        // Exactly a quarter or three quarters along the strip is not a
        // column zone; the cross axis decides.
        assert_eq!(at(200.0, 400.0), DropZone::Swap);
        assert_eq!(at(400.0, 400.0), DropZone::Swap);
        assert_eq!(at(200.0, 100.0), DropZone::Before);
        assert_eq!(at(400.0, 700.0), DropZone::After);

        assert_eq!(at(300.0, 0.0), DropZone::Before);
        assert_eq!(at(300.0, 800.0), DropZone::After);

        // Points outside the rect keep their fractional position.
        assert_eq!(at(-50.0, 400.0), DropZone::ColumnBefore);
        assert_eq!(at(1000.0, 400.0), DropZone::ColumnAfter);
        assert_eq!(at(300.0, -10.0), DropZone::Before);
        assert_eq!(at(300.0, 810.0), DropZone::After);

        // A negative origin is subtracted just like a positive one.
        let shifted = Rectangle::new((-200, -100).into(), (400, 800).into());
        assert_eq!(
            drop_zone(
                shifted,
                Point::from((-100.0, 300.0)),
                Orientation::Horizontal
            ),
            DropZone::Swap
        );

        // Vertical strips swap the axes.
        let vertical = |x: f64, y: f64| drop_zone(rect, Point::from((x, y)), Orientation::Vertical);
        assert_eq!(vertical(300.0, 200.0), DropZone::Swap);
        assert_eq!(vertical(300.0, 600.0), DropZone::Swap);
        assert_eq!(vertical(300.0, 100.0), DropZone::ColumnBefore);
        assert_eq!(vertical(300.0, 700.0), DropZone::ColumnAfter);
        assert_eq!(vertical(100.0, 400.0), DropZone::Before);
        assert_eq!(vertical(500.0, 400.0), DropZone::After);

        // A zero or one-pixel axis divides by the one-pixel guard.
        let zero_width = Rectangle::new((0, 0).into(), (0, 800).into());
        assert_eq!(
            drop_zone(
                zero_width,
                Point::from((0.0, 400.0)),
                Orientation::Horizontal
            ),
            DropZone::ColumnBefore
        );
        assert_eq!(
            drop_zone(
                zero_width,
                Point::from((1.0, 400.0)),
                Orientation::Horizontal
            ),
            DropZone::ColumnAfter
        );
        let one_width = Rectangle::new((0, 0).into(), (1, 800).into());
        assert_eq!(
            drop_zone(
                one_width,
                Point::from((0.2, 400.0)),
                Orientation::Horizontal
            ),
            DropZone::ColumnBefore
        );
        assert_eq!(
            drop_zone(
                one_width,
                Point::from((1.0, 400.0)),
                Orientation::Horizontal
            ),
            DropZone::ColumnAfter
        );
        let zero_height = Rectangle::new((100, 0).into(), (400, 0).into());
        assert_eq!(
            drop_zone(
                zero_height,
                Point::from((300.0, 0.0)),
                Orientation::Horizontal
            ),
            DropZone::Before
        );
        assert_eq!(
            drop_zone(
                zero_height,
                Point::from((300.0, 1.0)),
                Orientation::Horizontal
            ),
            DropZone::After
        );
    }

    #[test]
    fn drop_hint_bars_follow_the_axes_and_keep_a_two_pixel_minimum() {
        let rect = Rectangle::new((100, 0).into(), (400, 800).into());
        let horizontal = |zone| drop_hint(rect, zone, Orientation::Horizontal, 6);
        assert_eq!(
            horizontal(DropZone::ColumnBefore),
            Rectangle::new((100, 0).into(), (6, 800).into())
        );
        assert_eq!(
            horizontal(DropZone::ColumnAfter),
            Rectangle::new((494, 0).into(), (6, 800).into())
        );
        assert_eq!(
            horizontal(DropZone::Before),
            Rectangle::new((100, 0).into(), (400, 6).into())
        );
        assert_eq!(
            horizontal(DropZone::After),
            Rectangle::new((100, 794).into(), (400, 6).into())
        );
        assert_eq!(horizontal(DropZone::Swap), rect);

        let vertical = |zone| drop_hint(rect, zone, Orientation::Vertical, 6);
        assert_eq!(
            vertical(DropZone::ColumnBefore),
            Rectangle::new((100, 0).into(), (400, 6).into())
        );
        assert_eq!(
            vertical(DropZone::ColumnAfter),
            Rectangle::new((100, 794).into(), (400, 6).into())
        );
        assert_eq!(
            vertical(DropZone::Before),
            Rectangle::new((100, 0).into(), (6, 800).into())
        );
        assert_eq!(
            vertical(DropZone::After),
            Rectangle::new((494, 0).into(), (6, 800).into())
        );
        assert_eq!(vertical(DropZone::Swap), rect);

        assert_eq!(
            drop_hint(rect, DropZone::ColumnBefore, Orientation::Horizontal, 1),
            Rectangle::new((100, 0).into(), (2, 800).into())
        );
        assert_eq!(
            drop_hint(rect, DropZone::ColumnBefore, Orientation::Horizontal, -5),
            Rectangle::new((100, 0).into(), (2, 800).into())
        );
        // Thickness only has a floor; a bar may be wider than its tile.
        assert_eq!(
            drop_hint(
                Rectangle::new((0, 0).into(), (10, 10).into()),
                DropZone::ColumnBefore,
                Orientation::Horizontal,
                20,
            ),
            Rectangle::new((0, 0).into(), (20, 10).into())
        );
        // A zero rect still yields at least one pixel per side.
        assert_eq!(
            drop_hint(
                Rectangle::new((0, 0).into(), (0, 0).into()),
                DropZone::Swap,
                Orientation::Horizontal,
                6,
            ),
            Rectangle::new((0, 0).into(), (1, 1).into())
        );
    }

    #[test]
    fn reveal_clamps_edges_centers_and_keeps_invalid_input() {
        // Fully visible keeps the view.
        assert_eq!(reveal(300., 350., 300., 800., false), 300.);
        // Off the left edge.
        assert_eq!(reveal(200., 100., 300., 800., false), 100.);
        // Off the right edge.
        assert_eq!(reveal(0., 700., 400., 800., false), 300.);
        // Neither edge moves the view negative.
        assert_eq!(reveal(0., -50., 100., 800., false), 0.);
        assert_eq!(reveal(-1000., -100., 100., 800., false), 0.);

        // A tile at least as large as the viewport aligns its leading edge.
        assert_eq!(reveal(0., -50., 900., 800., false), 0.);
        assert_eq!(reveal(200., 100., 900., 800., false), 100.);

        // Centering may leave a negative margin.
        assert_eq!(reveal(0., 100., 300., 800., true), -150.);
        assert_eq!(reveal(0., 900., 400., 800., true), 700.);

        // Non-finite input or a dead viewport returns the offset unchanged.
        assert_eq!(reveal(200., f64::NAN, 300., 800., false), 200.);
        assert_eq!(reveal(200., 100., f64::INFINITY, 800., false), 200.);
        assert_eq!(reveal(200., 100., 300., f64::NAN, false), 200.);
        assert_eq!(
            reveal(f64::INFINITY, 100., 300., 800., false),
            f64::INFINITY
        );
        assert_eq!(reveal(200., 100., 300., 0., false), 200.);
        assert_eq!(reveal(200., 100., 300., -1., false), 200.);
    }

    #[test]
    fn tile_rects_fill_the_cross_axis_and_saturate_far_coordinates() {
        let area = Rectangle::new((10, 20).into(), (400, 300).into());
        assert_eq!(
            tile_rect(area, 0., 120., 0., 8, Orientation::Horizontal),
            Rectangle::new((18, 28).into(), (120, 284).into())
        );
        assert_eq!(
            tile_rect(area, 0., 120., 0., 8, Orientation::Vertical),
            Rectangle::new((18, 28).into(), (384, 120).into())
        );

        // A gap larger than half the smaller side clamps to that half.
        let tight = Rectangle::new((0, 0).into(), (100, 10).into());
        assert_eq!(
            tile_rect(tight, 0., 50., 0., 100, Orientation::Horizontal),
            Rectangle::new((4, 4).into(), (50, 2).into())
        );
        // A negative gap is no gap.
        assert_eq!(
            tile_rect(tight, 0., 50., 0., -3, Orientation::Horizontal),
            Rectangle::new((0, 0).into(), (50, 10).into())
        );
        // A zero extent still occupies one pixel.
        assert_eq!(
            tile_rect(area, 0., 0., 0., 0, Orientation::Horizontal).size,
            (1, 300).into()
        );

        // Distant content saturates instead of overflowing.
        let far = tile_rect(area, 1e12, 120., 0., 8, Orientation::Horizontal);
        assert_eq!(far.loc.x, i32::MAX - far.size.w);
        let behind = tile_rect(area, 0., 120., 1e12, 8, Orientation::Horizontal);
        assert_eq!(behind.loc.x, i32::MIN);

        // NaN coordinates cast to zero before the size floor applies.
        assert_eq!(
            tile_rect(area, f64::NAN, 120., 0., 8, Orientation::Horizontal)
                .loc
                .x,
            0
        );
        assert_eq!(
            tile_rect(area, 0., f64::NAN, 0., 8, Orientation::Horizontal)
                .size
                .w,
            1
        );
    }

    #[test]
    fn column_rows_split_by_weight_and_leave_exact_gaps() {
        let area = Rectangle::new((0, 0).into(), (200, 101).into());
        let weights = [1.0, 1.0, 1.0];
        let rows: Vec<_> = (0..3)
            .map(|row| {
                column_tile_rect(
                    area,
                    0.,
                    100.,
                    0.,
                    3,
                    Orientation::Horizontal,
                    (row, &weights),
                )
            })
            .collect();
        assert_eq!(rows[0], Rectangle::new((3, 3).into(), (100, 30).into()));
        assert_eq!(rows[1], Rectangle::new((3, 36).into(), (100, 29).into()));
        assert_eq!(rows[2], Rectangle::new((3, 68).into(), (100, 30).into()));
        // Outer gaps, every row and both inner gaps add up to the full axis.
        assert_eq!(rows[2].loc.y + rows[2].size.h + 3, 101);
        assert_eq!(rows[0].loc.y + rows[0].size.h + 3, rows[1].loc.y);
        assert_eq!(rows[1].loc.y + rows[1].size.h + 3, rows[2].loc.y);

        let halves: Vec<_> = (0..2)
            .map(|row| {
                column_tile_rect(
                    area,
                    0.,
                    100.,
                    0.,
                    3,
                    Orientation::Horizontal,
                    (row, &[1.0, 1.0]),
                )
            })
            .collect();
        assert_eq!(halves[0], Rectangle::new((3, 3).into(), (100, 46).into()));
        assert_eq!(halves[1], Rectangle::new((3, 52).into(), (100, 46).into()));

        let weighted: Vec<_> = (0..3)
            .map(|row| {
                column_tile_rect(
                    area,
                    0.,
                    100.,
                    0.,
                    3,
                    Orientation::Horizontal,
                    (row, &[1.0, 2.0, 1.0]),
                )
            })
            .collect();
        assert_eq!(weighted[0].size.h, 22);
        assert_eq!(weighted[1].size.h, 45);
        assert_eq!(weighted[2].size.h, 22);
        assert_eq!(weighted[2].loc.y + weighted[2].size.h + 3, 101);

        // Rows past the end clamp to the last row.
        assert_eq!(
            column_tile_rect(
                area,
                0.,
                100.,
                0.,
                3,
                Orientation::Horizontal,
                (99, &weights),
            ),
            rows[2]
        );

        // All-zero weights fall back to an epsilon total: the first row keeps
        // one pixel, which eats one pixel of the gap, and the last row takes
        // the rest.
        let zero: Vec<_> = (0..2)
            .map(|row| {
                column_tile_rect(
                    area,
                    0.,
                    100.,
                    0.,
                    3,
                    Orientation::Horizontal,
                    (row, &[0.0, 0.0]),
                )
            })
            .collect();
        assert_eq!(zero[0], Rectangle::new((3, 3).into(), (100, 1).into()));
        assert_eq!(zero[1], Rectangle::new((3, 6).into(), (100, 92).into()));

        // Negative weights are treated as zero.
        let negative = column_tile_rect(
            area,
            0.,
            100.,
            0.,
            3,
            Orientation::Horizontal,
            (0, &[-1.0, 1.0]),
        );
        let clamped = column_tile_rect(
            area,
            0.,
            100.,
            0.,
            3,
            Orientation::Horizontal,
            (0, &[0.0, 1.0]),
        );
        assert_eq!(negative, clamped);
    }

    #[test]
    fn page_tiles_split_the_page_and_clamp_rows_and_gaps() {
        let area = Rectangle::new((0, 0).into(), (400, 300).into());
        let page = |row| {
            page_tile_rect(
                area,
                0.,
                384.,
                0.,
                8,
                Orientation::Horizontal,
                (row, &[1.0, 1.0]),
            )
        };
        assert_eq!(page(0), Rectangle::new((8, 8).into(), (188, 284).into()));
        assert_eq!(page(1), Rectangle::new((204, 8).into(), (188, 284).into()));
        assert_eq!(page(0).loc.x + page(0).size.w + 8, page(1).loc.x);
        assert_eq!(page(1).loc.x + page(1).size.w + 8, 400);
        // A row past the end clamps to the last page window.
        assert_eq!(
            page_tile_rect(
                area,
                0.,
                384.,
                0.,
                8,
                Orientation::Horizontal,
                (9, &[1.0, 1.0]),
            ),
            page(1)
        );

        // The gap clamps exactly like tile_rect.
        let tight = Rectangle::new((0, 0).into(), (100, 10).into());
        assert_eq!(
            page_tile_rect(
                tight,
                0.,
                92.,
                0.,
                100,
                Orientation::Horizontal,
                (0, &[1.0, 1.0]),
            ),
            Rectangle::new((4, 4).into(), (44, 2).into())
        );
        assert_eq!(
            page_tile_rect(
                tight,
                0.,
                92.,
                0.,
                100,
                Orientation::Horizontal,
                (1, &[1.0, 1.0]),
            ),
            Rectangle::new((52, 4).into(), (44, 2).into())
        );

        let vertical = |row| {
            page_tile_rect(
                area,
                0.,
                284.,
                0.,
                8,
                Orientation::Vertical,
                (row, &[1.0, 1.0]),
            )
        };
        assert_eq!(
            vertical(0),
            Rectangle::new((8, 8).into(), (384, 138).into())
        );
        assert_eq!(
            vertical(1),
            Rectangle::new((8, 154).into(), (384, 138).into())
        );
    }

    #[test]
    fn row_resize_and_height_modes_handle_edges_and_empty_weights() {
        assert!(!row_resize_enabled(0, StackMode::Fit));
        assert!(row_resize_enabled(0, StackMode::Scroll));
        assert!(row_resize_enabled(0, StackMode::Hybrid));
        assert!(column_row_heights(300.0, &[], StackMode::Fit, 0.5, 0.33).is_empty());

        // Fit normalises to exactly fill the available height.
        assert_eq!(
            column_row_heights(300.0, &[1.0, 2.0, 1.0], StackMode::Fit, 0.5, 0.33),
            vec![75.0, 150.0, 75.0]
        );
        // Zero weights still get a one-pixel minimum each.
        assert_eq!(
            column_row_heights(300.0, &[0.0, 0.0, 0.0], StackMode::Fit, 0.5, 0.33),
            vec![1.0, 1.0, 1.0]
        );
        // The equal share is a floor for Scroll and Hybrid.
        assert_eq!(
            column_row_heights(300.0, &[1.0; 4], StackMode::Scroll, 0.2, 0.33),
            vec![75.0; 4]
        );
        assert_eq!(
            column_row_heights(300.0, &[1.0; 2], StackMode::Hybrid, 0.5, 0.2),
            vec![150.0, 150.0]
        );
        // A single window always fills the column in every mode.
        for mode in [StackMode::Fit, StackMode::Scroll, StackMode::Hybrid] {
            assert_eq!(
                column_row_heights(300.0, &[1.0], mode, 0.5, 0.33),
                vec![300.0],
                "{mode:?}"
            );
        }
        // A dead or negative height is raised to one pixel.
        assert_eq!(
            column_row_heights(0.0, &[1.0], StackMode::Fit, 0.5, 0.33),
            vec![1.0]
        );
        assert_eq!(
            column_row_heights(-30.0, &[1.0], StackMode::Fit, 0.5, 0.33),
            vec![1.0]
        );
    }

    #[test]
    fn stacked_rects_overflow_tall_columns_and_clamp_rows() {
        let area = Rectangle::new((0, 0).into(), (400, 300).into());
        let heights = [200.0, 200.0, 200.0];
        let rows: Vec<_> = (0..3)
            .map(|row| column_tile_rect_stacked(area, 0., 400., 0., 8, &heights, row, 0.))
            .collect();
        assert_eq!(rows[0].loc.y, 8);
        assert_eq!(rows[1].loc.y, 8 + 208);
        assert_eq!(rows[2].loc.y, 8 + 2 * 208);
        // The tall column extends past the viewport, which the stack camera
        // scrolls instead of squeezing the rows.
        assert!(rows[2].loc.y + rows[2].size.h > area.loc.y + area.size.h);

        assert_eq!(
            column_tile_rect_stacked(area, 0., 400., 0., 8, &heights, 9, 0.),
            rows[2]
        );
        assert_eq!(
            column_tile_rect_stacked(area, 0., 400., 0., 8, &[0.0], 0, 0.),
            Rectangle::new((8, 8).into(), (400, 1).into())
        );
    }
}
