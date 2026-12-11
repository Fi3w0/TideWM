//! Where everything in the source picker sits, in logical pixels.
//!
//! Pure geometry: the panel on its output, the header, the underline tabs,
//! one content view per tab (the Screens desk or the Windows card grid),
//! and the bottom action bar. The painter, the thumbnails and hit testing
//! all read the same numbers, so what is drawn is what a click lands on.
//! Item rects are in content space: `x` is panel-local and `y` is measured
//! from the top of the content view before scrolling.
//! [`Layout::item_rect`] places one on the panel.

pub(crate) use super::grid::{card_icon, card_text, card_thumb};
use super::grid::{grid_for, natural_height};

/// Panel width at scale 1; it shrinks on narrow outputs.
pub(crate) const PANEL_W: i32 = 920;
/// Space kept free around the panel on each output edge.
pub(super) const MARGIN: i32 = 24;
pub(crate) const PAD: i32 = 24;
/// Vertical gap between the header, the tabs and the content.
pub(super) const GAP: i32 = 20;
pub(crate) const HEADER_H: i32 = 44;
pub(crate) const APP_ICON: i32 = 44;
const CLOSE: i32 = 36;
/// An underline tab: its text row, then the 2 px underline.
pub(crate) const TAB_H: i32 = 28;
const TAB_GAP: i32 = 24;
pub(crate) const TAB_TEXT: f32 = 14.0;
/// Gap between a tab's name and its count.
pub(crate) const COUNT_GAP: i32 = 6;
/// The desk area's height when nothing else needs the room.
pub(super) const DESK_H: i32 = 250;
pub(super) const VIRTUAL_H: i32 = 40;
pub(crate) const VIRTUAL_TEXT: f32 = 13.0;
pub(crate) const VIRTUAL_LABEL: &str = "Share a new virtual screen instead";
pub(crate) const REGION_LABEL: &str = "Share part of a screen";
/// Gap between the buttons under the desk.
pub(super) const BUTTON_ROW_GAP: i32 = 12;
pub(super) const GRID_GAP: i32 = 16;
pub(super) const MAX_COLUMNS: i32 = 3;
pub(super) const MIN_CARD_W: i32 = 200;
/// Room for the selection ring (2 px, 3 px out) around an item.
pub(crate) const RING_ROOM: i32 = 5;
pub(crate) const CARD_PAD: i32 = 8;
pub(crate) const THUMB_H: i32 = 120;
/// A window card: padding, thumbnail, title, app name, padding.
pub(super) const CARD_H: i32 = CARD_PAD + THUMB_H + 6 + 18 + 16 + 10;
pub(crate) const CARD_ICON: i32 = 32;
/// Gap between the content and the action bar, and the bar itself.
const BAR_GAP: i32 = 24;
const BAR_PAD_Y: i32 = 16;
pub(crate) const BUTTON_H: i32 = 40;
const BUTTON_GAP: i32 = 12;
pub(crate) const BUTTON_TEXT: f32 = 14.0;
pub(crate) const LABEL_TEXT: f32 = 13.0;
pub(crate) const TOGGLE_W: i32 = 34;
pub(crate) const TOGGLE_H: i32 = 20;
/// Widest the primary button's text gets before it is cut.
pub(super) const SHARE_TEXT_MAX: i32 = 260;
pub(crate) const CANCEL: &str = "Cancel";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rect {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
}

impl Rect {
    pub(crate) const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub(crate) fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x as f64
            && y >= self.y as f64
            && x < (self.x + self.w) as f64
            && y < (self.y + self.h) as f64
    }

    pub(crate) fn offset(&self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    pub(crate) fn inset(&self, by: i32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            (self.w - by * 2).max(0),
            (self.h - by * 2).max(0),
        )
    }

    pub(crate) fn intersect(&self, other: &Rect) -> Option<Rect> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.w).min(other.x + other.w);
        let y1 = (self.y + self.h).min(other.y + other.h);
        (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    pub(crate) fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub(crate) fn right(&self) -> i32 {
        self.x + self.w
    }
}

/// What one item of a tab is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemKind {
    /// A monitor on the desk, with its rect in the output layout.
    Monitor(Rect),
    /// The dashed "virtual screen" button under the desk.
    Virtual,
    /// The dashed "part of a screen" button under the desk, which opens
    /// the region drag.
    Region,
    /// A window card in the grid.
    Card,
}

/// One tab as the layout needs it.
pub(crate) struct TabSpec<'a> {
    pub(crate) label: &'a str,
    pub(crate) count: usize,
    pub(crate) items: Vec<ItemKind>,
}

/// What a pointer position lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Close,
    Tab(usize),
    Item(usize),
    Toggle,
    Cancel,
    Share,
}

pub(crate) struct TabGrid {
    pub(crate) items: Vec<Rect>,
    /// The label under each monitor, which counts as part of it.
    pub(crate) labels: Vec<Option<Rect>>,
    /// The desk area behind the monitors, on the Screens tab.
    pub(crate) desk: Option<Rect>,
    pub(crate) content_h: i32,
}

pub(crate) struct Layout {
    /// Output-local logical rect of the whole panel.
    pub(crate) panel: Rect,
    pub(crate) icon: Rect,
    pub(crate) title: Rect,
    pub(crate) subtitle: Rect,
    pub(crate) close: Rect,
    /// Each tab's whole hit area; empty with a single tab.
    pub(crate) tabs: Vec<Rect>,
    /// Each tab's name width, for the count after it.
    pub(crate) tab_names: Vec<i32>,
    /// The 1 px line under the tabs.
    pub(crate) tab_line: Option<Rect>,
    /// Panel-local viewport the content scrolls inside.
    pub(crate) content: Rect,
    pub(crate) grids: Vec<TabGrid>,
    /// The action bar, full panel width, its top line included.
    pub(crate) bar: Rect,
    pub(crate) toggle: Option<Rect>,
    pub(crate) toggle_hit: Option<Rect>,
    pub(crate) cancel: Rect,
    pub(crate) share: Rect,
}

impl Layout {
    /// Lays the panel out for an output of `output` logical size. More than
    /// one tab shows the tabs. `measure` gives a text's width at a size.
    pub(crate) fn new(
        output: (i32, i32),
        tabs: &[TabSpec<'_>],
        toggle_label: Option<&str>,
        measure: &dyn Fn(&str, f32) -> i32,
    ) -> Self {
        let (out_w, out_h) = (output.0.max(1), output.1.max(1));
        let w = (out_w - MARGIN * 2)
            .clamp(out_w.min(360), PANEL_W)
            .min(out_w);
        let inner_w = (w - PAD * 2).max(1);

        let show_tabs = tabs.len() > 1;
        let tabs_h = if show_tabs { TAB_H + 1 + GAP } else { 0 };
        let bar_h = BAR_PAD_Y * 2 + BUTTON_H;
        let fixed = PAD + HEADER_H + GAP + tabs_h + BAR_GAP + bar_h;
        let natural = tabs
            .iter()
            .map(|tab| natural_height(&tab.items, inner_w, measure))
            .max()
            .unwrap_or(0);
        let max_h = (out_h - MARGIN * 2).max(out_h.min(240)).min(out_h);
        let content_h = natural.min(max_h - fixed).max(0);
        let h = (fixed + content_h).min(out_h).max(1);
        let panel = Rect::new((out_w - w) / 2, (out_h - h) / 2, w, h);

        let icon = Rect::new(PAD, PAD, APP_ICON, APP_ICON);
        let close = Rect::new(w - PAD - CLOSE, PAD + (HEADER_H - CLOSE) / 2, CLOSE, CLOSE);
        let text_x = icon.right() + 14;
        let text_w = (close.x - 12 - text_x).max(0);
        let title = Rect::new(text_x, PAD + 1, text_w, 22);
        let subtitle = Rect::new(text_x, PAD + 25, text_w, 18);

        let mut y = PAD + HEADER_H + GAP;
        let (mut tab_rects, mut tab_names, mut tab_line) = (Vec::new(), Vec::new(), None);
        if show_tabs {
            let mut x = PAD;
            for tab in tabs {
                let name = measure(tab.label, TAB_TEXT);
                let count = measure(&tab.count.to_string(), TAB_TEXT);
                let width = name + COUNT_GAP + count;
                tab_rects.push(Rect::new(x, y, width, TAB_H));
                tab_names.push(name);
                x += width + TAB_GAP;
            }
            tab_line = Some(Rect::new(PAD, y + TAB_H, inner_w, 1));
            y += tabs_h;
        }
        // Wider than the column by the ring's room, so edge rings show.
        let content = Rect::new(PAD - RING_ROOM, y, inner_w + RING_ROOM * 2, content_h);
        let grids = tabs
            .iter()
            .map(|tab| grid_for(&tab.items, inner_w, content_h, measure))
            .collect();

        let bar = Rect::new(0, h - bar_h, w, bar_h);
        let toggle = toggle_label
            .map(|_| Rect::new(PAD, bar.y + (bar_h - TOGGLE_H) / 2, TOGGLE_W, TOGGLE_H));
        let toggle_w = toggle_label.map_or(0, |label| TOGGLE_W + 10 + measure(label, LABEL_TEXT));
        let mut layout = Self {
            panel,
            icon,
            title,
            subtitle,
            close,
            tabs: tab_rects,
            tab_names,
            tab_line,
            content,
            grids,
            bar,
            toggle,
            toggle_hit: toggle.map(|toggle| Rect::new(toggle.x, bar.y, toggle_w, bar_h)),
            cancel: Rect::default(),
            share: Rect::default(),
        };
        layout.fit_buttons(measure(CANCEL, BUTTON_TEXT), 0);
        layout
    }

    /// Places Cancel and the primary button for a `share_text` wide label
    /// (cut at a maximum), and keeps the toggle's label clear of them.
    pub(crate) fn fit_buttons(&mut self, cancel_text: i32, share_text: i32) {
        let y = self.bar.y + BAR_PAD_Y;
        // A little slack: the label is drawn bolder than it is measured.
        let share_w = share_text.clamp(0, SHARE_TEXT_MAX) + 44;
        let share_x = (self.bar.w - PAD - share_w).max(PAD);
        self.share = Rect::new(share_x, y, share_w, BUTTON_H);
        let cancel_w = cancel_text + 36;
        self.cancel = Rect::new(share_x - BUTTON_GAP - cancel_w, y, cancel_w, BUTTON_H);
        if let Some(hit) = self.toggle_hit.as_mut() {
            hit.w = hit.w.min((self.cancel.x - BUTTON_GAP - hit.x).max(0));
        }
    }

    /// Furthest the content of `tab` scrolls.
    pub(crate) fn max_scroll(&self, tab: usize) -> i32 {
        self.grids
            .get(tab)
            .map_or(0, |grid| (grid.content_h - self.content.h).max(0))
    }

    /// Panel-local rect of `item` in `tab` at `scroll`.
    pub(crate) fn item_rect(&self, tab: usize, item: usize, scroll: i32) -> Option<Rect> {
        let rect = self.grids.get(tab)?.items.get(item)?;
        Some(rect.offset(0, self.content.y - scroll))
    }

    /// Panel-local rect of a monitor's label in `tab` at `scroll`.
    pub(crate) fn label_rect(&self, tab: usize, item: usize, scroll: i32) -> Option<Rect> {
        let rect = (*self.grids.get(tab)?.labels.get(item)?)?;
        Some(rect.offset(0, self.content.y - scroll))
    }

    /// Panel-local desk area of `tab` at `scroll`, on the Screens tab.
    pub(crate) fn desk_rect(&self, tab: usize, scroll: i32) -> Option<Rect> {
        let rect = self.grids.get(tab)?.desk?;
        Some(rect.offset(0, self.content.y - scroll))
    }

    /// What the panel-local point `local` lands on, with `tab` showing at
    /// `scroll`. Items only count inside the content viewport.
    pub(crate) fn hit(&self, local: (f64, f64), tab: usize, scroll: i32) -> Option<Hit> {
        let fixed = [
            (self.close, Hit::Close),
            (self.share, Hit::Share),
            (self.cancel, Hit::Cancel),
        ];
        if let Some((_, hit)) = fixed.iter().find(|(rect, _)| rect.contains(local)) {
            return Some(*hit);
        }
        if self.toggle_hit.is_some_and(|rect| rect.contains(local)) {
            return Some(Hit::Toggle);
        }
        if let Some(index) = self.tabs.iter().position(|rect| rect.contains(local)) {
            return Some(Hit::Tab(index));
        }
        if !self.content.contains(local) {
            return None;
        }
        let count = self.grids.get(tab)?.items.len();
        (0..count)
            .find(|item| {
                let on_item = self
                    .item_rect(tab, *item, scroll)
                    .is_some_and(|rect| rect.contains(local));
                on_item
                    || self
                        .label_rect(tab, *item, scroll)
                        .is_some_and(|rect| rect.contains(local))
            })
            .map(Hit::Item)
    }
}

#[cfg(test)]
#[path = "geometry_tests.rs"]
mod tests;
