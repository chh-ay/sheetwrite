//! Where a pivot reads: cells, a table or the data model.

use super::built_from::BuiltFrom;
use super::changed_rows::Pending;
use super::questions::PivotOutput;
use super::SourceRef;
use crate::convert::u32_from_usize;
use crate::eval::settled_cell_value;
use crate::formula_slots::FormulaStore;
use crate::graph::DirtyRect;
use crate::pivot::PivotSource;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::model_rows::ModelRows;
use crate::store::model_source::{model_column_items, ModelSource};
use crate::store::CellStore;
use crate::tables::{Table, TableColumn};
use crate::types::{CellKey, FormulaError, StringStorage, Value};

/// An optional header row, then `rows` data rows from `first`, over `columns` columns from
/// `col_start`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::store) struct SourceRect {
    pub(super) sheet: SheetHandle,
    pub(super) header: Option<u32>,
    pub(super) first: u32,
    pub(super) rows: u32,
    pub(super) col_start: u32,
    pub(super) columns: u32,
}

impl SourceRect {
    pub(in crate::store) fn table(table: &Table) -> Self {
        let first = table.row_start + u32::from(table.header_row);
        let end = table.row_end + 1 - u32::from(table.totals_row);
        Self {
            sheet: table.sheet,
            header: table.header_row.then_some(table.row_start),
            first,
            rows: end.saturating_sub(first),
            col_start: table.col_start,
            columns: table.col_end - table.col_start + 1,
        }
    }

    /// A stored table is on no sheet: no pass changes it, so a pivot over one rebuilds only when
    /// the store replaces it.
    pub(super) const fn stored(rows: u32, columns: u32) -> Self {
        Self {
            sheet: SheetHandle::NONE,
            header: None,
            first: 0,
            rows,
            col_start: 0,
            columns,
        }
    }

    fn bounds(self) -> Option<DirtyRect> {
        let top = self.header.unwrap_or(self.first);
        let bottom = (self.first + self.rows).checked_sub(1)?.max(top);
        DirtyRect::new(
            top as usize,
            self.col_start as usize,
            bottom as usize,
            (self.col_start + self.columns - 1) as usize,
        )
    }

    pub(super) fn meets(self, range: SpillRange) -> bool {
        self.bounds().is_some_and(|bounds| {
            bounds.intersects(DirtyRect {
                row_start: range.anchor.0,
                col_start: range.anchor.1,
                row_end: range.row_end,
                col_end: range.col_end,
            })
        })
    }

    const fn holds_col(self, column: u32) -> bool {
        column >= self.col_start && column - self.col_start < self.columns
    }

    pub(super) fn touch(self, (row, column): CellKey, pending: &mut Pending) {
        if !self.holds_col(column) {
            return;
        }
        if self.header == Some(row) {
            pending.headers = true;
        } else if row >= self.first && row - self.first < self.rows {
            pending.rows.push(row - self.first);
        }
    }

    pub(super) fn touch_rect(self, rect: DirtyRect, pending: &mut Pending) {
        let cols_end = self.col_start + self.columns - 1;
        if rect.col_end < self.col_start || rect.col_start > cols_end {
            return;
        }
        if self
            .header
            .is_some_and(|header| rect.row_start <= header && header <= rect.row_end)
        {
            pending.headers = true;
        }
        let Some(last) = (self.first + self.rows).checked_sub(1) else {
            return;
        };
        let start = rect.row_start.max(self.first);
        let end = rect.row_end.min(last);
        if start <= end {
            pending.rows.extend(start - self.first..=end - self.first);
        }
    }
}

pub(super) struct OpenSource<'a> {
    /// `None` for a stored table, which only a model source reads.
    pub(super) sheet: Option<&'a SheetData>,
    pub(super) strings: &'a StringStorage,
    pub(super) slots: &'a FormulaStore,
    pub(super) rect: SourceRect,
    /// A table's columns are its field names.
    pub(super) names: Option<&'a [TableColumn]>,
    pub(super) model: Option<ModelSource<'a>>,
}

impl PivotSource for OpenSource<'_> {
    fn rows(&self) -> usize {
        self.rect.rows as usize + self.model.as_ref().map_or(0, ModelSource::item_rows)
    }

    fn width(&self) -> usize {
        self.model
            .as_ref()
            .map_or(self.rect.columns as usize, ModelSource::width)
    }

    fn header(&self, field: usize) -> Value {
        if let Some(model) = &self.model {
            return model.header(field);
        }
        if let Some(names) = self.names {
            return names
                .get(field)
                .map_or(Value::Blank, |column| Value::text(column.name.as_str()));
        }
        let (Some(sheet), Some(row)) = (self.sheet, self.rect.header) else {
            return Value::Blank;
        };
        settled_cell_value(
            sheet,
            self.strings,
            row as usize,
            self.rect.col_start as usize + field,
            self.slots,
        )
    }

    fn value(&self, row: usize, field: usize) -> Value {
        if let Some(model) = &self.model {
            return model.value(row, field);
        }
        let Some(sheet) = self.sheet else {
            return Value::Blank;
        };
        settled_cell_value(
            sheet,
            self.strings,
            self.rect.first as usize + row,
            self.rect.col_start as usize + field,
            self.slots,
        )
    }
}

impl CellStore {
    /// Lists at most `limit` items for a filter on the field (see [`model_column_items`]). Another
    /// source or field has none.
    pub(super) fn pivot_field_items(
        &self,
        sheet: SheetHandle,
        index: usize,
        field: usize,
        limit: usize,
    ) -> PivotOutput {
        let column = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))
            .and_then(|pivot| match &pivot.saved.source {
                SourceRef::Model { fields, .. } => fields.get(field),
                SourceRef::Range { .. } | SourceRef::Table(_) | SourceRef::Invalid => None,
            });
        column.map_or_else(PivotOutput::default, |found| {
            model_column_items(&self.model_rows(), found, limit)
        })
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct PivotSourceArea<'a> {
    pub(super) rect: SourceRect,
    pub(super) names: Option<&'a [TableColumn]>,
}

impl<'a> OpenSource<'a> {
    pub(super) fn open(
        built_from: &'a BuiltFrom,
        source: &'a SourceRef,
        rows: ModelRows<'a>,
    ) -> Result<Self, FormulaError> {
        let PivotSourceArea { rect, names } = built_from.area()?;
        let model = match source {
            SourceRef::Model { table, fields } => Some(ModelSource::build(rows, table, fields)?),
            SourceRef::Range { .. } | SourceRef::Table(_) | SourceRef::Invalid => None,
        };
        Ok(Self {
            sheet: rows.sheets.get(rect.sheet.index()),
            strings: rows.strings,
            slots: rows.slots,
            rect,
            names,
            model,
        })
    }
}

impl CellStore {
    pub(super) fn resolve_pivot_source(
        &self,
        source: &SourceRef,
    ) -> Result<PivotSourceArea<'_>, FormulaError> {
        match source {
            SourceRef::Range {
                sheet,
                rows,
                columns,
            } => {
                let (last_row, last_col) = (rows.1 as usize, columns.1 as usize);
                if !self.is_live(*sheet)
                    || !self.sheets[*sheet].cells.contains_cell(last_row, last_col)
                {
                    return Err(FormulaError::Ref);
                }
                Ok(PivotSourceArea {
                    rect: SourceRect {
                        sheet: *sheet,
                        header: Some(rows.0),
                        first: rows.0 + 1,
                        rows: rows.1 - rows.0,
                        col_start: columns.0,
                        columns: columns.1 - columns.0 + 1,
                    },
                    names: None,
                })
            }

            SourceRef::Table(id) => {
                let table = self.model_rows().table(id).ok_or(FormulaError::Ref)?;
                Ok(PivotSourceArea {
                    rect: SourceRect::table(table),
                    names: Some(&table.columns),
                })
            }
            SourceRef::Model { table: id, .. } => {
                if let Some(table) = self.model_rows().table(id) {
                    return Ok(PivotSourceArea {
                        rect: SourceRect::table(table),
                        names: Some(&table.columns),
                    });
                }
                let (_, stored) = self
                    .model_rows()
                    .stored_table(id)
                    .ok_or(FormulaError::Ref)?;
                Ok(PivotSourceArea {
                    rect: SourceRect::stored(stored.rows, u32_from_usize(stored.columns.len())),
                    names: None,
                })
            }
            SourceRef::Invalid => Err(FormulaError::Ref),
        }
    }
}
