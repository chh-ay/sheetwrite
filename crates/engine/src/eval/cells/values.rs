use crate::types::Value;

use super::super::shape::Extent;
use super::{Cells, Rows, RowsOfColumn};

/// The values of an array, row by row.
pub(in crate::eval) struct Values<'c> {
    /// The values of a short array that are left.
    short: std::slice::Iter<'c, Value>,
    /// The array, unless it is short.
    long: Option<&'c Cells<'c>>,
    /// The columns of the rows being read, and how many rows of them are left.
    columns: Vec<RowsOfColumn<'c>>,
    rows_left: usize,
    /// The next value's row, counted from the first of `columns`.
    row: usize,
    column: usize,
    /// The array's row after `columns`.
    next_run: usize,
}

impl<'c> Values<'c> {
    pub(super) fn of(cells: &'c Cells<'c>) -> Self {
        let short = cells.short_values();
        Self {
            short: short.unwrap_or_default().iter(),
            long: short.is_none().then_some(cells),
            columns: Vec::new(),
            rows_left: 0,
            row: 0,
            column: 0,
            next_run: 0,
        }
    }

    /// Out of line: every function that reads all values has this iterator.
    #[inline(never)]
    fn next_in_blocks(&mut self, cells: &'c Cells<'c>) -> Option<Value> {
        if self.rows_left == 0 {
            if self.next_run >= cells.size.rows {
                return None;
            }

            let run = cells.run_from(self.next_run);
            self.next_run += run.count;
            self.columns.clear();
            for index in 0..cells.size.columns {
                self.columns.push(run.rows.column(index));
            }
            self.rows_left = run.count;
            self.row = 0;
        }

        let columns = self.columns.as_slice();
        let value = columns[self.column].value(self.row);
        self.column += 1;
        if self.column == columns.len() {
            self.column = 0;
            self.row += 1;
            self.rows_left -= 1;
        }
        Some(value)
    }
}

impl Iterator for Values<'_> {
    type Item = Value;

    #[inline]
    fn next(&mut self) -> Option<Value> {
        match self.long {
            None => self.short.next().cloned(),
            Some(cells) => self.next_in_blocks(cells),
        }
    }

    /// Goes through whole runs, so that a value costs no search for its place.
    fn fold<B, F: FnMut(B, Value) -> B>(mut self, init: B, mut fold_one: F) -> B {
        let mut folded = self
            .short
            .by_ref()
            .fold(init, |folded, value| fold_one(folded, value.clone()));
        let Some(cells) = self.long else {
            return folded;
        };

        while self.rows_left > 0 {
            let Some(value) = self.next_in_blocks(cells) else {
                break;
            };
            folded = fold_one(folded, value);
        }

        let Extent { rows, columns } = cells.size;
        while self.next_run < rows {
            let run = cells.run_from(self.next_run);
            self.next_run += run.count;
            match run.rows {
                Rows::Same(values) if values.len() == columns => {
                    for _ in 0..run.count {
                        folded = values
                            .iter()
                            .fold(folded, |folded, value| fold_one(folded, value.clone()));
                    }
                }
                Rows::Each(_) | Rows::Same(_) | Rows::Empty | Rows::Counting(_) => {
                    self.columns.clear();
                    self.columns
                        .extend((0..columns).map(|index| run.rows.column(index)));
                    for row in 0..run.count {
                        folded = self
                            .columns
                            .iter()
                            .fold(folded, |folded, column| fold_one(folded, column.value(row)));
                    }
                }
            }
        }
        folded
    }
}
