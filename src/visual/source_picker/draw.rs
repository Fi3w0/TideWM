//! Paints the picker panel at the output's scale: the header with the
//! requesting app, the underline tabs, the content (see `draw_content`)
//! and the action bar. Live thumbnails and the window cards' app icons are
//! separate render elements drawn over the boxes this leaves for them.

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::Transform,
};

use super::{
    draw_content, geometry,
    geometry::{Hit, Layout, Rect},
    glyphs,
    icon::{self, AppIcon},
    model::Model,
    paint::{rgb, with_alpha, Canvas, Rgba},
    Preview, Tab,
};

/// The neutral palette of the approved design: no tint anywhere.
pub(super) const PANEL: Rgba = rgb(0x17, 0x17, 0x17);
pub(super) const INNER: Rgba = rgb(0x12, 0x12, 0x12);
pub(super) const THUMB: Rgba = rgb(0x0e, 0x0e, 0x0e);
pub(super) const BAR: Rgba = rgb(0x13, 0x13, 0x13);
pub(super) const BAR_LINE: Rgba = rgb(0x22, 0x22, 0x22);
pub(super) const LINE: Rgba = rgb(0x26, 0x26, 0x26);
pub(super) const TEXT: Rgba = rgb(0xed, 0xed, 0xed);
pub(super) const SECONDARY: Rgba = rgb(0xd4, 0xd4, 0xd4);
pub(super) const MUTED: Rgba = rgb(0xa3, 0xa3, 0xa3);
pub(super) const FAINT: Rgba = rgb(0x8f, 0x8f, 0x8f);
pub(super) const HOVER: Rgba = rgb(0x22, 0x22, 0x22);
pub(super) const HOVER_STRONG: Rgba = rgb(0x26, 0x26, 0x26);
pub(super) const DASH: Rgba = rgb(0x3a, 0x3a, 0x3a);
pub(super) const TILE: Rgba = rgb(0x26, 0x26, 0x26);
const ON_PRIMARY: Rgba = rgb(0x12, 0x12, 0x12);
const PRIMARY_HOVER: Rgba = rgb(0xff, 0xff, 0xff);
const SECONDARY_BUTTON_HOVER: Rgba = rgb(0x2e, 0x2e, 0x2e);
const RADIUS: f32 = 16.0;

/// The requesting application, as the header and the switch name it.
pub(crate) struct Header<'a> {
    pub(crate) title: &'a str,
    pub(crate) subtitle: &'a str,
    pub(crate) app_name: &'a str,
    pub(crate) icon: Option<&'a AppIcon>,
    /// "Remember for <app>", when the switch shows.
    pub(crate) toggle: Option<&'a str>,
}

pub(crate) struct Scene<'a> {
    pub(crate) layout: &'a Layout,
    pub(crate) model: &'a Model,
    pub(crate) header: &'a Header<'a>,
    pub(crate) tabs: &'a [Tab],
    pub(crate) previews: &'a [Preview],
    /// What the primary button says.
    pub(crate) share: &'a str,
}

/// The panel at scale `k`, with its size in buffer pixels.
pub(crate) fn panel(scene: &Scene<'_>, k: f64) -> (MemoryRenderBuffer, (i32, i32)) {
    let layout = scene.layout;
    let (w, h) = (layout.panel.w, layout.panel.h);
    let mut canvas = Canvas::new((w, h), k);
    canvas.fill(Rect::new(0, 0, w, h), RADIUS, PANEL);
    header(&mut canvas, scene);
    tabs(&mut canvas, scene);
    canvas.set_clip(Some(layout.content));
    draw_content::content(&mut canvas, scene);
    canvas.set_clip(None);
    bar(&mut canvas, scene);
    canvas.ring(Rect::new(0, 0, w, h), RADIUS, 1.0, LINE);
    (buffer(&canvas), (canvas.width, canvas.height))
}

pub(super) fn buffer(canvas: &Canvas) -> MemoryRenderBuffer {
    MemoryRenderBuffer::from_slice(
        &canvas.pixels,
        Fourcc::Argb8888,
        (canvas.width, canvas.height),
        1,
        Transform::Normal,
        None,
    )
}

/// The app's icon centered on a neutral tile, or the tile with its initials.
pub(super) fn app_icon(
    canvas: &mut Canvas,
    rect: Rect,
    radius: f32,
    icon: Option<&AppIcon>,
    name: &str,
) {
    // Real icons and the initials share one tile, so every app looks the
    // same size and shape whatever its icon's own padding.
    canvas.fill(rect, radius, TILE);
    match icon {
        Some(icon) => {
            let inset = (rect.w as f32 * 5.0 / 32.0).round() as i32;
            canvas.image(rect.inset(inset), (radius - inset as f32).max(0.0), icon);
        }
        None => {
            let size = (rect.h as f32 * 0.34).round();
            centered(canvas, &icon::initials(name), size, rect, SECONDARY, true);
        }
    }
}

fn header(canvas: &mut Canvas, scene: &Scene<'_>) {
    let layout = scene.layout;
    let font = crate::toast::font();
    let header = scene.header;
    app_icon(canvas, layout.icon, 12.0, header.icon, header.app_name);
    canvas.text(font, header.title, 17.0, layout.title, TEXT, true);
    canvas.text(font, header.subtitle, 13.0, layout.subtitle, MUTED, false);

    let close = layout.close;
    let (fill, ink) = match (scene.model.pressed, scene.model.hovered) {
        (Some(Hit::Close), _) => (Some(HOVER_STRONG), TEXT),
        (_, Some(Hit::Close)) => (Some(HOVER), TEXT),
        _ => (None, MUTED),
    };
    if let Some(fill) = fill {
        canvas.fill(close, 10.0, fill);
    }
    glyphs::close(canvas, Rect::new(close.x + 10, close.y + 10, 16, 16), ink);
}

fn tabs(canvas: &mut Canvas, scene: &Scene<'_>) {
    let layout = scene.layout;
    let Some(line) = layout.tab_line else {
        return;
    };
    let font = crate::toast::font();
    canvas.hline(line.x, line.y, line.w, LINE);
    for (index, rect) in layout.tabs.iter().enumerate() {
        let Some(tab) = scene.tabs.get(index) else {
            continue;
        };
        let on = index == scene.model.active;
        let hovered = scene.model.hovered == Some(Hit::Tab(index));
        let ink = match (on, hovered) {
            (true, _) => TEXT,
            (false, true) => SECONDARY,
            (false, false) => MUTED,
        };
        let name_w = layout.tab_names.get(index).copied().unwrap_or(0);
        let text_h = geometry::TAB_H - 10;
        let name = Rect::new(rect.x, rect.y, name_w + 2, text_h);
        canvas.text(font, tab.label, geometry::TAB_TEXT, name, ink, on);
        let count_x = rect.x + name_w + geometry::COUNT_GAP;
        let count = Rect::new(count_x, rect.y, (rect.right() - count_x).max(0) + 2, text_h);
        canvas.text(
            font,
            &tab.count.to_string(),
            geometry::TAB_TEXT,
            count,
            FAINT,
            false,
        );
        if on {
            canvas.fill(Rect::new(rect.x, line.y - 1, rect.w, 2), 0.0, TEXT);
        }
    }
}

fn bar(canvas: &mut Canvas, scene: &Scene<'_>) {
    let layout = scene.layout;
    let model = scene.model;
    let bar = layout.bar;
    // Square at the top, rounded with the panel at the bottom.
    canvas.fill(Rect::new(0, bar.y - 20, bar.w, bar.h + 20), RADIUS, BAR);
    canvas.fill(Rect::new(0, bar.y - 20, bar.w, 20), 0.0, PANEL);
    canvas.hline(0, bar.y, bar.w, BAR_LINE);

    let font = crate::toast::font();
    if let (Some(rect), Some(hit), Some(label)) =
        (layout.toggle, layout.toggle_hit, scene.header.toggle)
    {
        let hovered = model.hovered == Some(Hit::Toggle);
        switch(canvas, rect, model.remember, hovered);
        let x = rect.right() + 10;
        let label_rect = Rect::new(x, hit.y, (hit.right() - x).max(0), hit.h);
        canvas.text(
            font,
            label,
            geometry::LABEL_TEXT,
            label_rect,
            SECONDARY,
            false,
        );
    }

    let cancel = layout.cancel;
    let fill = match (model.pressed, model.hovered) {
        (Some(Hit::Cancel), _) => HOVER,
        (_, Some(Hit::Cancel)) => SECONDARY_BUTTON_HOVER,
        _ => HOVER_STRONG,
    };
    canvas.fill(cancel, 10.0, fill);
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
    let (fill, ink) = match (enabled, model.pressed, model.hovered) {
        (false, ..) => (with_alpha(TEXT, 0.28), with_alpha(ON_PRIMARY, 0.8)),
        (true, Some(Hit::Share), _) => (SECONDARY, ON_PRIMARY),
        (true, _, Some(Hit::Share)) => (PRIMARY_HOVER, ON_PRIMARY),
        _ => (TEXT, ON_PRIMARY),
    };
    canvas.fill(share, 10.0, fill);
    let text = Rect::new(share.x + 20, share.y, (share.w - 40).max(0), share.h);
    centered(canvas, scene.share, geometry::BUTTON_TEXT, text, ink, true);
}

/// The remember switch: a light track with a dark knob at the right when
/// on, a dark track with a grey knob at the left when off.
fn switch(canvas: &mut Canvas, rect: Rect, on: bool, hovered: bool) {
    let (track, knob, knob_x) = if on {
        (
            if hovered { PRIMARY_HOVER } else { TEXT },
            PANEL,
            rect.right() - 17,
        )
    } else {
        (
            if hovered { rgb(0x45, 0x45, 0x45) } else { DASH },
            MUTED,
            rect.x + 3,
        )
    };
    canvas.fill(rect, (rect.h / 2) as f32, track);
    canvas.fill(Rect::new(knob_x, rect.y + 3, 14, 14), 7.0, knob);
}

/// One line of text centered in `rect`, cut to fit.
pub(super) fn centered(
    canvas: &mut Canvas,
    text: &str,
    size: f32,
    rect: Rect,
    color: Rgba,
    bold: bool,
) {
    let font = crate::toast::font();
    let width = super::paint::measure(font, text, size).min(rect.w);
    let x = rect.x + (rect.w - width) / 2;
    canvas.text(
        font,
        text,
        size,
        Rect::new(x, rect.y, rect.right() - x, rect.h),
        color,
        bold,
    );
}
