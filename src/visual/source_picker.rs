//! TideWM's compositor-owned screen-share source picker.
//!
//! The portal method runs on the D-Bus thread, while this UI and all window
//! inspection stay on the compositor thread. A bounded response channel is
//! the only value crossing that boundary.
//!
//! The panel is CPU-composited (same technique as `toast.rs`): one
//! in-memory buffer at the output's scale, rebuilt on state changes, over a
//! soft shadow and a dim on every output. A header names the requesting
//! app with its own icon, underline tabs split Screens from Windows when
//! the request allows both, Screens shows the monitors as they sit on the
//! desk and Windows a grid of cards, and an action bar holds the remember
//! switch, Cancel and a Share button naming the choice. Live thumbnails
//! and the cards' app icons are render elements of their own over the
//! panel. Input is modal: clicks, motion and keys are consumed here, never
//! leaked to a client. The compositor side (opening it, routing input,
//! feeding thumbnails, the fade) lives in `screencast::picker`.

mod desk;
mod draw;
mod draw_content;
mod geometry;
mod glyphs;
mod grid;
pub(crate) mod icon;
mod model;
mod paint;
mod shadow;
mod thumb;

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};

use smithay::{
    backend::renderer::{
        element::{
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            solid::{SolidColorBuffer, SolidColorRenderElement},
            Kind,
        },
        gles::{GlesRenderer, GlesTexProgram},
    },
    desktop::Window,
    input::keyboard::Keysym,
    utils::{Logical, Rectangle},
};

use crate::{
    backend::udev::OutputRenderElements,
    screencast::{
        chooser::{MONITOR, VIRTUAL},
        ScreencastFrame, ScreencastSource, SourceChoice,
    },
};
use geometry::{ItemKind, Layout, Rect, TabSpec};
use icon::AppIcon;
use model::{Key, Model, Outcome};
use thumb::ScreenThumb;

/// How dark the desktop gets behind the picker, on every output.
const DIM: f32 = 0.55;
const SUBTITLE: &str = "Pick a screen or a window. Nothing is shared until you press Share.";
/// Longest app name the header and switch keep; drawing cuts it to fit.
const MAX_NAME: usize = 256;

/// What the picker shows about one source, worked out by the compositor.
pub(crate) struct CardText {
    pub(crate) title: String,
    /// "W × H · R Hz" for a monitor, the app's name for a window.
    pub(crate) detail: String,
    /// A window's app icon.
    pub(crate) icon: Option<Arc<AppIcon>>,
    /// A monitor's place in the output layout.
    pub(crate) desk: Option<Rectangle<i32, Logical>>,
}

/// Everything the picker shows besides the sources themselves.
pub(crate) struct PickerSetup {
    pub(crate) output_name: String,
    pub(crate) output_geometry: Rectangle<i32, Logical>,
    pub(crate) scale: f64,
    /// The requesting application's name (already with its fallback).
    pub(crate) app_name: String,
    pub(crate) app_icon: Option<Arc<AppIcon>>,
    /// Show the remember switch, and whether it starts on.
    pub(crate) persist: bool,
    pub(crate) remember: bool,
}

/// Whether a source's live preview could be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preview {
    Pending,
    Live,
    Unavailable,
}

pub(crate) struct Entry {
    choice: usize,
    kind: ItemKind,
    title: String,
    detail: String,
    icon: Option<Arc<AppIcon>>,
}

pub(crate) struct Tab {
    label: &'static str,
    /// Sources counted in the tab's name: monitors or windows.
    count: usize,
    entries: Vec<Entry>,
}

/// What the compositor does after the picker handled an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickerAction {
    None,
    Redraw,
    Share,
    Cancel,
}

/// A memory buffer with its size in pixels.
type Pixels = (MemoryRenderBuffer, (i32, i32));

static NEXT_SERIAL: AtomicU64 = AtomicU64::new(1);

pub(crate) struct SourcePicker {
    serial: u64,
    opened: Instant,
    output_name: String,
    output_loc: (i32, i32),
    scale: f64,
    title: String,
    app_name: String,
    app_icon: Option<Arc<AppIcon>>,
    toggle: Option<String>,
    share: String,
    choices: Vec<SourceChoice>,
    tabs: Vec<Tab>,
    layout: Layout,
    model: Model,
    previews: Vec<Preview>,
    screens: HashMap<usize, ScreenThumb>,
    panel: Pixels,
    /// The shadow and the panel-local rect it covers.
    shadow: (Pixels, Rect),
    /// Window cards' icon badges at `scale`, by choice.
    badges: HashMap<usize, Pixels>,
    dims: HashMap<String, SolidColorBuffer>,
    response: Option<mpsc::SyncSender<Option<SourceChoice>>>,
}

impl SourcePicker {
    pub(crate) fn new(
        setup: PickerSetup,
        choices: Vec<SourceChoice>,
        texts: Vec<CardText>,
        response: mpsc::SyncSender<Option<SourceChoice>>,
    ) -> Self {
        let tabs = build_tabs(&choices, texts);
        let app_name = crate::text::bounded_text(setup.app_name.trim(), MAX_NAME);
        let toggle = setup.persist.then(|| format!("Remember for {app_name}"));
        let specs: Vec<TabSpec<'_>> = tabs
            .iter()
            .map(|tab| TabSpec {
                label: tab.label,
                count: tab.count,
                items: tab.entries.iter().map(|entry| entry.kind).collect(),
            })
            .collect();
        let font = crate::toast::font();
        let geometry = setup.output_geometry;
        let layout = Layout::new(
            (geometry.size.w, geometry.size.h),
            &specs,
            toggle.as_deref(),
            &|text, size| paint::measure(font, text, size),
        );
        let model = Model::new(tabs.len(), setup.persist, setup.remember);
        let shadow = shadow::build((layout.panel.w, layout.panel.h));
        let previews = vec![Preview::Pending; choices.len()];
        let mut picker = Self {
            serial: NEXT_SERIAL.fetch_add(1, Ordering::Relaxed),
            opened: Instant::now(),
            output_name: setup.output_name,
            output_loc: (geometry.loc.x, geometry.loc.y),
            scale: setup.scale,
            title: format!("{app_name} wants to record your screen"),
            app_name,
            app_icon: setup.app_icon,
            toggle,
            share: String::new(),
            choices,
            tabs,
            layout,
            model,
            previews,
            screens: HashMap::new(),
            panel: (MemoryRenderBuffer::default(), (1, 1)),
            shadow,
            badges: HashMap::new(),
            dims: HashMap::new(),
            response: Some(response),
        };
        picker.rebuild();
        picker
    }

    pub(crate) fn output_name(&self) -> &str {
        &self.output_name
    }

    /// Tells pickers apart, so a refresh timer only serves its own.
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    /// When the picker opened, for its fade.
    pub(crate) fn opened(&self) -> Instant {
        self.opened
    }

    fn rebuild(&mut self) {
        self.share = self.share_label();
        let font = crate::toast::font();
        let cancel = paint::measure(font, geometry::CANCEL, geometry::BUTTON_TEXT);
        let share = paint::measure(font, &self.share, geometry::BUTTON_TEXT);
        self.layout.fit_buttons(cancel, share);
        let header = draw::Header {
            title: &self.title,
            subtitle: SUBTITLE,
            app_name: &self.app_name,
            icon: self.app_icon.as_deref(),
            toggle: self.toggle.as_deref(),
        };
        let scene = draw::Scene {
            layout: &self.layout,
            model: &self.model,
            header: &header,
            tabs: &self.tabs,
            previews: &self.previews,
            share: &self.share,
        };
        self.panel = draw::panel(&scene, self.scale);
    }

    /// "Share <what>" for the selection, or "Share" with nothing selected.
    fn share_label(&self) -> String {
        let entry = self
            .tabs
            .get(self.model.active)
            .zip(self.model.selection())
            .and_then(|(tab, index)| tab.entries.get(index));
        match entry {
            Some(entry) if entry.kind == ItemKind::Virtual => "Share virtual screen".to_string(),
            Some(entry) => crate::text::bounded_prefixed("Share ", &entry.title, MAX_NAME),
            None => "Share".to_string(),
        }
    }

    fn apply(&mut self, outcome: Outcome) -> PickerAction {
        match outcome {
            Outcome::Unchanged => PickerAction::None,
            Outcome::Redraw => {
                self.rebuild();
                PickerAction::Redraw
            }
            Outcome::Share => PickerAction::Share,
            Outcome::Cancel => PickerAction::Cancel,
        }
    }

    fn to_local(&self, global: (f64, f64)) -> Option<(f64, f64)> {
        let panel = self.layout.panel;
        let local = (
            global.0 - (self.output_loc.0 + panel.x) as f64,
            global.1 - (self.output_loc.1 + panel.y) as f64,
        );
        Rect::new(0, 0, panel.w, panel.h)
            .contains(local)
            .then_some(local)
    }

    pub(crate) fn key(&mut self, keysym: Keysym) -> PickerAction {
        let key = match keysym {
            Keysym::Up => Key::Up,
            Keysym::Down => Key::Down,
            Keysym::Left => Key::Left,
            Keysym::Right => Key::Right,
            Keysym::Tab | Keysym::ISO_Left_Tab => Key::Tab,
            Keysym::Return | Keysym::KP_Enter => Key::Enter,
            Keysym::Escape => Key::Escape,
            Keysym::space => Key::Space,
            _ => Key::Other,
        };
        let outcome = self.model.key(&self.layout, key);
        self.apply(outcome)
    }

    pub(crate) fn pointer_motion(&mut self, global: (f64, f64)) -> PickerAction {
        let outcome = self.model.hover(&self.layout, self.to_local(global));
        self.apply(outcome)
    }

    pub(crate) fn press(&mut self, global: (f64, f64), now: Instant) -> PickerAction {
        let outcome = self.model.press(&self.layout, self.to_local(global), now);
        self.apply(outcome)
    }

    pub(crate) fn release(&mut self, global: (f64, f64)) -> PickerAction {
        let outcome = self.model.release(&self.layout, self.to_local(global));
        self.apply(outcome)
    }

    pub(crate) fn wheel(&mut self, amount: f64) -> PickerAction {
        let outcome = self.model.wheel(&self.layout, amount);
        self.apply(outcome)
    }

    /// Answers the portal: the selected source when `accepted`, with the
    /// switch deciding whether it is remembered. The picker can still be
    /// drawn afterwards, to fade out.
    pub(crate) fn finish(&mut self, accepted: bool) {
        let choice = accepted
            .then(|| self.selected_choice())
            .flatten()
            .and_then(|index| self.choices.get(index).cloned())
            .map(|mut choice| {
                if self.model.toggle {
                    choice.remember = self.model.remember;
                }
                choice
            });
        if let Some(response) = self.response.take() {
            let _ = response.send(choice);
        }
    }

    fn selected_choice(&self) -> Option<usize> {
        let tab = self.tabs.get(self.model.active)?;
        Some(tab.entries.get(self.model.selection()?)?.choice)
    }

    /// Each visible source with a preview in the showing tab: its choice,
    /// kind, output-local item rect and the content clip.
    fn visible_cards(&self) -> Vec<(usize, ItemKind, Rect, Rect)> {
        let Some(tab) = self.tabs.get(self.model.active) else {
            return Vec::new();
        };
        let origin = (self.layout.panel.x, self.layout.panel.y);
        let clip = self.layout.content.offset(origin.0, origin.1);
        tab.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.kind != ItemKind::Virtual)
            .filter_map(|(index, entry)| {
                let rect = self
                    .layout
                    .item_rect(self.model.active, index, self.model.scroll())?
                    .offset(origin.0, origin.1);
                thumb_box(entry.kind, rect).intersect(&clip)?;
                Some((entry.choice, entry.kind, rect, clip))
            })
            .collect()
    }

    /// Window ids of the cards on screen, for the compositor to look up.
    pub(crate) fn visible_windows(&self) -> Vec<(usize, u64)> {
        self.visible_cards()
            .into_iter()
            .filter_map(|(choice, ..)| match self.choices[choice].source {
                ScreencastSource::Window(id) => Some((choice, id)),
                _ => None,
            })
            .collect()
    }

    /// Output names of the monitors on screen.
    pub(crate) fn visible_screens(&self) -> Vec<(usize, String)> {
        self.visible_cards()
            .into_iter()
            .filter_map(|(choice, ..)| match &self.choices[choice].source {
                ScreencastSource::Output(name) if self.choices[choice].source_type == MONITOR => {
                    Some((choice, name.clone()))
                }
                _ => None,
            })
            .collect()
    }

    fn set_preview(&mut self, choice: usize, preview: Preview) -> bool {
        match self.previews.get_mut(choice) {
            Some(slot) if *slot != preview => {
                *slot = preview;
                true
            }
            _ => false,
        }
    }

    /// Takes a monitor's new capture, or `None` when it failed. Returns
    /// whether the picker needs a redraw.
    pub(crate) fn screen_frame(&mut self, choice: usize, frame: Option<&ScreencastFrame>) -> bool {
        let thumb = self
            .visible_cards()
            .into_iter()
            .find(|(candidate, ..)| *candidate == choice)
            .map(|(_, kind, rect, _)| thumb_box(kind, rect));
        let made = frame
            .zip(thumb)
            .and_then(|(frame, thumb)| ScreenThumb::from_frame(frame, thumb, self.scale));
        let preview = match made {
            Some(made) => {
                self.screens.insert(choice, made);
                Preview::Live
            }
            None => {
                self.screens.remove(&choice);
                Preview::Unavailable
            }
        };
        if self.set_preview(choice, preview) {
            self.rebuild();
            return true;
        }
        preview == Preview::Live
    }

    /// The dim over an output of `size` (logical) at `scale`, at `alpha`
    /// of its full strength.
    pub(crate) fn dim_element(
        &mut self,
        output: &str,
        size: (i32, i32),
        (scale, alpha): (f64, f32),
    ) -> SolidColorRenderElement {
        let buffer = self.dims.entry(output.to_string()).or_default();
        buffer.update(size, [0.0, 0.0, 0.0, DIM]);
        SolidColorRenderElement::from_buffer(buffer, (0, 0), scale, alpha, Kind::Unspecified)
    }

    /// The badges, thumbnails, panel and shadow for this frame, frontmost
    /// first, at `alpha`. `windows` holds the mapped window behind each
    /// visible window card.
    pub(crate) fn frame_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        (scale, alpha): (f64, f32),
        windows: &[(usize, Option<Window>)],
        program: Option<&GlesTexProgram>,
    ) -> Vec<OutputRenderElements> {
        if (scale - self.scale).abs() > f64::EPSILON {
            self.scale = scale;
            self.screens.clear();
            self.badges.clear();
            self.rebuild();
        }
        let mut badges = Vec::new();
        let mut thumbs = Vec::new();
        let mut changed = false;
        for (choice, kind, rect, clip) in self.visible_cards() {
            let thumb = thumb_box(kind, rect);
            if kind != ItemKind::Card {
                if let Some(screen) = self.screens.get(&choice) {
                    let made = screen.element(renderer, (thumb, clip), (scale, alpha));
                    thumbs.extend(made.map(OutputRenderElements::Composited));
                }
                continue;
            }
            let window = windows
                .iter()
                .find(|(candidate, _)| *candidate == choice)
                .and_then(|(_, window)| window.as_ref());
            let surface = window.and_then(|window| window.toplevel());
            let made = match (window, surface, program) {
                (Some(window), Some(toplevel), Some(program)) => thumb::window_elements(
                    renderer,
                    window,
                    toplevel.wl_surface(),
                    (thumb, clip),
                    (scale, alpha),
                    program,
                ),
                _ => Vec::new(),
            };
            let preview = if made.is_empty() {
                Preview::Unavailable
            } else {
                Preview::Live
            };
            changed |= self.set_preview(choice, preview);
            thumbs.extend(made);
            let place = geometry::card_icon(rect).inset(-2);
            let badge = self.badge(choice);
            let made = thumb::clipped(renderer, (&badge.0, badge.1), (place, clip), (scale, alpha));
            badges.extend(made.map(OutputRenderElements::Composited));
        }
        if changed {
            self.rebuild();
        }
        let mut elements = badges;
        elements.extend(thumbs);
        let panel = self.layout.panel;
        let ((shadow, shadow_pixels), shadow_rect) = &self.shadow;
        let layers = [
            (&self.panel.0, self.panel.1, panel),
            (shadow, *shadow_pixels, shadow_rect.offset(panel.x, panel.y)),
        ];
        for (buffer, pixels, rect) in layers {
            let made = whole(renderer, (buffer, pixels), rect, (scale, alpha));
            elements.extend(made.map(OutputRenderElements::Composited));
        }
        elements
    }

    /// The icon badge of a window card, made once per scale.
    fn badge(&mut self, choice: usize) -> &Pixels {
        let scale = self.scale;
        let entry = self
            .tabs
            .iter()
            .flat_map(|tab| tab.entries.iter())
            .find(|entry| entry.choice == choice);
        let (icon, name) = entry.map_or((None, ""), |entry| {
            (entry.icon.as_deref(), entry.detail.as_str())
        });
        self.badges
            .entry(choice)
            .or_insert_with(|| draw_content::badge(icon, name, scale))
    }
}

impl Drop for SourcePicker {
    fn drop(&mut self) {
        if let Some(response) = self.response.take() {
            let _ = response.send(None);
        }
    }
}

/// Where a source's live preview goes inside its item.
fn thumb_box(kind: ItemKind, rect: Rect) -> Rect {
    match kind {
        ItemKind::Card => geometry::card_thumb(rect),
        _ => rect,
    }
}

/// A whole memory buffer of `pixels` size stretched over the output-local
/// logical `rect`.
fn whole(
    renderer: &mut GlesRenderer,
    (buffer, pixels): (&MemoryRenderBuffer, (i32, i32)),
    rect: Rect,
    (scale, alpha): (f64, f32),
) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
    let src = Rectangle::<f64, Logical>::from_size((pixels.0 as f64, pixels.1 as f64).into());
    MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        (rect.x as f64 * scale, rect.y as f64 * scale),
        buffer,
        Some(alpha),
        Some(src),
        Some((rect.w, rect.h).into()),
        Kind::Unspecified,
    )
    .ok()
}

/// Screens (the monitors left to right as they sit on the desk, then the
/// virtual screen) and Windows; a request that offers only one of them
/// gets a single tab. A region option would join the Screens tab here
/// once region sharing exists; until then there is no button for it.
fn build_tabs(choices: &[SourceChoice], mut texts: Vec<CardText>) -> Vec<Tab> {
    texts.resize_with(choices.len(), || CardText {
        title: String::new(),
        detail: String::new(),
        icon: None,
        desk: None,
    });
    let mut screens = Vec::new();
    let mut virtuals = Vec::new();
    let mut windows = Vec::new();
    for (index, (choice, text)) in choices.iter().zip(texts).enumerate() {
        let (kind, list) = match choice.source_type {
            MONITOR => {
                // A monitor with no known place goes after the others.
                let desk = text.desk.map_or(
                    Rect::new(
                        i32::MAX / 4 + index as i32,
                        0,
                        choice.width.max(1) as i32,
                        choice.height.max(1) as i32,
                    ),
                    |rect| Rect::new(rect.loc.x, rect.loc.y, rect.size.w, rect.size.h),
                );
                (ItemKind::Monitor(desk), &mut screens)
            }
            VIRTUAL => (ItemKind::Virtual, &mut virtuals),
            _ => (ItemKind::Card, &mut windows),
        };
        list.push(Entry {
            choice: index,
            kind,
            title: text.title,
            detail: text.detail,
            icon: text.icon,
        });
    }
    screens.sort_by_key(|entry| match entry.kind {
        ItemKind::Monitor(rect) => (rect.x, rect.y),
        _ => (i32::MAX, i32::MAX),
    });
    // Windows come out of a hash map; keep their order stable.
    windows.sort_by_key(|entry| match choices[entry.choice].source {
        ScreencastSource::Window(id) => id,
        ScreencastSource::Output(_) => u64::MAX,
    });
    screens.extend(virtuals);
    [("Screens", screens), ("Windows", windows)]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(label, entries)| Tab {
            label,
            count: entries
                .iter()
                .filter(|entry| entry.kind != ItemKind::Virtual)
                .count(),
            entries,
        })
        .collect()
}

#[cfg(test)]
#[path = "source_picker/picker_tests.rs"]
mod tests;
