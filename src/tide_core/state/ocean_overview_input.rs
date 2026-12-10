//! Keys and pointer while the Ocean overview is up.
//!
//! The overview is modal: nothing reaches a client underneath it. Plain keys
//! type into the query; chords are left to the modal layer, which lets only
//! the overview's own toggle through.

use smithay::{
    backend::input::InputTime,
    input::{keyboard::Keysym, pointer::MotionEvent},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::Tide;
use crate::{
    config::Direction,
    placement::translated_rect,
    tide_core::ocean_overview::find::{self, Entry},
};

const BTN_LEFT: u32 = 0x110;

/// Windows, their entries, their ranks and the selected index.
type Ranked = (Vec<WlSurface>, Vec<Entry>, Vec<Option<u32>>, Option<usize>);

impl Tide {
    /// Handles one plain key press (no Ctrl, Alt or Logo). Every such key is
    /// taken: the overview owns the keyboard while it is up.
    pub(crate) fn handle_ocean_overview_key(&mut self, keysym: Keysym) -> bool {
        if self.ocean_overview.is_none() {
            return false;
        }
        match keysym {
            Keysym::Escape => self.close_ocean_overview(true),
            Keysym::Return | Keysym::KP_Enter => self.pick_ocean_overview(),
            Keysym::Left => self.ocean_overview_move(Direction::Left),
            Keysym::Right => self.ocean_overview_move(Direction::Right),
            Keysym::Up => self.ocean_overview_move(Direction::Up),
            Keysym::Down => self.ocean_overview_move(Direction::Down),
            Keysym::Tab => self.ocean_overview_cycle(false),
            Keysym::ISO_Left_Tab => self.ocean_overview_cycle(true),
            Keysym::BackSpace => self.ocean_overview_edit(|query| {
                query.pop();
            }),
            other => {
                if let Some(ch) = other.key_char() {
                    self.ocean_overview_edit(|query| find::push_char(query, ch));
                }
            }
        }
        true
    }

    /// Edits the query, then re-ranks every window and selects the best.
    fn ocean_overview_edit(&mut self, edit: impl FnOnce(&mut String)) {
        let Some(overview) = self.ocean_overview.as_mut() else {
            return;
        };
        let before = overview.query.clone();
        edit(&mut overview.query);
        if overview.query != before {
            self.refresh_ocean_overview_matches();
            self.emit_overview_changed();
            self.request_redraw();
        }
    }

    /// The windows, their ranks for the typed query, and the index of the
    /// selected one among them.
    fn ocean_overview_ranked(&self) -> Option<Ranked> {
        let overview = self.ocean_overview.as_ref()?;
        let (surfaces, entries) = self.ocean_overview_entries(&overview.output);
        let ranks = find::ranks(&overview.query, &entries);
        let selected = overview
            .selected
            .as_ref()
            .and_then(|selected| surfaces.iter().position(|surface| surface == selected));
        Some((surfaces, entries, ranks, selected))
    }

    /// Re-ranks every window for the query and selects the best match. An
    /// equal match to the current selection keeps it.
    pub(crate) fn refresh_ocean_overview_matches(&mut self) {
        let Some((surfaces, _, ranks, selected)) = self.ocean_overview_ranked() else {
            return;
        };
        let best = find::best(&ranks, selected);
        let matching = surfaces
            .iter()
            .zip(&ranks)
            .filter(|(_, rank)| rank.is_some())
            .map(|(surface, _)| surface.clone())
            .collect();
        if let Some(overview) = self.ocean_overview.as_mut() {
            overview.selected = best.map(|index| surfaces[index].clone());
            overview.hovered = overview
                .hovered
                .take()
                .filter(|hovered| surfaces.contains(hovered));
            overview.matching = matching;
        }
    }

    /// Arrow keys: the nearest matching window that way.
    fn ocean_overview_move(&mut self, direction: Direction) {
        let Some((surfaces, entries, ranks, selected)) = self.ocean_overview_ranked() else {
            return;
        };
        let from = selected.or_else(|| find::best(&ranks, None));
        let target = from.and_then(|from| find::step(&entries, &ranks, from, direction));
        self.ocean_overview_select(target.map(|index| surfaces[index].clone()));
    }

    /// Tab: the next match, best first.
    fn ocean_overview_cycle(&mut self, backwards: bool) {
        let Some((surfaces, _, ranks, selected)) = self.ocean_overview_ranked() else {
            return;
        };
        let target = find::cycle(&ranks, selected, backwards);
        self.ocean_overview_select(target.map(|index| surfaces[index].clone()));
    }

    /// Selects `surface` and tells shells, when it is a change.
    fn ocean_overview_select(&mut self, surface: Option<WlSurface>) {
        let Some(overview) = self.ocean_overview.as_mut() else {
            return;
        };
        if surface.is_some() && overview.selected != surface {
            overview.selected = surface;
            self.emit_overview_changed();
            self.request_redraw();
        }
    }

    /// The window drawn under `location`, frontmost first.
    pub(crate) fn ocean_overview_window_at(
        &self,
        location: Point<f64, Logical>,
    ) -> Option<WlSurface> {
        let output = self.output_by_name(&self.ocean_overview.as_ref()?.output)?;
        let point =
            Point::<i32, Logical>::from((location.x.floor() as i32, location.y.floor() as i32));
        self.render_placements(&output)?
            .into_iter()
            .find(|placement| {
                translated_rect(placement.rect, placement.view_offset).contains(point)
            })
            .and_then(|placement| placement.surface().cloned())
    }

    /// Moves the real cursor and the hover highlight; clients see nothing.
    pub(crate) fn ocean_overview_pointer_motion(
        &mut self,
        location: Point<f64, Logical>,
        time: InputTime,
    ) {
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
        let hovered = self.ocean_overview_window_at(location);
        if let Some(overview) = self.ocean_overview.as_mut() {
            if overview.hovered != hovered {
                overview.hovered = hovered;
                self.request_redraw();
            }
        }
    }

    /// A button press: a left click on a window picks it, anywhere else
    /// closes the overview back to where the camera was.
    pub(crate) fn ocean_overview_button(&mut self, button: u32, location: Point<f64, Logical>) {
        match (button, self.ocean_overview_window_at(location)) {
            (BTN_LEFT, Some(surface)) => {
                if let Some(overview) = self.ocean_overview.as_mut() {
                    overview.selected = Some(surface);
                }
                self.pick_ocean_overview();
            }
            _ => self.close_ocean_overview(true),
        }
    }

    /// A touch that lands: the same as a left click.
    pub(crate) fn ocean_overview_touch(&mut self, location: Point<f64, Logical>) {
        self.ocean_overview_button(BTN_LEFT, location);
    }
}
