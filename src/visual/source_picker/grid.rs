//! The content view of each picker tab: the Screens desk with its
//! virtual screen button, and the Windows card grid, plus the parts of a
//! card. Same coordinates as [`super::geometry`]: `x` panel-local, `y`
//! from the top of the content view before scrolling.

use super::{
    desk,
    geometry::{
        ItemKind, Rect, TabGrid, CARD_H, CARD_ICON, CARD_PAD, DESK_H, GAP, GRID_GAP, MAX_COLUMNS,
        MIN_CARD_W, PAD, RING_ROOM, THUMB_H, VIRTUAL_H, VIRTUAL_LABEL, VIRTUAL_TEXT,
    },
};

/// The thumbnail box inside a window card.
pub(crate) fn card_thumb(card: Rect) -> Rect {
    Rect::new(
        card.x + CARD_PAD,
        card.y + CARD_PAD,
        (card.w - CARD_PAD * 2).max(0),
        THUMB_H,
    )
}

/// The app icon that overlaps a card thumbnail's bottom-left corner.
pub(crate) fn card_icon(card: Rect) -> Rect {
    let thumb = card_thumb(card);
    Rect::new(
        thumb.x + 8,
        thumb.bottom() - CARD_ICON / 2,
        CARD_ICON,
        CARD_ICON,
    )
}

/// The title and app name lines of a card, right of its icon.
pub(crate) fn card_text(card: Rect) -> (Rect, Rect) {
    let thumb = card_thumb(card);
    let x = card_icon(card).right() + 10;
    let w = (card.right() - 12 - x).max(0);
    let title = Rect::new(x, thumb.bottom() + 6, w, 18);
    (title, Rect::new(x, title.bottom(), w, 16))
}

pub(super) fn columns_for(inner_w: i32) -> (i32, i32) {
    let columns = ((inner_w + GRID_GAP) / (MIN_CARD_W + GRID_GAP)).clamp(1, MAX_COLUMNS);
    let col_w = ((inner_w - GRID_GAP * (columns - 1)) / columns).max(1);
    (columns, col_w)
}

/// How tall a tab's content wants to be.
pub(super) fn natural_height(items: &[ItemKind], inner_w: i32) -> i32 {
    let has_desk = items
        .iter()
        .any(|kind| matches!(kind, ItemKind::Monitor(_)));
    let has_virtual = items.contains(&ItemKind::Virtual);
    let cards = items.iter().filter(|kind| **kind == ItemKind::Card).count() as i32;
    let mut h = 0;
    if has_desk {
        h += DESK_H;
    }
    if has_virtual {
        // Room for its ring below, and above too without a desk.
        h += if has_desk { GAP } else { RING_ROOM } + VIRTUAL_H + RING_ROOM;
    }
    if cards > 0 {
        let (columns, _) = columns_for(inner_w);
        let rows = (cards + columns - 1) / columns;
        h += rows * CARD_H + (rows - 1) * GRID_GAP + RING_ROOM * 2;
    }
    h
}

/// The desk takes what the virtual button leaves of the content; cards
/// fill the grid in rows.
pub(super) fn grid_for(
    items: &[ItemKind],
    inner_w: i32,
    content_h: i32,
    measure: &dyn Fn(&str, f32) -> i32,
) -> TabGrid {
    let monitors: Vec<Rect> = items
        .iter()
        .filter_map(|kind| match kind {
            ItemKind::Monitor(rect) => Some(*rect),
            _ => None,
        })
        .collect();
    let has_virtual = items.contains(&ItemKind::Virtual);
    let below = if has_virtual {
        GAP + VIRTUAL_H + RING_ROOM
    } else {
        0
    };
    let desk =
        (!monitors.is_empty()).then(|| Rect::new(PAD, 0, inner_w, (content_h - below).max(40)));
    let mut placed = desk
        .map(|area| desk::arrange(area, &monitors))
        .unwrap_or_default()
        .into_iter();
    let virtual_y = desk.map_or(RING_ROOM, |area| area.bottom() + GAP);
    let virtual_w = 12 + 16 + 10 + measure(VIRTUAL_LABEL, VIRTUAL_TEXT) + 16;

    let (columns, col_w) = columns_for(inner_w);
    let mut card = 0;
    let mut content_bottom = desk.map_or(0, |area| area.bottom());
    let (mut rects, mut labels) = (Vec::new(), Vec::new());
    for kind in items {
        let (rect, label) = match kind {
            ItemKind::Monitor(_) => {
                let (screen, label) = placed.next().unwrap_or_default();
                (screen, Some(label))
            }
            ItemKind::Virtual => (
                Rect::new(PAD, virtual_y, virtual_w.min(inner_w), VIRTUAL_H),
                None,
            ),
            ItemKind::Card => {
                let (row, column) = (card / columns, card % columns);
                card += 1;
                let rect = Rect::new(
                    PAD + column * (col_w + GRID_GAP),
                    RING_ROOM + row * (CARD_H + GRID_GAP),
                    col_w,
                    CARD_H,
                );
                (rect, None)
            }
        };
        content_bottom = content_bottom.max(rect.bottom() + RING_ROOM);
        rects.push(rect);
        labels.push(label);
    }
    TabGrid {
        items: rects,
        labels,
        desk,
        content_h: content_bottom,
    }
}
