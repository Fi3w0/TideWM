//! Paints the picker panel: header, segments, cards, option cards and the
//! footer, at the output's scale. Live thumbnails are separate render
//! elements drawn over the boxes this leaves for them.

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::Transform,
};

use super::{
    geometry::{self, card_text, card_thumb, Hit, ItemKind, Layout, Rect},
    glyphs,
    model::Model,
    paint::{self, rgb, with_alpha, Canvas, Rgba},
    Entry, Preview, Tab,
};
use crate::screencast::chooser::{VIRTUAL, WINDOW};

/// Palette: the rice's ink and cyan, as before, with the mockup's muted
/// text and line colors.
const BG: Rgba = [10.0 / 255.0, 15.0 / 255.0, 20.0 / 255.0, 240.0 / 255.0];
const TEXT: Rgba = rgb(228, 237, 242);
const MUTED: Rgba = rgb(143, 163, 175);
const CYAN: Rgba = rgb(140, 199, 220);
const CYAN_TINT: Rgba = with_alpha(CYAN, 0.12);
const HOVER_TINT: Rgba = [1.0, 1.0, 1.0, 18.0 / 255.0];
const BORDER: Rgba = rgb(34, 50, 60);
const SEPARATOR: Rgba = rgb(28, 42, 51);
const TAB_BAR: Rgba = rgb(18, 28, 35);
const TAB_ON: Rgba = rgb(31, 52, 64);
const THUMB_BG: Rgba = rgb(15, 27, 34);
const BUTTON_BORDER: Rgba = rgb(43, 62, 73);
const ON_ACCENT: Rgba = rgb(7, 16, 22);

pub(crate) struct Scene<'a> {
    pub(crate) layout: &'a Layout,
    pub(crate) model: &'a Model,
    pub(crate) heading: &'a str,
    pub(crate) tabs: &'a [Tab],
    pub(crate) previews: &'a [Preview],
}

/// The panel at scale `k`, with its size in buffer pixels.
pub(crate) fn panel(scene: &Scene<'_>, k: f64) -> (MemoryRenderBuffer, (i32, i32)) {
    let layout = scene.layout;
    let size = (layout.panel.w, layout.panel.h);
    let mut canvas = Canvas::new(size, k);
    let font = crate::toast::font();
    let whole = Rect::new(0, 0, size.0, size.1);
    canvas.fill(whole, 14.0, BG);
    canvas.ring(whole, 14.0, 1.0, BORDER);

    glyphs::cast(&mut canvas, layout.glyph, CYAN);
    canvas.text(font, scene.heading, 20.0, layout.title, TEXT, true);
    canvas.text(
        font,
        "Select a source to share.",
        13.0,
        layout.subtitle,
        MUTED,
        false,
    );

    if let Some(bar) = layout.tab_bar {
        canvas.fill(bar, 10.0, TAB_BAR);
        for (index, rect) in layout.tabs.iter().enumerate() {
            let on = index == scene.model.active;
            if on {
                canvas.fill(*rect, 7.0, TAB_ON);
            } else if scene.model.hovered == Some(Hit::Tab(index)) {
                canvas.fill(*rect, 7.0, HOVER_TINT);
            }
            let label = scene.tabs.get(index).map_or("", |tab| tab.label);
            centered(
                &mut canvas,
                label,
                13.0,
                *rect,
                if on { TEXT } else { MUTED },
                on,
            );
        }
    }

    if let Some(tab) = scene.tabs.get(scene.model.active) {
        canvas.set_clip(Some(layout.grid));
        for (index, entry) in tab.entries.iter().enumerate() {
            let Some(rect) = layout.item_rect(scene.model.active, index, scene.model.scroll())
            else {
                continue;
            };
            if rect.intersect(&layout.grid).is_none() {
                continue;
            }
            let selected = scene.model.selection() == Some(index);
            let hovered = scene.model.hovered == Some(Hit::Item(index));
            match entry.kind {
                ItemKind::Card => {
                    let preview = scene.previews.get(entry.choice).copied();
                    card(&mut canvas, entry, rect, selected, hovered, preview);
                }
                ItemKind::Option => option(&mut canvas, entry, rect, selected, hovered),
            }
        }
        canvas.set_clip(None);
    }

    canvas.fill(layout.separator, 0.0, SEPARATOR);
    footer(&mut canvas, scene);

    let buffer = MemoryRenderBuffer::from_slice(
        &canvas.pixels,
        Fourcc::Argb8888,
        (canvas.width, canvas.height),
        1,
        Transform::Normal,
        None,
    );
    (buffer, (canvas.width, canvas.height))
}

fn centered(canvas: &mut Canvas, text: &str, size: f32, rect: Rect, color: Rgba, bold: bool) {
    let width = super::paint::measure(crate::toast::font(), text, size).min(rect.w);
    let x = rect.x + (rect.w - width) / 2;
    canvas.text(
        crate::toast::font(),
        text,
        size,
        Rect::new(x, rect.y, rect.w - (x - rect.x), rect.h),
        color,
        bold,
    );
}

fn card(
    canvas: &mut Canvas,
    entry: &Entry,
    rect: Rect,
    selected: bool,
    hovered: bool,
    preview: Option<Preview>,
) {
    if selected {
        canvas.fill(rect, 11.0, CYAN_TINT);
        canvas.ring(rect, 11.0, 2.0, CYAN);
    } else if hovered {
        canvas.fill(rect, 11.0, HOVER_TINT);
    }
    let thumb = card_thumb(rect);
    canvas.fill(thumb, 8.0, THUMB_BG);
    if preview == Some(Preview::Unavailable) {
        unavailable(canvas, entry.source_type, thumb);
    }

    let font = crate::toast::font();
    let text = card_text(rect);
    let check = 16;
    let title_w = if selected { text.w - check - 8 } else { text.w };
    canvas.text(
        font,
        &entry.title,
        13.0,
        Rect::new(text.x, text.y, title_w.max(0), 17),
        TEXT,
        true,
    );
    canvas.text(
        font,
        &entry.detail,
        11.0,
        Rect::new(text.x, text.y + 18, text.w, 14),
        MUTED,
        false,
    );
    if selected {
        let mark = Rect::new(text.x + text.w - check, text.y, check, check);
        glyphs::check(canvas, mark, 2.4, CYAN);
    }
}

/// The type icon and a note, in place of a live preview.
fn unavailable(canvas: &mut Canvas, source_type: u32, thumb: Rect) {
    let icon = Rect::new(
        thumb.x + (thumb.w - 24) / 2,
        thumb.y + thumb.h / 2 - 22,
        24,
        24,
    );
    if source_type == WINDOW {
        glyphs::window(canvas, icon, MUTED);
    } else {
        glyphs::monitor(canvas, icon, MUTED);
    }
    centered(
        canvas,
        "Preview unavailable",
        11.0,
        Rect::new(thumb.x, icon.bottom() + 6, thumb.w, 14),
        MUTED,
        false,
    );
}

fn option(canvas: &mut Canvas, entry: &Entry, rect: Rect, selected: bool, hovered: bool) {
    if selected {
        canvas.fill(rect, 11.0, CYAN_TINT);
        canvas.ring(rect, 11.0, 2.0, CYAN);
    } else {
        if hovered {
            canvas.fill(rect, 11.0, HOVER_TINT);
        }
        canvas.ring(rect, 11.0, 1.0, BORDER);
    }
    let inner = rect.inset(15);
    let icon = Rect::new(inner.x, inner.y, 20, 20);
    if entry.source_type == VIRTUAL {
        glyphs::virtual_screen(canvas, icon, CYAN);
    }
    let font = crate::toast::font();
    let text_x = icon.x + 20 + 12;
    let text_w = (inner.x + inner.w - text_x).max(0);
    canvas.text(
        font,
        &entry.title,
        13.0,
        Rect::new(text_x, inner.y, text_w, 17),
        TEXT,
        true,
    );
    let (first, rest) = wrap(&entry.detail, |text| {
        paint::measure(font, text, 11.0) <= text_w
    });
    for (line, y) in [(first, inner.y + 20), (rest, inner.y + 35)] {
        canvas.text(
            font,
            line,
            11.0,
            Rect::new(text_x, y, text_w, 15),
            MUTED,
            false,
        );
    }
}

/// Splits `text` after the most whole words that `fits`; the rest goes on
/// the next line (cut with an ellipsis when it is still too long).
fn wrap(text: &str, fits: impl Fn(&str) -> bool) -> (&str, &str) {
    if fits(text) {
        return (text, "");
    }
    let mut split = None;
    for (at, _) in text.match_indices(' ') {
        if !fits(&text[..at]) {
            break;
        }
        split = Some(at);
    }
    split.map_or((text, ""), |at| (&text[..at], text[at..].trim_start()))
}

fn footer(canvas: &mut Canvas, scene: &Scene<'_>) {
    let layout = scene.layout;
    let model = scene.model;
    let font = crate::toast::font();
    if let (Some(rect), Some(hit)) = (layout.checkbox, layout.checkbox_hit) {
        glyphs::checkbox(canvas, rect, model.remember, [CYAN, ON_ACCENT, MUTED]);
        let label_x = rect.x + rect.w + 8;
        canvas.text(
            font,
            geometry::CHECKBOX_LABEL,
            geometry::LABEL_TEXT,
            Rect::new(label_x, hit.y, (hit.x + hit.w - label_x).max(0), hit.h),
            MUTED,
            false,
        );
    }

    let cancel = layout.cancel;
    if model.hovered == Some(Hit::Cancel) {
        canvas.fill(cancel, 9.0, HOVER_TINT);
    }
    canvas.ring(cancel, 9.0, 1.0, BUTTON_BORDER);
    centered(
        canvas,
        geometry::CANCEL,
        geometry::BUTTON_TEXT,
        cancel,
        TEXT,
        false,
    );

    let share = layout.share;
    let enabled = model.selection().is_some();
    let fill = match (enabled, model.hovered == Some(Hit::Share)) {
        (false, _) => with_alpha(CYAN, 0.35),
        (true, true) => rgb(166, 214, 231),
        (true, false) => CYAN,
    };
    canvas.fill(share, 9.0, fill);
    centered(
        canvas,
        geometry::SHARE,
        geometry::BUTTON_TEXT,
        share,
        ON_ACCENT,
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wrap_breaks_after_the_last_word_that_fits() {
        let fits = |text: &str| text.len() <= 12;
        assert_eq!(wrap("short", fits), ("short", ""));
        assert_eq!(
            wrap("Creates an extra screen", fits),
            ("Creates an", "extra screen")
        );
        assert_eq!(
            wrap("Unbreakablelongword here", fits),
            ("Unbreakablelongword here", "")
        );
    }
}
