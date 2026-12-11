//! Keyboard and wheel navigation over the cards of one output, pure.
//!
//! Left and right move along a row, up and down move to the nearest card in
//! the next row up or down, Tab walks the cards in reading order.

use smithay::utils::{Logical, Rectangle};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NavCard {
    pub(crate) rect: Rectangle<i32, Logical>,
    pub(crate) row: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Left,
    Right,
    Up,
    Down,
    Next,
    Previous,
}

fn center_x(card: &NavCard) -> i32 {
    card.rect.loc.x + card.rect.size.w / 2
}

fn center_y(card: &NavCard) -> i32 {
    card.rect.loc.y + card.rect.size.h / 2
}

/// The card to move to from `current`, or `None` when there is nowhere to go.
pub(crate) fn step(cards: &[NavCard], current: usize, step: Step) -> Option<usize> {
    let from = cards.get(current)?;
    match step {
        Step::Left | Step::Right => {
            let direction = if step == Step::Left { -1 } else { 1 };
            cards
                .iter()
                .enumerate()
                .filter(|(index, card)| {
                    *index != current
                        && card.row == from.row
                        && (center_x(card) - center_x(from)).signum() == direction
                })
                .min_by_key(|(_, card)| (center_x(card) - center_x(from)).abs())
                .map(|(index, _)| index)
        }
        Step::Up | Step::Down => {
            let delta = if step == Step::Up { -1 } else { 1 };
            adjacent_row(cards, from, delta)
        }
        Step::Next | Step::Previous => {
            let mut order: Vec<usize> = (0..cards.len()).collect();
            order.sort_by_key(|index| (cards[*index].row, center_x(&cards[*index]), *index));
            let position = order.iter().position(|index| *index == current)?;
            let next = if step == Step::Next {
                (position + 1) % order.len()
            } else {
                (position + order.len() - 1) % order.len()
            };
            (order[next] != current).then_some(order[next])
        }
    }
}

/// The card nearest `from` horizontally in the closest row `delta` rows
/// away that has any card.
fn adjacent_row(cards: &[NavCard], from: &NavCard, delta: i32) -> Option<usize> {
    let target_row = cards
        .iter()
        .map(|card| card.row)
        .filter(|row| (*row as i64 - from.row as i64).signum() == i64::from(delta))
        .min_by_key(|row| (*row as i64 - from.row as i64).abs())?;
    cards
        .iter()
        .enumerate()
        .filter(|(_, card)| card.row == target_row)
        .min_by_key(|(_, card)| {
            (
                (center_x(card) - center_x(from)).abs(),
                (center_y(card) - center_y(from)).abs(),
            )
        })
        .map(|(index, _)| index)
}

/// What the mouse wheel does: step to the next row up or down.
pub(crate) fn step_row(cards: &[NavCard], current: usize, delta: i32) -> Option<usize> {
    let from = cards.get(current)?;
    adjacent_row(cards, from, delta.signum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::utils::{Point, Size};

    fn card(x: i32, y: i32, row: usize) -> NavCard {
        NavCard {
            rect: Rectangle::new(Point::from((x, y)), Size::from((100, 60))),
            row,
        }
    }

    /// Row 0: two cards. Row 1: three cards. Row 2: one card.
    fn grid() -> Vec<NavCard> {
        vec![
            card(0, 0, 0),
            card(120, 0, 0),
            card(0, 100, 1),
            card(110, 100, 1),
            card(220, 100, 1),
            card(20, 200, 2),
        ]
    }

    #[test]
    fn left_and_right_stay_in_their_row_and_stop_at_the_ends() {
        let cards = grid();
        assert_eq!(step(&cards, 0, Step::Right), Some(1));
        assert_eq!(step(&cards, 1, Step::Left), Some(0));
        assert_eq!(step(&cards, 0, Step::Left), None);
        assert_eq!(step(&cards, 1, Step::Right), None);
        assert_eq!(step(&cards, 3, Step::Right), Some(4));
    }

    #[test]
    fn up_and_down_pick_the_nearest_card_in_the_next_row() {
        let cards = grid();
        assert_eq!(step(&cards, 1, Step::Down), Some(3));
        assert_eq!(step(&cards, 4, Step::Up), Some(1));
        assert_eq!(step(&cards, 5, Step::Up), Some(2));
        assert_eq!(step(&cards, 0, Step::Up), None);
        assert_eq!(step(&cards, 5, Step::Down), None);
    }

    #[test]
    fn empty_rows_are_skipped() {
        let cards = vec![card(0, 0, 0), card(0, 300, 3)];
        assert_eq!(step(&cards, 0, Step::Down), Some(1));
        assert_eq!(step(&cards, 1, Step::Up), Some(0));
    }

    #[test]
    fn tab_walks_reading_order_and_wraps() {
        let cards = grid();
        let mut at = 0;
        let mut seen = vec![at];
        for _ in 0..5 {
            at = step(&cards, at, Step::Next).unwrap();
            seen.push(at);
        }
        assert_eq!(seen, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(step(&cards, 5, Step::Next), Some(0));
        assert_eq!(step(&cards, 0, Step::Previous), Some(5));
    }

    #[test]
    fn a_single_card_has_nowhere_to_go() {
        let cards = vec![card(0, 0, 0)];
        for direction in [
            Step::Left,
            Step::Right,
            Step::Up,
            Step::Down,
            Step::Next,
            Step::Previous,
        ] {
            assert_eq!(step(&cards, 0, direction), None);
        }
        assert_eq!(step(&[], 0, Step::Next), None);
    }

    #[test]
    fn the_wheel_steps_rows() {
        let cards = grid();
        assert_eq!(step_row(&cards, 0, 1), Some(2));
        assert_eq!(step_row(&cards, 2, -3), Some(0));
        assert_eq!(step_row(&cards, 5, 1), None);
    }
}
