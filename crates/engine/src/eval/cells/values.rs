use crate::types::Value;

use super::{Cells, Few, RowsOfColumn};

/// The values of an array, row by row.
pub(in crate::eval) struct Values<'c> {
    /// The values of a short array that are left.
    short: std::slice::Iter<'c, Value>,
    /// The array, unless it is short.
    long: Option<&'c Cells<'c>>,
    /// The columns of the rows being read, and how many rows of them are left.
    columns: Few<RowsOfColumn<'c>>,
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
            columns: Few::new(),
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
}
