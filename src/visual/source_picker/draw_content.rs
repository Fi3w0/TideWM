//! Paints the picker's content: the Screens desk with its monitors and the
//! region and virtual screen buttons, or the Windows card grid. Also the small badges
//! that put each window card's app icon over its live thumbnail.

use smithay::backend::renderer::element::memory::MemoryRenderBuffer;

use super::{
    draw::{self, Scene, DASH, FAINT, HOVER, INNER, PANEL, SECONDARY, TEXT, THUMB},
    geometry::{self, card_text, card_thumb, Hit, ItemKind, Rect},
    glyphs,
    icon::AppIcon,
    paint::Canvas,
    Entry, Preview,
};

const UNAVAILABLE: &str = "Preview unavailable";

pub(super) fn content(canvas: &mut Canvas, scene: &Scene<'_>) {
    let layout = scene.layout;
    let model = scene.model;
    let Some(tab) = scene.tabs.get(model.active) else {
        return;
    };
    let scroll = model.scroll();
    if let Some(desk) = layout.desk_rect(model.active, scroll) {
        canvas.fill(desk, 12.0, INNER);
    }
    for (index, entry) in tab.entries.iter().enumerate() {
        let Some(rect) = layout.item_rect(model.active, index, scroll) else {
            continue;
        };
        if rect
            .inset(-geometry::RING_ROOM)
            .intersect(&layout.content)
            .is_none()
        {
            continue;
        }
        let state = State {
            selected: model.selection() == Some(index),
            hovered: model.hovered == Some(Hit::Item(index)),
            preview: scene.previews.get(entry.choice).copied(),
        };
        match entry.kind {
            ItemKind::Monitor(_) => {
                let label = layout.label_rect(model.active, index, scroll);
                monitor(canvas, entry, rect, label, state);
            }
            ItemKind::Virtual => dashed_button(canvas, entry, rect, state, glyphs::plus),
            ItemKind::Region => dashed_button(canvas, entry, rect, state, glyphs::region),
            ItemKind::Card => card(canvas, entry, rect, state),
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    selected: bool,
    hovered: bool,
    preview: Option<Preview>,
}

/// The selection ring: 2 px, 3 px outside the item.
fn ring(canvas: &mut Canvas, rect: Rect, radius: f32, color: [f32; 4]) {
    let room = geometry::RING_ROOM;
    canvas.ring(rect.inset(-room), radius + room as f32, 2.0, color);
}

fn monitor(canvas: &mut Canvas, entry: &Entry, rect: Rect, label: Option<Rect>, state: State) {
    canvas.fill(rect, 8.0, THUMB);
    if state.preview == Some(Preview::Unavailable) {
        unavailable(canvas, rect);
    }
    if state.selected {
        ring(canvas, rect, 8.0, TEXT);
    } else if state.hovered {
        ring(canvas, rect, 8.0, DASH);
    }
    let Some(label) = label else {
        return;
    };
    let font = crate::toast::font();
    let ink = if state.selected || state.hovered {
        TEXT
    } else {
        SECONDARY
    };
    let used = canvas.text(font, &entry.title, 13.0, label, ink, true);
    let x = label.x + used + 8;
    if x < label.right() {
        let detail = Rect::new(x, label.y, label.right() - x, label.h);
        canvas.text(font, &entry.detail, 12.0, detail, FAINT, false);
    }
}

/// A dashed button under the desk with its glyph: the virtual screen or a
/// part of a screen.
fn dashed_button(
    canvas: &mut Canvas,
    entry: &Entry,
    rect: Rect,
    state: State,
    glyph: fn(&mut Canvas, Rect, [f32; 4]),
) {
    if state.selected || state.hovered {
        canvas.fill(rect, 10.0, HOVER);
    }
    if state.selected {
        ring(canvas, rect, 10.0, TEXT);
    } else {
        canvas.dashed_ring(rect, 10.0, 4.0, 3.0, DASH);
    }
    let ink = if state.selected { TEXT } else { SECONDARY };
    glyph(canvas, Rect::new(rect.x + 12, rect.y + 12, 16, 16), ink);
    let x = rect.x + 38;
    let label = Rect::new(x, rect.y, (rect.right() - 16 - x).max(0), rect.h);
    canvas.text(
        crate::toast::font(),
        &entry.title,
        geometry::VIRTUAL_TEXT,
        label,
        ink,
        false,
    );
}

fn card(canvas: &mut Canvas, entry: &Entry, rect: Rect, state: State) {
    if state.selected || state.hovered {
        canvas.fill(rect, 12.0, HOVER);
    }
    if state.selected {
        ring(canvas, rect, 12.0, TEXT);
    }
    let thumb = card_thumb(rect);
    canvas.fill(thumb, 8.0, THUMB);
    if state.preview == Some(Preview::Unavailable) {
        unavailable(canvas, thumb);
    }
    let font = crate::toast::font();
    let (title, app) = card_text(rect);
    canvas.text(font, &entry.title, 13.0, title, TEXT, true);
    canvas.text(font, &entry.detail, 12.0, app, FAINT, false);
}

/// In place of a live preview: a quiet note, and the card still works.
fn unavailable(canvas: &mut Canvas, rect: Rect) {
    let line = Rect::new(rect.x, rect.y + (rect.h - 16) / 2, rect.w, 16);
    draw::centered(canvas, UNAVAILABLE, 12.0, line, FAINT, false);
}

/// A window card's app icon with its 2 px ring in the panel color, at
/// scale `k`: drawn over the card's thumbnail, so a buffer of its own.
pub(crate) fn badge(
    icon: Option<&AppIcon>,
    name: &str,
    k: f64,
) -> (MemoryRenderBuffer, (i32, i32)) {
    let side = geometry::CARD_ICON + 4;
    let mut canvas = Canvas::new((side, side), k);
    canvas.fill(Rect::new(0, 0, side, side), 11.0, PANEL);
    draw::app_icon(
        &mut canvas,
        Rect::new(2, 2, side - 4, side - 4),
        9.0,
        icon,
        name,
    );
    (draw::buffer(&canvas), (canvas.width, canvas.height))
}
