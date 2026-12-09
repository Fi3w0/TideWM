//! TideWM's compositor-owned screen-share source picker.
//!
//! The portal method runs on the D-Bus thread, while this UI and all window
//! inspection stay on the compositor thread. A bounded response channel is
//! the only value crossing that boundary.
//!
//! The panel is CPU-composited (same technique as `toast.rs`): one
//! in-memory buffer at the output's scale, rebuilt on state changes. A
//! header names the requesting app, Screens and Windows segments split the
//! sources when the request allows both, and each source is a card with a
//! live thumbnail drawn as its own render element over the panel. A footer
//! holds the restore checkbox, Cancel and Share. Input is modal: clicks,
//! motion and keys are consumed here, never leaked to a client. The
//! compositor side (opening it, routing input, feeding thumbnails) lives
//! in `screencast::picker`.

mod draw;
mod geometry;
mod glyphs;
mod model;
mod paint;
mod thumb;

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Instant,
};

use smithay::{
    backend::renderer::{
        element::{
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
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
        chooser::{MONITOR, VIRTUAL, WINDOW},
        ScreencastFrame, ScreencastSource, SourceChoice,
    },
};
use geometry::{ItemKind, Layout, Rect};
use model::{Key, Model, Outcome};
use thumb::ScreenThumb;

/// What a card says about its source, worked out by the compositor.
pub(crate) struct CardText {
    pub(crate) title: String,
    pub(crate) detail: String,
}

/// Everything the picker shows besides the sources themselves.
pub(crate) struct PickerSetup {
    pub(crate) output_name: String,
    pub(crate) output_geometry: Rectangle<i32, Logical>,
    pub(crate) scale: f64,
    /// The requesting application's name, when the portal gave one.
    pub(crate) app_name: Option<String>,
    /// Show the restore checkbox, and whether it starts on.
    pub(crate) persist: bool,
    pub(crate) remember: bool,
}

/// Whether a card's live preview could be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preview {
    Pending,
    Live,
    Unavailable,
}

pub(crate) struct Entry {
    choice: usize,
    kind: ItemKind,
    source_type: u32,
    title: String,
    detail: String,
}

pub(crate) struct Tab {
    label: &'static str,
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

static NEXT_SERIAL: AtomicU64 = AtomicU64::new(1);

pub(crate) struct SourcePicker {
    serial: u64,
    output_name: String,
    output_loc: (i32, i32),
    scale: f64,
    heading: String,
    choices: Vec<SourceChoice>,
    tabs: Vec<Tab>,
    layout: Layout,
    model: Model,
    previews: Vec<Preview>,
    screens: HashMap<usize, ScreenThumb>,
    buffer: MemoryRenderBuffer,
    /// The panel buffer's size in pixels.
    buffer_size: (i32, i32),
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
        let kinds: Vec<Vec<ItemKind>> = tabs
            .iter()
            .map(|tab| tab.entries.iter().map(|entry| entry.kind).collect())
            .collect();
        let font = crate::toast::font();
        let geometry = setup.output_geometry;
        let layout = Layout::new(
            (geometry.size.w, geometry.size.h),
            &kinds,
            setup.persist,
            &|text, size| paint::measure(font, text, size),
        );
        let model = Model::new(tabs.len(), setup.persist, setup.remember);
        let heading = match setup.app_name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => {
                crate::text::bounded_prefixed("Choose what to share with ", name, 512)
            }
            _ => "Choose what to share".to_string(),
        };
        let previews = vec![Preview::Pending; choices.len()];
        let mut picker = Self {
            serial: NEXT_SERIAL.fetch_add(1, Ordering::Relaxed),
            output_name: setup.output_name,
            output_loc: (geometry.loc.x, geometry.loc.y),
            scale: setup.scale,
            heading,
            choices,
            tabs,
            layout,
            model,
            previews,
            screens: HashMap::new(),
            buffer: MemoryRenderBuffer::default(),
            buffer_size: (1, 1),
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

    fn rebuild(&mut self) {
        let scene = draw::Scene {
            layout: &self.layout,
            model: &self.model,
            heading: &self.heading,
            tabs: &self.tabs,
            previews: &self.previews,
        };
        (self.buffer, self.buffer_size) = draw::panel(&scene, self.scale);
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

    pub(crate) fn wheel(&mut self, amount: f64) -> PickerAction {
        let outcome = self.model.wheel(&self.layout, amount);
        self.apply(outcome)
    }

    /// Answers the portal: the selected source when `accepted`, with the
    /// restore checkbox deciding whether it is remembered.
    pub(crate) fn complete(mut self, accepted: bool) {
        let choice = accepted
            .then(|| self.selected_choice())
            .flatten()
            .and_then(|index| self.choices.get(index).cloned())
            .map(|mut choice| {
                if self.model.checkbox {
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

    /// Output-local thumbnail box and grid clip of each visible card in the
    /// showing tab, with its choice.
    fn visible_cards(&self) -> Vec<(usize, Rect, Rect)> {
        let Some(tab) = self.tabs.get(self.model.active) else {
            return Vec::new();
        };
        let origin = (self.layout.panel.x, self.layout.panel.y);
        let clip = self.layout.grid.offset(origin.0, origin.1);
        tab.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.kind == ItemKind::Card)
            .filter_map(|(index, entry)| {
                let rect = self
                    .layout
                    .item_rect(self.model.active, index, self.model.scroll())?;
                let thumb = geometry::card_thumb(rect).offset(origin.0, origin.1);
                thumb.intersect(&clip)?;
                Some((entry.choice, thumb, clip))
            })
            .collect()
    }

    /// Window ids of the cards on screen, for the compositor to look up.
    pub(crate) fn visible_windows(&self) -> Vec<(usize, u64)> {
        self.visible_cards()
            .into_iter()
            .filter_map(|(choice, _, _)| match self.choices[choice].source {
                ScreencastSource::Window(id) => Some((choice, id)),
                _ => None,
            })
            .collect()
    }

    /// Output names of the monitor cards on screen.
    pub(crate) fn visible_screens(&self) -> Vec<(usize, String)> {
        self.visible_cards()
            .into_iter()
            .filter_map(|(choice, _, _)| match &self.choices[choice].source {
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
            .find(|(candidate, _, _)| *candidate == choice)
            .map(|(_, thumb, _)| thumb);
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
        self.set_preview(choice, preview) || preview == Preview::Live
    }

    /// The thumbnails and the panel for this frame, frontmost first.
    /// `windows` holds the mapped window behind each visible window card.
    pub(crate) fn frame_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        scale: f64,
        windows: &[(usize, Option<Window>)],
        program: Option<&GlesTexProgram>,
    ) -> Vec<OutputRenderElements> {
        if (scale - self.scale).abs() > f64::EPSILON {
            self.scale = scale;
            self.screens.clear();
            self.rebuild();
        }
        let mut elements = Vec::new();
        let mut changed = false;
        for (choice, thumb, clip) in self.visible_cards() {
            if self.choices[choice].source_type == WINDOW {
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
                        scale,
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
                elements.extend(made);
            } else if let Some(screen) = self.screens.get(&choice) {
                elements.extend(
                    screen
                        .element(renderer, thumb, clip, scale)
                        .map(OutputRenderElements::Composited),
                );
            }
        }
        if changed {
            self.rebuild();
        }
        elements.extend(
            self.panel_element(renderer)
                .map(OutputRenderElements::Composited),
        );
        elements
    }

    fn panel_element(
        &self,
        renderer: &mut GlesRenderer,
    ) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
        let panel = self.layout.panel;
        let (w, h) = self.buffer_size;
        // The buffer holds physical pixels; it fills the logical panel.
        let src = Rectangle::<f64, Logical>::from_size((w as f64, h as f64).into());
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            (panel.x as f64 * self.scale, panel.y as f64 * self.scale),
            &self.buffer,
            None,
            Some(src),
            Some((panel.w, panel.h).into()),
            Kind::Unspecified,
        )
        .ok()
    }
}

impl Drop for SourcePicker {
    fn drop(&mut self) {
        if let Some(response) = self.response.take() {
            let _ = response.send(None);
        }
    }
}

/// Screens (monitors, then the virtual screen as an option card) and
/// Windows; a request that offers only one of them gets a single tab.
/// A region option would join the Screens options here once region
/// sharing exists; until then there is no card for it.
fn build_tabs(choices: &[SourceChoice], mut texts: Vec<CardText>) -> Vec<Tab> {
    texts.resize_with(choices.len(), || CardText {
        title: String::new(),
        detail: String::new(),
    });
    let mut screens = Vec::new();
    let mut options = Vec::new();
    let mut windows = Vec::new();
    for (index, (choice, text)) in choices.iter().zip(texts).enumerate() {
        let (kind, list) = match choice.source_type {
            MONITOR => (ItemKind::Card, &mut screens),
            VIRTUAL => (ItemKind::Option, &mut options),
            _ => (ItemKind::Card, &mut windows),
        };
        list.push(Entry {
            choice: index,
            kind,
            source_type: choice.source_type,
            title: text.title,
            detail: text.detail,
        });
    }
    // Windows come out of a hash map; keep their order stable.
    windows.sort_by_key(|entry| match choices[entry.choice].source {
        ScreencastSource::Window(id) => id,
        ScreencastSource::Output(_) => u64::MAX,
    });
    screens.extend(options);
    [("Screens", screens), ("Windows", windows)]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(label, entries)| Tab { label, entries })
        .collect()
}

#[cfg(test)]
#[path = "source_picker/picker_tests.rs"]
mod tests;
