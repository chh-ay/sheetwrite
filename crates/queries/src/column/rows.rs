use sheetwrite_document::address::ColumnId;

use super::{Batch, Column, Value};
use crate::budget::OutputBudget;
use crate::buffers::{at, flat_index, row_index};
use crate::limits::{Diagnostic, Limits};

/// The rows that a step reads: all of some columns, or those that filters left.
#[derive(Clone, Copy)]
pub(crate) struct Rows<'a> {
    pub(crate) columns: &'a [Column],
    pub(crate) count: usize,
    pub(crate) selected: Option<&'a [u32]>,
}

impl<'a> Rows<'a> {
    pub(crate) fn value(&self, column: usize, row: usize) -> Result<Value<'a>, Diagnostic> {
        let own_row = if let Some(rows) = self.selected {
            row_index(*at(rows, row)?)?
        } else {
            row
        };

        at(self.columns, column)?.value(own_row)
    }

    pub(crate) fn column_index(&self, id: &ColumnId) -> Result<usize, Diagnostic> {
        self.columns
            .iter()
            .position(|column| column.id() == id)
            .ok_or_else(|| Diagnostic::column(id.as_str()))
    }
}

/// What a run works on. A filter only notes the rows it keeps; [`Self::into_batch`] is the one
/// way to the columns, and leaves the other rows out.
#[derive(Default)]
pub(crate) struct SelectedBatch {
    batch: Batch,
    selected: Option<Vec<u32>>,
}

impl From<Batch> for SelectedBatch {
    fn from(batch: Batch) -> Self {
        Self {
            batch,
            selected: None,
        }
    }
}

impl SelectedBatch {
    pub(crate) fn rows(&self) -> Rows<'_> {
        let all = self.batch.all_rows();
        let Some(selected) = &self.selected else {
            return all;
        };

        Rows {
            count: selected.len(),
            selected: Some(selected),
            ..all
        }
    }

    pub(crate) fn columns(&self) -> &[Column] {
        &self.batch.columns
    }

    /// The caller keeps every length.
    pub(crate) const fn columns_mut(&mut self) -> &mut Vec<Column> {
        &mut self.batch.columns
    }

    pub(crate) fn keep(
        &mut self,
        mut is_kept: impl FnMut(&Rows<'_>, usize) -> Result<bool, Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let rows = self.rows();
        let mut kept = Vec::new();
        for row in 0..rows.count {
            if is_kept(&rows, row)? {
                kept.push(match rows.selected {
                    Some(own_rows) => *at(own_rows, row)?,
                    None => flat_index(row)?,
                });
            }
        }

        self.selected = Some(kept);
        Ok(())
    }

    pub(crate) fn into_batch(self, limits: &Limits) -> Result<Batch, Diagnostic> {
        if self.selected.is_none() {
            return Ok(self.batch);
        }

        let rows = self.rows();
        let mut budget = OutputBudget::new(limits);
        let mut columns = Vec::with_capacity(rows.columns.len());
        for (index, column) in rows.columns.iter().enumerate() {
            let mut kept = Column::new(column.spec.clone());
            for row in 0..rows.count {
                budget.push(&mut kept, rows.value(index, row)?)?;
            }
            columns.push(kept);
        }

        Batch::new(columns, rows.count, limits)
    }

    /// The result of a run, within the byte ceiling.
    pub(crate) fn into_result(self, limits: &Limits) -> Result<Batch, Diagnostic> {
        if self.selected.is_none() {
            self.batch.validate_budget(limits)?;
        }

        self.into_batch(limits)
    }
}
