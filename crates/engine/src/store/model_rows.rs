//! What a pivot over the data model and a measure read of the workbook.

use sheetwrite_document::{
    CalculatedColumn, DateTable, Document, DocumentObject, Measure, ModelColumn, NumberFormat,
    ObjectScope, ObjectType, OnDemandObject, Relationship, StoredColumnType, Style, StyleId,
    StyleTable,
};

use super::relationships::{KeyColumn, RelationshipError, RelationshipRows};
use super::stored_tables::StoredTable;
use super::tabs::Tabs;
use super::CellStore;
use crate::cells::{payload_num, payload_str_id};
use crate::convert::usize_from_u32;
use crate::data_model::{KeyCell, KeyIndex};
use crate::eval::settled_cell_value;
use crate::formula_slots::FormulaStore;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::tables::{Table, TableSlots};
use crate::types::{string_from_pool_ref, StringStorage, Value, KIND_NUMBER, KIND_STRING};

/// It lends these parts and never the store, so whoever calculates from it can't read
/// anything that a pivot doesn't know of.
#[derive(Clone, Copy)]
pub(crate) struct ModelRows<'a> {
    sheets: &'a [SheetData],
    strings: &'a StringStorage,
    slots: &'a FormulaStore,
    tables: &'a TableSlots,
    stored: &'a [StoredTable],
    styles: &'a StyleTable,
    tabs: &'a Tabs,
    /// With the relationships, measures, calculated columns and date tables, and the formats of
    /// columns.
    document: &'a Document,
}

/// What says which keys show dates, without reading them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeysSeen {
    changed_at: u64,
    has_date_column: Vec<bool>,
}

impl std::fmt::Debug for ModelRows<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ModelRows").finish_non_exhaustive()
    }
}

impl CellStore {
    pub(crate) fn model_rows(&self) -> ModelRows<'_> {
        ModelRows {
            sheets: &self.sheets,
            strings: &self.strings,
            slots: &self.formula_slots,
            tables: &self.bindings.tables,
            stored: self.stored_table_list(),
            styles: &self.styles,
            tabs: &self.tabs,
            document: self.document(),
        }
    }
}

impl<'a> ModelRows<'a> {
    pub(crate) fn tables(&self) -> impl Iterator<Item = &'a Table> {
        self.tables.iter().map(|(_, table)| table)
    }

    pub(crate) const fn stored_tables(&self) -> &'a [StoredTable] {
        self.stored
    }

    pub(crate) fn cell_value(&self, sheet: SheetHandle, row: usize, column: usize) -> Value {
        settled_cell_value(&self.sheets[sheet], self.strings, row, column, self.slots)
    }

    pub(crate) fn column_cells(
        &self,
        sheet: SheetHandle,
        column: u32,
        first_row: u32,
        rows: u32,
    ) -> ColumnCells<'a> {
        ColumnCells {
            sheet: &self.sheets[sheet],
            strings: self.strings,
            slots: self.slots,
            first_row: usize_from_u32(first_row),
            column: usize_from_u32(column),
            rows,
        }
    }

    /// Tables are kept by slot, so this scans.
    pub(crate) fn table(&self, id: &str) -> Option<&'a Table> {
        self.tables.with_id(id).map(|(_, table)| table)
    }

    pub(crate) fn stored_table(&self, id: &str) -> Option<(usize, &'a StoredTable)> {
        let mut tables = self.stored.iter().enumerate();
        tables.find(|(_, table)| &*table.id == id)
    }

    /// Of a workbook table or a stored one.
    pub(crate) fn row_count(&self, id: &str) -> Option<u32> {
        self.table(id)
            .map(data_rows)
            .or_else(|| self.stored_table(id).map(|(_, table)| table.rows))
    }

    pub(crate) fn measure(&self, id: &str) -> Option<&'a Measure> {
        self.measures().find(|measure| measure.id.as_str() == id)
    }

    pub(crate) fn relationships(&self) -> impl Iterator<Item = &'a Relationship> {
        let objects = self.model_objects(ObjectType::Relationship);
        objects.filter_map(|object| {
            if let OnDemandObject::Relationship(relationship) = object {
                Some(relationship)
            } else {
                None
            }
        })
    }

    pub(crate) fn measures(&self) -> impl Iterator<Item = &'a Measure> {
        let objects = self.model_objects(ObjectType::Measure);
        objects.filter_map(|object| {
            if let OnDemandObject::Measure(measure) = object {
                Some(measure)
            } else {
                None
            }
        })
    }

    /// In the order in which people see them.
    pub(crate) fn calculated_columns(&self) -> Vec<&'a CalculatedColumn> {
        let mut columns = Vec::new();
        for object in self.model_objects(ObjectType::CalculatedColumn) {
            if let OnDemandObject::CalculatedColumn(column) = object {
                columns.push(column);
            }
        }
        columns.sort_by_key(|column| column.position);
        columns
    }

    /// A filter on one of these replaces every other filter on its table: the columns that somebody
    /// marked, and as in Excel each primary key that shows dates.
    pub(crate) fn date_columns(&self) -> Vec<ModelColumn> {
        let mut columns = Vec::new();
        for object in self.model_objects(ObjectType::DateTable) {
            if let OnDemandObject::DateTable(DateTable { id, column_id }) = object {
                columns.push(ModelColumn {
                    table_id: id.clone(),
                    column_id: column_id.clone(),
                });
            }
        }
        for relationship in self.relationships() {
            let column = &relationship.primary_key;
            if self
                .key_column(column)
                .is_ok_and(|key| self.is_of_dates(key))
            {
                columns.push(column.clone());
            }
        }
        columns
    }

    /// While this stays the same and so does the model, [`Self::date_columns`] gives the same.
    pub(crate) fn keys_seen(&self) -> KeysSeen {
        let mut seen = KeysSeen {
            changed_at: 0,
            has_date_column: Vec::new(),
        };
        for relationship in self.relationships() {
            let key = self.key_column(&relationship.primary_key);
            if let Ok(KeyColumn::Cells { sheet, column, .. }) = key {
                let changed_at = self.sheets[sheet].cells.changed_at();
                seen.changed_at = seen.changed_at.max(changed_at);
                let shows_date = self.column_shows_date(sheet, column);
                seen.has_date_column.push(shows_date);
            }
        }
        seen
    }

    fn model_objects(&self, object_type: ObjectType) -> impl Iterator<Item = &'a OnDemandObject> {
        self.document
            .objects()
            .iter(&ObjectScope::Workbook, object_type)
            .filter_map(DocumentObject::on_demand)
    }

    /// Whether every filled cell shows a date, and there is one. A text or a plain number ends the
    /// search, so only a column of dates is read whole.
    fn is_of_dates(&self, key: KeyColumn) -> bool {
        let (sheet, first_row, column) = match key {
            KeyColumn::Cells {
                sheet,
                first_row,
                column,
                ..
            } => (sheet, first_row, column),
            KeyColumn::Stored { table, column, .. } => {
                let stored = &self.stored[table].columns[usize_from_u32(column)];
                return stored.rows.column_type() == StoredColumnType::Date;
            }
        };

        let cells = &self.sheets[sheet].cells;
        let column_shows_date = self.column_shows_date(sheet, column);
        let cell_shows_date = |row| {
            let index = cells.index(usize_from_u32(row), usize_from_u32(column));
            let own = StyleId::from_number(cells.style_at(index));
            if own == StyleId::NOT_LISTED {
                column_shows_date
            } else {
                self.styles.get(own).is_some_and(style_shows_date)
            }
        };

        let mut has_date = false;
        for row in 0..key.rows() {
            match self.key_value(key, row) {
                Value::Blank => {}
                Value::Number(_) if cell_shows_date(first_row + row) => has_date = true,
                Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => {
                    return false
                }
            }
        }
        has_date
    }

    /// The number format that its first value shows. `None` is General.
    pub(crate) fn format_of_column(&self, column: &ModelColumn) -> Option<NumberFormat> {
        match self.key_column(column).ok()? {
            KeyColumn::Cells {
                sheet,
                first_row,
                column: place,
                ..
            } => self.format_at(sheet, first_row, place),
            KeyColumn::Stored { .. } => self.format_of_stored(column),
        }
    }

    fn format_of_stored(&self, column: &ModelColumn) -> Option<NumberFormat> {
        let mut tables = self.model_objects(ObjectType::StoredTable);
        let columns = tables.find_map(|object| {
            let OnDemandObject::StoredTable(table) = object else {
                return None;
            };
            (table.id == column.table_id).then_some(&table.columns)
        })?;
        let mut own = columns.as_slice().iter();
        let found = own.find(|one| one.id == column.column_id)?;
        found.number_format.clone().map(NumberFormat::Code)
    }

    /// The cell's own, else that of its column. `None` is General. Rows have no formats on this
    /// branch; #2428 brings them, with one function that asks all three, and replaces this one.
    pub(crate) fn format_at(
        &self,
        sheet: SheetHandle,
        row: u32,
        column: u32,
    ) -> Option<NumberFormat> {
        let cells = &self.sheets[sheet].cells;
        let index = cells.index(usize_from_u32(row), usize_from_u32(column));
        let own = StyleId::from_number(cells.style_at(index));
        let style = if own == StyleId::NOT_LISTED {
            self.document.column_format(self.tabs.id(sheet)?, column)
        } else {
            self.styles.get(own)
        };
        style?.number_format.clone()
    }

    fn column_shows_date(&self, sheet: SheetHandle, column: u32) -> bool {
        let sheet_id = self.tabs.id(sheet);
        let format = sheet_id.and_then(|id| self.document.column_format(id, column));
        format.is_some_and(style_shows_date)
    }

    /// Looks in the workbook tables, then in the stored ones.
    pub(crate) fn key_column(&self, column: &ModelColumn) -> Result<KeyColumn, RelationshipError> {
        if let Some(table) = self.table(column.table_id.as_str()) {
            return KeyColumn::of(table, column.column_id.as_str());
        }
        let (index, table) = self
            .stored_table(column.table_id.as_str())
            .ok_or(RelationshipError::MissingTable)?;
        let (position, _) = table
            .column_by_id(column.column_id.as_str())
            .ok_or(RelationshipError::MissingColumn)?;
        Ok(KeyColumn::Stored {
            table: index,
            column: position,
            rows: table.rows,
        })
    }

    pub(crate) fn key_value(&self, column: KeyColumn, row: u32) -> Value {
        match column {
            KeyColumn::Cells {
                sheet,
                first_row,
                column: sheet_column,
                ..
            } => self.cell_value(
                sheet,
                usize_from_u32(first_row + row),
                usize_from_u32(sheet_column),
            ),
            KeyColumn::Stored {
                table,
                column: position,
                ..
            } => self.stored[table].columns[usize_from_u32(position)].value(row),
        }
    }

    /// Literal text is borrowed from the string pool; a settled value would copy it into a new
    /// `Rc<str>`. A stored column's text is shared.
    fn key_cell(&self, key_column: KeyColumn, row: u32) -> KeyCell<'a> {
        let KeyColumn::Cells {
            sheet,
            first_row,
            column: sheet_column,
            ..
        } = key_column
        else {
            return KeyCell::Value(self.key_value(key_column, row));
        };
        let cells = &self.sheets[sheet].cells;
        let (sheet_row, column) = ((first_row + row) as usize, sheet_column as usize);
        if cells.contains_cell(sheet_row, column) && cells.is_loaded(sheet_row, column) {
            let index = cells.index(sheet_row, column);
            let string_id = (cells.source_kind_at(index) == KIND_STRING)
                .then(|| payload_str_id(cells.source_payload_at(index)));
            let pooled =
                string_id.and_then(|id| Some((string_from_pool_ref(self.strings, id)?, id)));
            if let Some((text, id)) = pooled {
                return KeyCell::Text(text, id);
            }
        }
        KeyCell::Value(self.key_value(key_column, row))
    }

    /// Checks both key columns (see [`KeyIndex::build`]). The sorted index is freed here; the map
    /// lives only as long as its caller keeps it.
    pub(crate) fn relationship_rows(
        &self,
        relationship: &Relationship,
    ) -> Result<RelationshipRows, RelationshipError> {
        let one = self.key_column(&relationship.primary_key)?;
        let many = self.key_column(&relationship.foreign_key)?;
        let keyed = KeyIndex::build(
            one.rows(),
            |row| self.key_cell(one, row),
            many.rows(),
            |row| self.key_cell(many, row),
        )
        .map_err(RelationshipError::Keys)?;
        Ok(RelationshipRows {
            rows: keyed.many_rows,
            from: many,
        })
    }
}

/// Holds the sheet and offsets that a scan of the rows would otherwise look up for every row.
pub(crate) struct ColumnCells<'a> {
    sheet: &'a SheetData,
    strings: &'a StringStorage,
    slots: &'a FormulaStore,
    first_row: usize,
    column: usize,
    /// Rows past these read as BLANK.
    rows: u32,
}

impl ColumnCells<'_> {
    /// Reads a literal number from its payload without building a value; `None` for every other
    /// cell, which [`ColumnCells::value`] reads. This is always inlined: a fold calls it for every
    /// row, and the evaluator's second instance (for calculated columns) would otherwise leave it a
    /// call.
    #[inline(always)]
    pub(crate) fn literal_number(&self, row: u32) -> Option<f64> {
        if row >= self.rows {
            return None;
        }
        let line = self.first_row + usize_from_u32(row);
        if !self.sheet.cells.contains_cell(line, self.column) {
            return None;
        }
        match self.sheet.cells.loaded_source_at(line, self.column) {
            Some((KIND_NUMBER, payload)) => {
                Some(payload_num(payload)).filter(|number| number.is_finite())
            }
            _ => None,
        }
    }

    pub(crate) fn value(&self, row: u32) -> Value {
        if row >= self.rows {
            return Value::Blank;
        }
        settled_cell_value(
            self.sheet,
            self.strings,
            self.first_row + usize_from_u32(row),
            self.column,
            self.slots,
        )
    }
}

fn style_shows_date(style: &Style) -> bool {
    let format = style.number_format.as_ref();
    format.is_some_and(NumberFormat::shows_date)
}

fn data_rows(table: &Table) -> u32 {
    let first_row = table.row_start + u32::from(table.header_row);
    (table.row_end + 1 - u32::from(table.totals_row)).saturating_sub(first_row)
}
