//! Where everything in the source picker sits, in logical pixels.
//!
//! Pure geometry: the panel on its output, the header, the Screens/Windows
//! segments, one card grid per tab, and the footer controls. The painter,
//! the thumbnails and hit testing all read the same numbers, so what is
//! drawn is what a click lands on. Grid item rects are in content space:
//! `x` is panel-local and `y` is measured from the top of the grid before
//! scrolling. [`Layout::item_rect`] places one on the panel.

/// Panel width at scale 1; it shrinks on narrow outputs.
pub(crate) const PANEL_W: i32 = 860;
/// Space kept free around the panel on each output edge.
const MARGIN: i32 = 24;
pub(crate) const PAD_X: i32 = 28;
pub(crate) const PAD_Y: i32 = 24;
/// Vertical gap between the header, tabs, grid, separator and footer.
const SECTION_GAP: i32 = 18;
pub(crate) const HEADER_H: i32 = 44;
pub(crate) const GLYPH: i32 = 32;
const TAB_BAR_PAD: i32 = 4;
const TAB_W: i32 = 96;
const TAB_H: i32 = 32;
const TAB_GAP: i32 = 6;
pub(crate) const GRID_GAP: i32 = 14;
const MAX_COLUMNS: i32 = 3;
const MIN_CARD_W: i32 = 180;
/// Border plus padding between a card's edge and its thumbnail.
pub(crate) const CARD_INSET: i32 = 8;
/// Title and detail lines under the thumbnail.
const CARD_TEXT_H: i32 = 32;
pub(crate) const OPTION_H: i32 = 80;
pub(crate) const FOOTER_H: i32 = 40;
pub(crate) const CHECKBOX: i32 = 16;
const BUTTON_GAP: i32 = 12;
pub(crate) const BUTTON_TEXT: f32 = 14.0;
pub(crate) const LABEL_TEXT: f32 = 13.0;

pub(crate) const CHECKBOX_LABEL: &str = "Allow restoring on future sessions";
pub(crate) const CANCEL: &str = "Cancel";
pub(crate) const SHARE: &str = "Share";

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
}

/// What one grid slot holds: a source card with a thumbnail, or a one-line
/// option card in the column after the monitors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemKind {
    Card,
    Option,
}

/// What a pointer position lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Tab(usize),
    Item(usize),
    Checkbox,
    Cancel,
    Share,
}

pub(crate) struct TabGrid {
    pub(crate) items: Vec<Rect>,
    pub(crate) content_h: i32,
}

pub(crate) struct Layout {
    /// Output-local logical rect of the whole panel.
    pub(crate) panel: Rect,
    pub(crate) glyph: Rect,
    pub(crate) title: Rect,
    pub(crate) subtitle: Rect,
    pub(crate) tab_bar: Option<Rect>,
    pub(crate) tabs: Vec<Rect>,
    /// Panel-local viewport the grid scrolls inside.
    pub(crate) grid: Rect,
    pub(crate) grids: Vec<TabGrid>,
    pub(crate) separator: Rect,
    pub(crate) checkbox: Option<Rect>,
    pub(crate) checkbox_hit: Option<Rect>,
    pub(crate) cancel: Rect,
    pub(crate) share: Rect,
}

impl Layout {
    /// Lays the panel out for an output of `output` logical size. `tabs`
    /// lists each tab's items; more than one tab shows the segments.
    /// `measure` gives a text's width at a font size.
    pub(crate) fn new(
        output: (i32, i32),
        tabs: &[Vec<ItemKind>],
        checkbox: bool,
        measure: &dyn Fn(&str, f32) -> i32,
    ) -> Self {
        let (out_w, out_h) = (output.0.max(1), output.1.max(1));
        let w = (out_w - MARGIN * 2)
            .clamp(out_w.min(320), PANEL_W)
            .min(out_w);
        let inner_w = (w - PAD_X * 2).max(1);
        let columns = ((inner_w + GRID_GAP) / (MIN_CARD_W + GRID_GAP)).clamp(1, MAX_COLUMNS);
        let col_w = ((inner_w - GRID_GAP * (columns - 1)) / columns).max(1);
        let grids: Vec<TabGrid> = tabs
            .iter()
            .map(|items| grid_for(items, columns, col_w))
            .collect();

        let show_tabs = tabs.len() > 1;
        let tabs_h = if show_tabs {
            TAB_H + TAB_BAR_PAD * 2 + SECTION_GAP
        } else {
            0
        };
        let fixed = PAD_Y * 2 + HEADER_H + tabs_h + SECTION_GAP * 3 + 1 + FOOTER_H;
        let content_h = grids.iter().map(|grid| grid.content_h).max().unwrap_or(0);
        let max_h = (out_h - MARGIN * 2).max(out_h.min(240)).min(out_h);
        let grid_h = content_h.min(max_h - fixed).max(0);
        let h = (fixed + grid_h).min(out_h).max(1);
        let panel = Rect::new((out_w - w) / 2, (out_h - h) / 2, w, h);

        let text_x = PAD_X + GLYPH + 14;
        let glyph = Rect::new(PAD_X, PAD_Y + (HEADER_H - GLYPH) / 2, GLYPH, GLYPH);
        let title = Rect::new(text_x, PAD_Y, (w - PAD_X - text_x).max(0), 24);
        let subtitle = Rect::new(text_x, PAD_Y + 27, title.w, 16);

        let mut y = PAD_Y + HEADER_H + SECTION_GAP;
        let (tab_bar, tab_rects) = if show_tabs {
            let bar_w = TAB_BAR_PAD * 2 + TAB_W * 2 + TAB_GAP;
            let bar = Rect::new(PAD_X, y, bar_w, TAB_H + TAB_BAR_PAD * 2);
            let segments = (0..tabs.len().min(2) as i32)
                .map(|i| {
                    Rect::new(
                        PAD_X + TAB_BAR_PAD + i * (TAB_W + TAB_GAP),
                        y + TAB_BAR_PAD,
                        TAB_W,
                        TAB_H,
                    )
                })
                .collect();
            y += tabs_h;
            (Some(bar), segments)
        } else {
            (None, Vec::new())
        };
        let grid = Rect::new(PAD_X, y, inner_w, grid_h);

        let footer_y = h - PAD_Y - FOOTER_H;
        let separator = Rect::new(PAD_X, footer_y - SECTION_GAP - 1, inner_w, 1);
        let share_w = measure(SHARE, BUTTON_TEXT) + 48;
        let share = Rect::new(w - PAD_X - share_w, footer_y, share_w, FOOTER_H);
        let cancel_w = measure(CANCEL, BUTTON_TEXT) + 40;
        let cancel = Rect::new(
            share.x - BUTTON_GAP - cancel_w,
            footer_y,
            cancel_w,
            FOOTER_H,
        );
        let (checkbox, checkbox_hit) = if checkbox {
            let label_w = measure(CHECKBOX_LABEL, LABEL_TEXT);
            let room = (cancel.x - BUTTON_GAP - PAD_X).max(0);
            (
                Some(Rect::new(
                    PAD_X,
                    footer_y + (FOOTER_H - CHECKBOX) / 2,
                    CHECKBOX,
                    CHECKBOX,
                )),
                Some(Rect::new(
                    PAD_X,
                    footer_y,
                    (CHECKBOX + 8 + label_w).min(room),
                    FOOTER_H,
                )),
            )
        } else {
            (None, None)
        };

        Self {
            panel,
            glyph,
            title,
            subtitle,
            tab_bar,
            tabs: tab_rects,
            grid,
            grids,
            separator,
            checkbox,
            checkbox_hit,
            cancel,
            share,
        }
    }

    /// Furthest the grid of `tab` scrolls.
    pub(crate) fn max_scroll(&self, tab: usize) -> i32 {
        self.grids
            .get(tab)
            .map_or(0, |grid| (grid.content_h - self.grid.h).max(0))
    }

    /// Panel-local rect of `item` in `tab` at `scroll`.
    pub(crate) fn item_rect(&self, tab: usize, item: usize, scroll: i32) -> Option<Rect> {
        let rect = self.grids.get(tab)?.items.get(item)?;
        Some(rect.offset(0, self.grid.y - scroll))
    }

    /// What the panel-local point `local` lands on, with `tab` showing at
    /// `scroll`. Grid items only count inside the grid viewport.
    pub(crate) fn hit(&self, local: (f64, f64), tab: usize, scroll: i32) -> Option<Hit> {
        if self.share.contains(local) {
            return Some(Hit::Share);
        }
        if self.cancel.contains(local) {
            return Some(Hit::Cancel);
        }
        if self.checkbox_hit.is_some_and(|rect| rect.contains(local)) {
            return Some(Hit::Checkbox);
        }
        if let Some(index) = self.tabs.iter().position(|rect| rect.contains(local)) {
            return Some(Hit::Tab(index));
        }
        if !self.grid.contains(local) {
            return None;
        }
        let count = self.grids.get(tab)?.items.len();
        (0..count)
            .find(|item| {
                self.item_rect(tab, *item, scroll)
                    .is_some_and(|rect| rect.contains(local))
            })
            .map(Hit::Item)
    }
}

/// The thumbnail box inside a card.
pub(crate) fn card_thumb(card: Rect) -> Rect {
    let w = (card.w - CARD_INSET * 2).max(0);
    Rect::new(card.x + CARD_INSET, card.y + CARD_INSET, w, w * 9 / 16)
}

/// The title and detail lines under a card's thumbnail.
pub(crate) fn card_text(card: Rect) -> Rect {
    let thumb = card_thumb(card);
    Rect::new(
        card.x + CARD_INSET + 4,
        thumb.bottom() + 8,
        (card.w - CARD_INSET * 2 - 8).max(0),
        CARD_TEXT_H,
    )
}

fn card_height(col_w: i32) -> i32 {
    card_thumb(Rect::new(0, 0, col_w, 0)).h + CARD_INSET * 2 + 8 + CARD_TEXT_H
}

/// Cards fill the cells in order; options stack in the cell after them.
fn grid_for(items: &[ItemKind], columns: i32, col_w: i32) -> TabGrid {
    let card_h = card_height(col_w);
    let cards = items.iter().filter(|kind| **kind == ItemKind::Card).count() as i32;
    let options = items.len() as i32 - cards;
    let cells = cards + i32::from(options > 0);
    let rows = (cells + columns - 1) / columns;
    let options_h = options * OPTION_H + (options - 1).max(0) * GRID_GAP;
    let row_h = |row: i32| {
        let last_cell = ((row + 1) * columns).min(cells) - 1;
        let holds_options = options > 0 && last_cell == cells - 1;
        let holds_cards = row * columns < cards;
        let cards_h = if holds_cards { card_h } else { 0 };
        if holds_options {
            cards_h.max(options_h)
        } else {
            cards_h
        }
    };
    let mut row_tops = Vec::with_capacity(rows as usize);
    let mut top = 0;
    for row in 0..rows {
        row_tops.push(top);
        top += row_h(row) + GRID_GAP;
    }
    let content_h = (top - GRID_GAP).max(0);
    let cell = |index: i32| {
        let (row, col) = (index / columns, index % columns);
        (PAD_X + col * (col_w + GRID_GAP), row_tops[row as usize])
    };

    let mut card_index = 0;
    let mut option_index = 0;
    let rects = items
        .iter()
        .map(|kind| match kind {
            ItemKind::Card => {
                let (x, y) = cell(card_index);
                card_index += 1;
                Rect::new(x, y, col_w, card_h)
            }
            ItemKind::Option => {
                let (x, y) = cell(cards);
                let y = y + option_index * (OPTION_H + GRID_GAP);
                option_index += 1;
                Rect::new(x, y, col_w, OPTION_H)
            }
        })
        .collect();
    TabGrid {
        items: rects,
        content_h,
    }
}

#[cfg(test)]
#[path = "geometry_tests.rs"]
mod tests;
