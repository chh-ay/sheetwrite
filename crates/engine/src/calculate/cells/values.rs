use std::ops::Range;

use crate::sheet::cells::encode_str_id;
use crate::sheet::cells::RawCells;
use crate::value::types::FormulaResult;
use crate::value::types::StringStorage;
use crate::value::types::Value;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;

use super::super::spilled_slot;
use super::{Cells, ColumnRows, Rows, RowsOfColumn};

/// What a function does with each value of an array. It is called through a
/// pointer, so that the walk through the array is compiled once.
pub(in crate::calculate) type EachValue<'f> = dyn FnMut(Value) -> FormulaResult<()> + 'f;

/// Reads an array whose cells are asked for row by row. It keeps the rows that
/// it is in, so that a cell costs no search for its place.
pub(in crate::calculate) struct CellsInOrder<'c> {
    cells: &'c Cells,
    rows: Range<usize>,
    columns: Vec<RowsOfColumn<'c>>,
}

impl<'c> CellsInOrder<'c> {
    pub(in crate::calculate) const fn of(cells: &'c Cells) -> Self {
        Self {
            cells,
            rows: 0..0,
            columns: Vec::new(),
        }
    }

    /// [`spilled_slot`] of a cell. A number is stored as the array holds it, and
    /// a text goes to `strings` without a copy.
    #[inline]
    pub(in crate::calculate) fn spilled_slot(
        &mut self,
        row: usize,
        column: usize,
        strings: &mut StringStorage,
    ) -> (u8, u64) {
        if !self.rows.contains(&row) {
            self.enter(row);
        }

        let rows = self.columns[column];
        let index = row - self.rows.start;
        if let RowsOfColumn::Cells(ColumnRows::Each(values)) = rows {
            let (kind, payload) = values.cell(index);
            if kind == KIND_NUMBER && f64::from_bits(payload).is_finite() {
                return (kind, payload);
            }
            if let Some(text) = (kind == KIND_STRING)
                .then(|| values.text(payload))
                .flatten()
            {
                return (kind, encode_str_id(strings.intern(text)));
            }
        }
        spilled_slot(strings, &rows.value(index))
    }

    #[inline(never)]
    fn enter(&mut self, row: usize) {
        let run = self.cells.run_from(row);
        self.rows = run.first..run.first + run.count;
        self.columns.clear();
        self.columns
            .extend((0..self.cells.size.columns).map(|index| run.rows.column(index)));
    }
}

impl Cells {
    /// Whether any value is an error, found without copying one.
    pub(in crate::calculate) fn has_errors(&self) -> bool {
        let is_error = |value: &Value| matches!(value, Value::Error(_));
        if let Some(values) = self.short_values() {
            return values.iter().any(is_error);
        }

        let in_column = |rows: RowsOfColumn<'_>| match rows {
            RowsOfColumn::Counting(_) => false,
            RowsOfColumn::Cells(ColumnRows::Same(value)) => is_error(value),
            RowsOfColumn::Cells(ColumnRows::Each(values)) => {
                let RawCells { kinds, payloads } = values.raw();
                kinds.iter().zip(payloads).any(|(&kind, &payload)| {
                    kind == KIND_ERROR
                        || (kind == KIND_NUMBER && !f64::from_bits(payload).is_finite())
                })
            }
        };
        self.runs().any(|run| {
            let differing = run.rows.distinct_columns().min(self.size.columns);
            (0..differing).any(|index| in_column(run.rows.column(index)))
        })
    }

    /// Every value, row by row, the repeated ones each time. Only for what needs
    /// all of them at once; [`Self::try_each`] and [`Self::runs`] copy none.
    pub(in crate::calculate) fn written_out(&self) -> Vec<Value> {
        if let Some(values) = self.short_values() {
            return values.to_vec();
        }

        let mut values = Vec::with_capacity(self.size.cells());
        let all = self.try_each(&mut |value| {
            values.push(value);
            Ok(())
        });
        debug_assert!(all.is_ok(), "adding a value to a list fails nowhere");
        values
    }

    /// Gives every value to `each`, row by row, up to the first error. It goes
    /// through whole runs, so a value costs no search for its place.
    pub(in crate::calculate) fn try_each(&self, each: &mut EachValue<'_>) -> FormulaResult<()> {
        if let Some(values) = self.short_values() {
            return values.iter().cloned().try_for_each(each);
        }
        if self.size.columns == 1 {
            return self.try_each_in_column(0, each);
        }

        let mut columns: Vec<RowsOfColumn<'_>> = Vec::new();
        for run in self.runs() {
            // One wide row, as TRANSPOSE gives it.
            let wide_row = match run.rows {
                Rows::Same(values) if run.count == 1 => Some(values),
                Rows::Each(_) | Rows::Same(_) | Rows::Empty | Rows::Counting(_) => None,
            };
            if let Some(values) = wide_row.filter(|row| row.len() == self.size.columns) {
                values.iter().cloned().try_for_each(&mut *each)?;
                continue;
            }

            columns.clear();
            columns.extend((0..self.size.columns).map(|index| run.rows.column(index)));
            for row in 0..run.count {
                columns
                    .iter()
                    .try_for_each(|column| each(column.value(row)))?;
            }
        }
        Ok(())
    }

    /// [`Self::try_each`] for one column.
    pub(in crate::calculate) fn try_each_in_column(
        &self,
        index: usize,
        each: &mut EachValue<'_>,
    ) -> FormulaResult<()> {
        self.runs().try_for_each(|run| {
            let column = run.rows.column(index);
            (0..run.count).try_for_each(|row| each(column.value(row)))
        })
    }
}
