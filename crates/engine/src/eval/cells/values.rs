use crate::types::{FormulaResult, Value};

use super::{Cells, Rows, RowsOfColumn};

/// What a function does with each value of an array. It is called through a
/// pointer, so that the walk through the array is compiled once.
pub(in crate::eval) type EachValue<'f> = dyn FnMut(Value) -> FormulaResult<()> + 'f;

impl Cells<'_> {
    /// Every value, row by row, the repeated ones each time. Only for what needs
    /// all of them at once; [`Self::try_each`] and [`Self::runs`] copy none.
    pub(in crate::eval) fn written_out(&self) -> Vec<Value> {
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
    pub(in crate::eval) fn try_each(&self, each: &mut EachValue<'_>) -> FormulaResult<()> {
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
    pub(in crate::eval) fn try_each_in_column(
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
