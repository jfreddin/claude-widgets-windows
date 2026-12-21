//! The iOS-style block grid. Each monitor's work area gets a grid of 196px cells with
//! 16px gutters (a 212px stride) inside a 24px margin, so a 2x1 card (408px) lines up
//! exactly over two 1x1 cards (196 + 16 + 196). Positions here are the visible card's
//! top-left in physical px; the window sits one shadow buffer up and to the left.

use crate::win::Rect;

/// Cell size, gutter and outer margin, in logical px.
pub const UNIT: f64 = 196.0;
pub const GUTTER: f64 = 16.0;
pub const STRIDE: f64 = UNIT + GUTTER; // 212
pub const MARGIN: f64 = 24.0;

/// One monitor's grid, in physical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    left: f64,
    top: f64,
    stride: f64,
    pub cols: i32,
    pub rows: i32,
}

/// A block on the grid: top-left cell and how many cells it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub col: i32,
    pub row: i32,
    pub w: i32,
    pub h: i32,
}

impl Block {
    fn overlaps(&self, o: &Block) -> bool {
        self.col < o.col + o.w && o.col < self.col + self.w && self.row < o.row + o.h && o.row < self.row + self.h
    }
}

impl Grid {
    /// The grid for a work area at a DPI scale. Only whole cells that fit inside the
    /// margin count, so a snapped card never runs off screen.
    pub fn new(work: Rect, scale: f64) -> Self {
        let (m, g, s) = (MARGIN * scale, GUTTER * scale, STRIDE * scale);
        let fit = |len: i32| (((len as f64 - 2.0 * m + g) / s).floor() as i32).max(0);
        Self {
            left: work.left as f64 + m,
            top: work.top as f64 + m,
            stride: s,
            cols: fit(work.right - work.left),
            rows: fit(work.bottom - work.top),
        }
    }

    /// The card's top-left for a cell.
    pub fn cell_pos(&self, col: i32, row: i32) -> (i32, i32) {
        ((self.left + col as f64 * self.stride).round() as i32, (self.top + row as f64 * self.stride).round() as i32)
    }

    /// The cell a card at (x, y) is nearest to (not clamped).
    pub fn nearest_cell(&self, x: i32, y: i32) -> (i32, i32) {
        (
            ((x as f64 - self.left) / self.stride).round() as i32,
            ((y as f64 - self.top) / self.stride).round() as i32,
        )
    }

    /// The block a card occupies, from its position and its size in physical px.
    pub fn block_at(&self, x: i32, y: i32, w: i32, h: i32, scale: f64) -> Block {
        let (col, row) = self.nearest_cell(x, y);
        let (w, h) = span(w, h, scale);
        Block { col, row, w, h }
    }

    /// The free spot nearest to where a card was dropped: a block of `w` x `h` cells
    /// that fits on this grid and overlaps none of `taken`. Falls back to the nearest
    /// spot that fits when the grid is full, and to the top-left when it can't fit.
    pub fn place(&self, x: i32, y: i32, w: i32, h: i32, taken: &[Block]) -> (i32, i32) {
        let (max_c, max_r) = (self.cols - w, self.rows - h);
        if max_c < 0 || max_r < 0 {
            return (0, 0);
        }
        let (want_c, want_r) = self.nearest_cell(x, y);
        let want = (want_c.clamp(0, max_c), want_r.clamp(0, max_r));
        // Distance from the drop point in px, so "nearest" matches what the eye expects.
        let dist = |c: i32, r: i32| {
            let (cx, cy) = self.cell_pos(c, r);
            ((cx - x) as i64).pow(2) + ((cy - y) as i64).pow(2)
        };
        (0..=max_r)
            .flat_map(|r| (0..=max_c).map(move |c| (c, r)))
            .filter(|&(c, r)| !taken.iter().any(|t| t.overlaps(&Block { col: c, row: r, w, h })))
            .min_by_key(|&(c, r)| (dist(c, r), r, c))
            .unwrap_or(want)
    }
}

/// How many cells a card covers: 196 -> 1, 408 -> 2, 620 -> 3 (sizes in physical px).
pub fn span(w: i32, h: i32, scale: f64) -> (i32, i32) {
    let cells = |px: i32| (((px as f64 / scale + GUTTER) / STRIDE).round() as i32).max(1);
    (cells(w), cells(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(w: i32, h: i32) -> Rect {
        Rect { left: 0, top: 0, right: w, bottom: h }
    }

    #[test]
    fn cells_follow_the_212px_stride_inside_a_24px_margin() {
        let g = Grid::new(work(1920, 1032), 1.0);
        assert_eq!(g.cell_pos(0, 0), (24, 24));
        assert_eq!(g.cell_pos(1, 0), (236, 24));
        assert_eq!(g.cell_pos(2, 3), (24 + 424, 24 + 636));
        // (1920 - 48 + 16) / 212 = 8.9 -> 8 columns; (1032 - 48 + 16) / 212 = 4.7 -> 4 rows
        assert_eq!((g.cols, g.rows), (8, 4));
    }

    #[test]
    fn two_small_cards_line_up_under_one_wide_card() {
        let g = Grid::new(work(1920, 1032), 1.0);
        let (x0, _) = g.cell_pos(0, 1);
        let (x1, _) = g.cell_pos(1, 1);
        assert_eq!(x1 + 196 - x0, 408); // 196 + 16 + 196 = a 2x1 card's width
        assert_eq!(span(408, 196, 1.0), (2, 1));
        assert_eq!(span(620, 408, 1.0), (3, 2));
    }

    #[test]
    fn grid_scales_with_dpi_and_monitor_origin() {
        let g = Grid::new(Rect { left: 1920, top: 0, right: 1920 + 2880, bottom: 1700 }, 1.5);
        assert_eq!(g.cell_pos(0, 0), (1920 + 36, 36));
        assert_eq!(g.cell_pos(1, 0), (1920 + 36 + 318, 36));
        assert_eq!(span(612, 294, 1.5), (2, 1));
    }

    #[test]
    fn drop_snaps_to_the_nearest_cell_that_fits() {
        let g = Grid::new(work(1920, 1032), 1.0);
        assert_eq!(g.place(250, 40, 1, 1, &[]), (1, 0));
        // A 2x2 dropped near the bottom-right edge stays fully on screen.
        assert_eq!(g.place(1800, 1000, 2, 2, &[]), (6, 2));
    }

    #[test]
    fn taken_cells_push_a_card_to_the_nearest_free_slot() {
        let g = Grid::new(work(1920, 1032), 1.0);
        let taken = [Block { col: 1, row: 0, w: 2, h: 1 }];
        // Wanted (1, 0), which is taken. (0, 0) and (1, 1) are equally near; ties go to
        // the upper row, then the left column, like reading order.
        let got = g.place(236, 24, 1, 1, &taken);
        assert!(!taken[0].overlaps(&Block { col: got.0, row: got.1, w: 1, h: 1 }));
        assert_eq!(got, (0, 0));
        // With (0, 0) also taken, (1, 1) is next.
        let taken = [taken[0], Block { col: 0, row: 0, w: 1, h: 1 }];
        assert_eq!(g.place(236, 24, 1, 1, &taken), (1, 1));
    }

    #[test]
    fn a_full_grid_falls_back_to_the_nearest_fitting_spot() {
        let g = Grid::new(work(24 + 196 + 24, 24 + 196 + 24), 1.0);
        assert_eq!((g.cols, g.rows), (1, 1));
        let taken = [Block { col: 0, row: 0, w: 1, h: 1 }];
        assert_eq!(g.place(500, 500, 1, 1, &taken), (0, 0));
    }
}
