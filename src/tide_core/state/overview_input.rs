//! Keys, pointer and wheel while the live overview is up.
//!
//! The overview is modal: nothing reaches a client underneath it. Keys that
//! carry Ctrl, Alt or Logo are left to the keybind table, so the toggle (and
//! anything else the user bound) still works with the rows showing.

use smithay::{
    backend::input::InputTime,
    input::{
        keyboard::{Keysym, ModifiersState},
        pointer::MotionEvent,
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::Tide;
use crate::tide_core::overview::{
    model::CardRef,
    nav::{self, NavCard, Step},
};

impl Tide {
    /// Handles one key press. Returns whether the overview took it.
    pub(crate) fn handle_overview_key(&mut self, keysym: Keysym, mods: ModifiersState) -> bool {
        if mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let Some(overview) = self.live_overview.as_ref() else {
            return false;
        };
        if overview.closing {
            return true;
        }
        // A spread with nothing in it has nothing to move over: any key ends it.
        if self.overview_spread_is_empty() {
            self.close_overview();
            return true;
        }
        match keysym {
            Keysym::Escape => self.close_overview(),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => self.overview_pick_selected(),
            Keysym::Left | Keysym::h => self.overview_step(Step::Left),
            Keysym::Right | Keysym::l => self.overview_step(Step::Right),
            Keysym::Up | Keysym::k => self.overview_step(Step::Up),
            Keysym::Down | Keysym::j => self.overview_step(Step::Down),
            Keysym::Tab => self.overview_step(Step::Next),
            Keysym::ISO_Left_Tab => self.overview_step(Step::Previous),
            _ => {}
        }
        true
    }

    fn overview_pick_selected(&mut self) {
        let Some(overview) = self.live_overview.as_ref() else {
            return;
        };
        let workspace = overview.workspace;
        let surface = overview.selected.as_ref().map(|card| card.surface.clone());
        self.pick_overview(workspace, surface);
    }

    /// Moves the selection one step, or selects the first card when nothing
    /// is selected yet.
    fn overview_step(&mut self, step: Step) {
        let Some(output) = self
            .live_overview
            .as_ref()
            .and_then(|overview| self.output_by_name(&overview.output))
        else {
            return;
        };
        let Some(scene) = self.overview_scene_now(&output) else {
            return;
        };
        let nav_cards: Vec<NavCard> = scene
            .cards
            .iter()
            .map(|card| NavCard {
                rect: card.visible,
                row: card.row,
            })
            .collect();
        let selected = self
            .live_overview
            .as_ref()
            .and_then(|overview| overview.selected.as_ref())
            .and_then(|selected| {
                scene
                    .cards
                    .iter()
                    .position(|card| card.surface == selected.surface)
            });
        let target = match selected {
            Some(current) => nav::step(&nav_cards, current, step),
            None => (!nav_cards.is_empty()).then_some(0),
        };
        if let Some(card) = target.and_then(|index| scene.cards.get(index)) {
            self.select_overview_card(
                &output.name(),
                card.surface.clone(),
                card.workspace,
                card.row,
            );
        }
    }

    fn select_overview_card(
        &mut self,
        output: &str,
        surface: smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
        workspace: u32,
        row: usize,
    ) {
        let now = std::time::Instant::now();
        let Some(overview) = self.live_overview.as_mut() else {
            return;
        };
        let changed = overview.selected.as_ref().map(|card| &card.surface) != Some(&surface);
        overview.selected = Some(CardRef {
            output: output.to_string(),
            surface,
        });
        overview.workspace = workspace;
        overview.pointer_leads = false;
        if overview.mode == crate::config::OverviewMode::Rows {
            overview.glide_focus_to(row as f64, now);
        }
        if changed {
            self.emit_overview_changed();
        }
        self.request_redraw();
    }

    /// Moves the real cursor and the hover highlight; clients see nothing.
    pub(crate) fn overview_pointer_motion(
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
        let hovered = self
            .overview_target_at(location)
            .and_then(|(_, surface)| surface);
        let output = self
            .live_overview
            .as_ref()
            .map(|overview| overview.output.clone());
        let (Some(overview), Some(output)) = (self.live_overview.as_mut(), output) else {
            return;
        };
        let next = hovered.map(|surface| CardRef { output, surface });
        if overview.hovered != next || !overview.pointer_leads {
            overview.hovered = next;
            overview.pointer_leads = true;
            self.request_redraw();
        }
    }

    /// The wheel steps through the rows.
    pub(crate) fn overview_wheel(&mut self, delta: f64) {
        if delta == 0.0 {
            return;
        }
        let Some(output) = self
            .live_overview
            .as_ref()
            .and_then(|overview| self.output_by_name(&overview.output))
        else {
            return;
        };
        let Some(scene) = self.overview_scene_now(&output) else {
            return;
        };
        let nav_cards: Vec<NavCard> = scene
            .cards
            .iter()
            .map(|card| NavCard {
                rect: card.visible,
                row: card.row,
            })
            .collect();
        let current = self
            .live_overview
            .as_ref()
            .and_then(|overview| overview.selected.as_ref())
            .and_then(|selected| {
                scene
                    .cards
                    .iter()
                    .position(|card| card.surface == selected.surface)
            })
            .unwrap_or(0);
        let direction = if delta > 0.0 { 1 } else { -1 };
        if let Some(card) =
            nav::step_row(&nav_cards, current, direction).and_then(|index| scene.cards.get(index))
        {
            self.select_overview_card(
                &output.name(),
                card.surface.clone(),
                card.workspace,
                card.row,
            );
        }
    }

    /// Drops the pointer's client focus when the rows come up.
    pub(crate) fn overview_release_pointer_focus(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let location = pointer.current_location();
        pointer.motion(
            self,
            None,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time: InputTime::now(),
            },
        );
        pointer.frame(self);
    }
}
