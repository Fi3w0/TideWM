//! The picker's interaction state: which tab shows, what is selected,
//! hovered and pressed, the remember switch and the content's scroll.
//!
//! Keys and pointer buttons become an [`Outcome`]; the picker answers the
//! portal on `Share` or `Cancel`. Sources select on press; buttons act on
//! release over the same button, as buttons do elsewhere. Nothing here
//! draws or reads the compositor, so the rules are testable on their own.

use std::time::{Duration, Instant};

use super::geometry::{Hit, Layout, Rect, RING_ROOM};

/// Two presses on the same item within this window share it.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// Logical pixels the grid scrolls per wheel unit (15 per notch).
const WHEEL_SPEED: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Up,
    Down,
    Left,
    Right,
    Tab,
    Enter,
    Escape,
    Space,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing visible changed.
    Unchanged,
    Redraw,
    Share,
    Cancel,
}

pub(crate) struct Model {
    pub(crate) active: usize,
    /// The selected item of each tab.
    pub(crate) selected: Vec<Option<usize>>,
    pub(crate) scroll: Vec<i32>,
    pub(crate) hovered: Option<Hit>,
    /// The button held down, which acts if released over itself.
    pub(crate) pressed: Option<Hit>,
    pub(crate) remember: bool,
    /// Whether the remember switch shows at all.
    pub(crate) toggle: bool,
    last_click: Option<(usize, usize, Instant)>,
}

impl Model {
    pub(crate) fn new(tabs: usize, toggle: bool, remember: bool) -> Self {
        Self {
            active: 0,
            selected: vec![None; tabs],
            scroll: vec![0; tabs],
            hovered: None,
            pressed: None,
            remember,
            toggle,
            last_click: None,
        }
    }

    /// The selected item of the showing tab.
    pub(crate) fn selection(&self) -> Option<usize> {
        self.selected.get(self.active).copied().flatten()
    }

    pub(crate) fn scroll(&self) -> i32 {
        self.scroll.get(self.active).copied().unwrap_or(0)
    }

    /// Tab switches segments. Left and Right switch them too until a source
    /// is selected; after that the arrows move through the grid.
    pub(crate) fn key(&mut self, layout: &Layout, key: Key) -> Outcome {
        match key {
            Key::Escape => Outcome::Cancel,
            Key::Enter if self.selection().is_some() => Outcome::Share,
            Key::Space if self.toggle => {
                self.remember = !self.remember;
                Outcome::Redraw
            }
            Key::Tab => self.switch_tab(self.active + 1),
            Key::Left | Key::Right if self.selection().is_none() => {
                let next = if key == Key::Left {
                    self.active + self.selected.len().saturating_sub(1)
                } else {
                    self.active + 1
                };
                self.switch_tab(next)
            }
            Key::Left => self.select_step(layout, -1),
            Key::Right => self.select_step(layout, 1),
            Key::Up => self.select_vertical(layout, false),
            Key::Down => self.select_vertical(layout, true),
            _ => Outcome::Unchanged,
        }
    }

    /// Updates the hover from a panel-local position (`None` is outside).
    pub(crate) fn hover(&mut self, layout: &Layout, local: Option<(f64, f64)>) -> Outcome {
        let hit = local.and_then(|local| layout.hit(local, self.active, self.scroll()));
        if hit == self.hovered {
            return Outcome::Unchanged;
        }
        self.hovered = hit;
        Outcome::Redraw
    }

    /// A button press at a panel-local position; `None` is outside the
    /// panel, which cancels.
    pub(crate) fn press(
        &mut self,
        layout: &Layout,
        local: Option<(f64, f64)>,
        now: Instant,
    ) -> Outcome {
        let Some(local) = local else {
            return Outcome::Cancel;
        };
        match layout.hit(local, self.active, self.scroll()) {
            Some(Hit::Share) if self.selection().is_none() => Outcome::Unchanged,
            Some(hit @ (Hit::Close | Hit::Cancel | Hit::Share | Hit::Toggle)) => {
                self.pressed = Some(hit);
                Outcome::Redraw
            }
            Some(Hit::Tab(tab)) => self.switch_tab(tab),
            Some(Hit::Item(item)) => {
                let double = self.last_click.is_some_and(|(tab, last, at)| {
                    tab == self.active && last == item && now.duration_since(at) <= DOUBLE_CLICK
                });
                if double {
                    self.last_click = None;
                    return Outcome::Share;
                }
                self.last_click = Some((self.active, item, now));
                self.select(layout, item);
                Outcome::Redraw
            }
            _ => Outcome::Unchanged,
        }
    }

    /// A button release: the pressed button acts when the pointer is still
    /// over it.
    pub(crate) fn release(&mut self, layout: &Layout, local: Option<(f64, f64)>) -> Outcome {
        let Some(pressed) = self.pressed.take() else {
            return Outcome::Unchanged;
        };
        let over = local.and_then(|local| layout.hit(local, self.active, self.scroll()));
        if over != Some(pressed) {
            return Outcome::Redraw;
        }
        match pressed {
            Hit::Close | Hit::Cancel => Outcome::Cancel,
            Hit::Share if self.selection().is_some() => Outcome::Share,
            Hit::Toggle => {
                self.remember = !self.remember;
                Outcome::Redraw
            }
            _ => Outcome::Redraw,
        }
    }

    /// Scrolls the content by a wheel amount (positive is down).
    pub(crate) fn wheel(&mut self, layout: &Layout, amount: f64) -> Outcome {
        let max = layout.max_scroll(self.active);
        let Some(scroll) = self.scroll.get_mut(self.active) else {
            return Outcome::Unchanged;
        };
        let next = (*scroll as f64 + amount * WHEEL_SPEED)
            .round()
            .clamp(0.0, max as f64) as i32;
        if next == *scroll {
            return Outcome::Unchanged;
        }
        *scroll = next;
        self.hovered = None;
        Outcome::Redraw
    }

    fn switch_tab(&mut self, tab: usize) -> Outcome {
        let count = self.selected.len();
        if count < 2 {
            return Outcome::Unchanged;
        }
        let tab = tab % count;
        if tab == self.active {
            return Outcome::Unchanged;
        }
        self.active = tab;
        self.hovered = None;
        self.last_click = None;
        Outcome::Redraw
    }

    fn items(&self, layout: &Layout) -> usize {
        layout
            .grids
            .get(self.active)
            .map_or(0, |grid| grid.items.len())
    }

    fn select(&mut self, layout: &Layout, item: usize) {
        if let Some(selected) = self.selected.get_mut(self.active) {
            *selected = Some(item);
        }
        self.reveal(layout, item);
    }

    fn select_step(&mut self, layout: &Layout, delta: isize) -> Outcome {
        let count = self.items(layout);
        let Some(current) = self.selection() else {
            return Outcome::Unchanged;
        };
        let next = (current as isize + delta).clamp(0, count as isize - 1) as usize;
        if next == current {
            return Outcome::Unchanged;
        }
        self.select(layout, next);
        Outcome::Redraw
    }

    /// Moves to the nearest item in the row above or below; with nothing
    /// selected either arrow selects the first item.
    fn select_vertical(&mut self, layout: &Layout, down: bool) -> Outcome {
        let Some(grid) = layout.grids.get(self.active) else {
            return Outcome::Unchanged;
        };
        if grid.items.is_empty() {
            return Outcome::Unchanged;
        }
        let Some(current) = self.selection() else {
            self.select(layout, 0);
            return Outcome::Redraw;
        };
        let here = grid.items[current];
        let center = |rect: &Rect| rect.x * 2 + rect.w;
        let candidate = grid
            .items
            .iter()
            .enumerate()
            .filter(|(_, rect)| {
                if down {
                    rect.y >= here.bottom()
                } else {
                    rect.bottom() <= here.y
                }
            })
            .min_by_key(|(_, rect)| {
                let rows = if down {
                    rect.y - here.bottom()
                } else {
                    here.y - rect.bottom()
                };
                (rows, (center(rect) - center(&here)).abs())
            })
            .map(|(index, _)| index);
        match candidate {
            Some(next) => {
                self.select(layout, next);
                Outcome::Redraw
            }
            None => Outcome::Unchanged,
        }
    }

    /// Scrolls just enough to show `item` whole.
    fn reveal(&mut self, layout: &Layout, item: usize) {
        let Some(rect) = layout
            .grids
            .get(self.active)
            .and_then(|grid| grid.items.get(item))
        else {
            return;
        };
        let max = layout.max_scroll(self.active);
        let Some(scroll) = self.scroll.get_mut(self.active) else {
            return;
        };
        // The selection ring sits just outside the item.
        let (top, bottom) = (rect.y - RING_ROOM, rect.bottom() + RING_ROOM);
        if top < *scroll {
            *scroll = top;
        } else if bottom > *scroll + layout.content.h {
            *scroll = bottom - layout.content.h;
        }
        *scroll = (*scroll).clamp(0, max);
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
