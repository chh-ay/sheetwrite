//! Who changed which cells of one sheet, in the coordinates of the later
//! version. Each log operation that writes cells adds one rectangle with its
//! author; structural operations move, cut or remove the rectangles as they
//! move the cells, so authorship follows the cells, not the final row number.

use crate::axis::{transform, AxisOp, NONE};

/// Rows `r0..=r1` and columns `c0..=c1`, written by `author`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Touch {
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
    pub author: u32,
}

impl Touch {
    const fn contains(&self, row: u32, column: u32) -> bool {
        self.r0 <= row && row <= self.r1 && self.c0 <= column && column <= self.c1
    }

    /// This rectangle on lines `first..=last`: rows when `rows`, else columns.
    const fn on_lines(self, rows: bool, first: u32, last: u32) -> Self {
        if rows {
            Self {
                r0: first,
                r1: last,
                ..self
            }
        } else {
            Self {
                c0: first,
                c1: last,
                ..self
            }
        }
    }

    /// Gives this rectangle's author to each cell of one row run, at
    /// `columns`, that has no author yet and lies in its columns; returns how
    /// many it gave.
    fn claim_authors(&self, columns: &[u32], authors: &mut [u32]) -> usize {
        let mut claimed = 0;
        for (author, &column) in authors.iter_mut().zip(columns) {
            if *author == NONE && self.c0 <= column && column <= self.c1 {
                *author = self.author;
                claimed += 1;
            }
        }
        claimed
    }
}

/// Rectangles in log order: a later rectangle is a later write.
#[derive(Debug, Default)]
pub(crate) struct Touches {
    list: Vec<Touch>,
    scratch: Vec<Touch>,
    lines: Vec<(u32, u32)>,
}

impl Touches {
    pub(crate) fn add(&mut self, touch: Touch) {
        if touch.r0 > touch.r1 || touch.c0 > touch.c1 {
            return;
        }

        // A write that repeats the previous one (same cells, same author) adds nothing.
        if self.list.last() == Some(&touch) {
            return;
        }

        self.list.push(touch);
    }

    /// Move the rows of every rectangle as `op` moves the rows of the sheet.
    pub(crate) fn apply_rows(&mut self, op: AxisOp) {
        self.apply(op, true);
    }

    /// Move the columns of every rectangle as `op` moves the columns of the sheet.
    pub(crate) fn apply_cols(&mut self, op: AxisOp) {
        self.apply(op, false);
    }

    fn apply(&mut self, op: AxisOp, rows: bool) {
        self.scratch.clear();

        for touch in &self.list {
            self.lines.clear();
            let (first, last) = if rows {
                (touch.r0, touch.r1)
            } else {
                (touch.c0, touch.c1)
            };
            transform(op, first, last, &mut self.lines);

            let moved = self
                .lines
                .iter()
                .map(|&(first, last)| touch.on_lines(rows, first, last));
            self.scratch.extend(moved);
        }

        std::mem::swap(&mut self.list, &mut self.scratch);
    }

    /// The last person who wrote each cell `(rows[i], columns[i])`, into
    /// `authors[i]`, which holds `NONE` until a logged write reaches the cell.
    /// `rows` is in ascending order. One sweep over the log, newest write
    /// first, finds each write's rows by binary search and stops once every
    /// cell has its author, instead of sweeping the log once per cell.
    pub(crate) fn last_authors(&self, rows: &[u32], columns: &[u32], authors: &mut [u32]) {
        let mut missing = rows.len();
        for touch in self.list.iter().rev() {
            if missing == 0 {
                return;
            }
            let first = rows.partition_point(|&row| row < touch.r0);
            let last = rows.partition_point(|&row| row <= touch.r1);
            missing -= touch.claim_authors(&columns[first..last], &mut authors[first..last]);
        }
    }

    /// Every person who wrote the cell, in the order of their first write.
    pub(crate) fn authors(&self, row: u32, column: u32, out: &mut Vec<u32>) {
        for touch in &self.list {
            if touch.contains(row, column) && !out.contains(&touch.author) {
                out.push(touch.author);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn last_author(touches: &Touches, row: u32, column: u32) -> u32 {
        let mut authors = [NONE];
        touches.last_authors(&[row], &[column], &mut authors);
        authors[0]
    }

    fn rect(r0: u32, c0: u32, r1: u32, c1: u32, author: u32) -> Touch {
        Touch {
            r0,
            c0,
            r1,
            c1,
            author,
        }
    }

    #[test]
    fn authorship_follows_cells_through_inserted_and_removed_rows() {
        let mut touches = Touches::default();
        touches.add(rect(4, 0, 4, 0, 7));

        touches.apply_rows(AxisOp::Insert { at: 1, count: 3 });
        assert_eq!(last_author(&touches, 7, 0), 7);
        assert_eq!(last_author(&touches, 4, 0), NONE);

        touches.apply_rows(AxisOp::Remove { at: 7, count: 1 });
        assert_eq!(last_author(&touches, 7, 0), NONE);
    }
}
