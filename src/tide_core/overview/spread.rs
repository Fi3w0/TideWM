//! The spread's grid, pure math in output-local logical pixels.
//!
//! Every window gets one equal cell of a flat grid. A card is its window
//! shrunk to fit the cell, never grown past `max_upscale` times its real
//! size, with the title line's room kept under it. Cells never overlap, so
//! cards never do. Which window takes which cell is an assignment problem:
//! the total distance from each window's real position to its card is
//! minimised, so the windows fan out instead of crossing. Nothing here is
//! random and nothing depends on the clock, so the same windows always give
//! the same grid.

use smithay::utils::{Logical, Point, Rectangle, Size};

/// Beyond this many windows the optimal assignment (cubic in the count) is
/// not worth its time, and windows take cells in reading order instead.
const ASSIGNMENT_LIMIT: usize = 120;
/// A window with no size yet is laid out as this.
const FALLBACK_SIZE: (i32, i32) = (640, 360);

/// What the layout needs to know about one window: where it really is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SpreadItem {
    pub(crate) source: Rectangle<i32, Logical>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SpreadParams {
    /// Where cards may go: the usable area less the padding.
    pub(crate) area: Rectangle<i32, Logical>,
    /// Logical pixels between cells, both ways.
    pub(crate) gap: i32,
    /// Height kept under every card for its title, `0` for none.
    pub(crate) title_room: i32,
    /// The most a card may be larger than its window.
    pub(crate) max_upscale: f64,
}

/// Where one window's card goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SpreadSlot {
    /// The card's rectangle, not counting the title room under it.
    pub(crate) rect: Rectangle<i32, Logical>,
    /// The grid row the card sits in, top to bottom.
    pub(crate) row: usize,
}

fn size_of(item: &SpreadItem) -> (f64, f64) {
    let size = item.source.size;
    if size.w > 0 && size.h > 0 {
        (f64::from(size.w), f64::from(size.h))
    } else {
        (f64::from(FALLBACK_SIZE.0), f64::from(FALLBACK_SIZE.1))
    }
}

/// One grid shape: `columns` across, `rows` down, and the cell they leave.
#[derive(Debug, Clone, Copy)]
struct Grid {
    columns: usize,
    rows: usize,
    cell_w: f64,
    cell_h: f64,
}

impl Grid {
    fn new(count: usize, columns: usize, params: &SpreadParams) -> Self {
        let rows = count.div_ceil(columns);
        let gap = f64::from(params.gap.max(0));
        let across = f64::from(params.area.size.w) - gap * (columns - 1) as f64;
        let down = f64::from(params.area.size.h) - gap * (rows - 1) as f64;
        Self {
            columns,
            rows,
            cell_w: (across / columns as f64).max(1.0),
            cell_h: (down / rows as f64).max(1.0),
        }
    }

    /// The scale a window of `(w, h)` has in one cell: down to fit, never
    /// past `max_upscale`.
    fn fit(&self, (w, h): (f64, f64), params: &SpreadParams) -> f64 {
        let room = (self.cell_h - f64::from(params.title_room)).max(1.0);
        (self.cell_w / w)
            .min(room / h)
            .min(params.max_upscale.max(0.01))
    }

    /// How much window the grid shows: the summed card area.
    fn score(&self, sizes: &[(f64, f64)], params: &SpreadParams) -> f64 {
        sizes
            .iter()
            .map(|size| {
                let scale = self.fit(*size, params);
                size.0 * scale * size.1 * scale
            })
            .sum()
    }

    /// The centre of cell `index` (row by row), where an unfinished last row
    /// is centred under the full ones.
    fn centre(
        &self,
        index: usize,
        count: usize,
        params: &SpreadParams,
    ) -> (usize, Point<f64, Logical>) {
        let row = index / self.columns;
        let column = index % self.columns;
        let in_row = if row + 1 == self.rows {
            count - row * self.columns
        } else {
            self.columns
        };
        let gap = f64::from(params.gap.max(0));
        let used = in_row as f64 * self.cell_w + gap * (in_row - 1) as f64;
        let left = f64::from(params.area.loc.x) + (f64::from(params.area.size.w) - used) / 2.0;
        let x = left + column as f64 * (self.cell_w + gap) + self.cell_w / 2.0;
        let y = f64::from(params.area.loc.y) + row as f64 * (self.cell_h + gap) + self.cell_h / 2.0;
        (row, Point::from((x, y)))
    }
}

/// The card slots for `items`, in the items' order.
pub(crate) fn layout(items: &[SpreadItem], params: &SpreadParams) -> Vec<SpreadSlot> {
    let count = items.len();
    if count == 0 || params.area.size.w <= 0 || params.area.size.h <= 0 {
        return Vec::new();
    }
    let sizes: Vec<(f64, f64)> = items.iter().map(size_of).collect();
    // The shape that shows the most window wins. On a tie the one whose
    // columns-to-rows ratio is nearest the area's wins, so two small windows
    // sit side by side on a wide screen, and then the narrower one, so the
    // choice never depends on float noise.
    let wanted = f64::from(params.area.size.w) / f64::from(params.area.size.h);
    let off = |grid: &Grid| (grid.columns as f64 / grid.rows as f64 - wanted).abs();
    let mut best = Grid::new(count, 1, params);
    let mut best_score = best.score(&sizes, params);
    for columns in 2..=count {
        let grid = Grid::new(count, columns, params);
        let score = grid.score(&sizes, params);
        let tied = (score - best_score).abs() <= best_score * 1e-9;
        if (score > best_score && !tied) || (tied && off(&grid) < off(&best) - 1e-9) {
            best = grid;
            best_score = score;
        }
    }
    let cells: Vec<(usize, Point<f64, Logical>)> = (0..count)
        .map(|index| best.centre(index, count, params))
        .collect();
    let assigned = assign(items, &cells);
    items
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let (row, centre) = cells[assigned[index]];
            let (w, h) = sizes[index];
            let scale = best.fit((w, h), params);
            let (card_w, card_h) = (w * scale, h * scale);
            // The card and its title line are centred in the cell as one.
            let left = centre.x - card_w / 2.0;
            let top = centre.y - (card_h + f64::from(params.title_room)) / 2.0;
            let edge = |from: f64| from.round() as i32;
            let (x0, y0) = (edge(left), edge(top));
            SpreadSlot {
                rect: Rectangle::new(
                    Point::from((x0, y0)),
                    Size::from((
                        (edge(left + card_w) - x0).max(1),
                        (edge(top + card_h) - y0).max(1),
                    )),
                ),
                row,
            }
        })
        .collect()
}

/// `cell[i]` for each item `i`: the assignment with the least total distance
/// between a window's real centre and its cell's centre.
fn assign(items: &[SpreadItem], cells: &[(usize, Point<f64, Logical>)]) -> Vec<usize> {
    let centre = |item: &SpreadItem| {
        (
            f64::from(item.source.loc.x) + f64::from(item.source.size.w) / 2.0,
            f64::from(item.source.loc.y) + f64::from(item.source.size.h) / 2.0,
        )
    };
    if items.len() > ASSIGNMENT_LIMIT {
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by(|a, b| {
            let (ax, ay) = centre(&items[*a]);
            let (bx, by) = centre(&items[*b]);
            ay.total_cmp(&by).then(ax.total_cmp(&bx)).then(a.cmp(b))
        });
        let mut result = vec![0; items.len()];
        for (cell, item) in order.into_iter().enumerate() {
            result[item] = cell;
        }
        return result;
    }
    let cost: Vec<Vec<f64>> = items
        .iter()
        .map(|item| {
            let (x, y) = centre(item);
            cells
                .iter()
                .map(|(_, cell)| ((cell.x - x).powi(2) + (cell.y - y).powi(2)).sqrt())
                .collect()
        })
        .collect();
    hungarian(&cost)
}

/// Minimum-cost assignment of every row of a square cost matrix to its own
/// column (the Hungarian method with potentials, `O(n^3)`). Ties go to the
/// lowest column, so the answer is the same on every run.
fn hungarian(cost: &[Vec<f64>]) -> Vec<usize> {
    let n = cost.len();
    let mut u = vec![0.0_f64; n + 1];
    let mut v = vec![0.0_f64; n + 1];
    let mut matched = vec![0usize; n + 1];
    let mut way = vec![0usize; n + 1];
    for row in 1..=n {
        matched[0] = row;
        let mut column = 0;
        let mut min_to = vec![f64::INFINITY; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[column] = true;
            let current = matched[column];
            let mut delta = f64::INFINITY;
            let mut next = 0;
            for j in 1..=n {
                if used[j] {
                    continue;
                }
                let reduced = cost[current - 1][j - 1] - u[current] - v[j];
                if reduced < min_to[j] {
                    min_to[j] = reduced;
                    way[j] = column;
                }
                if min_to[j] < delta {
                    delta = min_to[j];
                    next = j;
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[matched[j]] += delta;
                    v[j] -= delta;
                } else {
                    min_to[j] -= delta;
                }
            }
            column = next;
            if matched[column] == 0 {
                break;
            }
        }
        loop {
            let previous = way[column];
            matched[column] = matched[previous];
            column = previous;
            if column == 0 {
                break;
            }
        }
    }
    let mut result = vec![0; n];
    for column in 1..=n {
        result[matched[column] - 1] = column - 1;
    }
    result
}

#[cfg(test)]
#[path = "spread_tests.rs"]
mod tests;
