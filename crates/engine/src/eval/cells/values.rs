use crate::types::{FormulaResult, Value};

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
}

impl Cells<'_> {
    /// Gives every value to `each`, row by row, up to the first error. It goes
    /// through whole runs, so a value costs no search for its place.
    pub(in crate::eval) fn try_each(
        &self,
        mut each: impl FnMut(Value) -> FormulaResult<()>,
    ) -> FormulaResult<()> {
        if let Some(values) = self.short_values() {
            return values.iter().cloned().try_for_each(each);
        }
        if self.size.columns == 1 {
            return self.try_each_in_column(0, each);
        }

        let mut columns = Vec::new();
        for run in self.runs() {
            // One wide row, as TRANSPOSE gives it.
            let wide_row = match run.rows {
                Rows::Same(values) if run.count == 1 => Some(values),
                Rows::Each(_) | Rows::Same(_) | Rows::Empty | Rows::Counting(_) => None,
            };
            if let Some(values) = wide_row.filter(|row| row.len() == self.size.columns) {
                values.iter().cloned().try_for_each(&mut each)?;
                continue;
            }

            columns.clear();
            columns.extend((0..self.size.columns).map(|index| run.rows.column(index)));
            (0..run.count).try_for_each(|row| {
                columns
                    .iter()
                    .try_for_each(|column: &RowsOfColumn<'_>| each(column.value(row)))
            })?;
        }
        Ok(())
    }

    /// [`Self::try_each`] for one column.
    pub(in crate::eval) fn try_each_in_column(
        &self,
        index: usize,
        mut each: impl FnMut(Value) -> FormulaResult<()>,
    ) -> FormulaResult<()> {
        self.runs().try_for_each(|run| {
            let column = run.rows.column(index);
            (0..run.count).try_for_each(|row| each(column.value(row)))
        })
    }
}
