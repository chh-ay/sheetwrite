//! What a pivot over the data model and a measure read of the workbook.

use super::relationships::{
    ColumnRef, KeyColumn, Relationship, RelationshipError, RelationshipRows,
};
use super::stored_tables::StoredTable;
use super::CellStore;
use crate::cells::payload_str_id;
use crate::data_model::{KeyCell, KeyIndex};
use crate::eval::settled_cell_value;
use crate::formula_slots::FormulaStore;
use crate::sheet::SheetData;
use crate::tables::{Table, TableSlots};
use crate::types::{string_from_pool_ref, StringStorage, Value, KIND_STRING};

/// It lends these parts and never the store, so whoever calculates from it can't read
/// anything that a pivot doesn't know of.
#[derive(Clone, Copy)]
pub(crate) struct ModelRows<'a> {
    pub(crate) sheets: &'a [SheetData],
    pub(crate) strings: &'a StringStorage,
    pub(crate) slots: &'a FormulaStore,
    pub(crate) tables: &'a TableSlots,
    pub(crate) stored: &'a [StoredTable],
    /// With the measures, calculated columns and date columns.
    pub(crate) relationships: &'a [Relationship],
}

impl std::fmt::Debug for ModelRows<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModelRows")
            .field("relationships", &self.relationships)
            .finish_non_exhaustive()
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
            relationships: self.relationships.as_deref().map_or(&[][..], Vec::as_slice),
        }
    }
}

impl<'a> ModelRows<'a> {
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

    pub(crate) fn measure(&self, id: &str) -> Option<&'a Relationship> {
        self.measures().find(|record| record.id == id)
    }

    pub(crate) fn measures(&self) -> impl Iterator<Item = &'a Relationship> {
        self.relationships
            .iter()
            .filter(|record| record.is_measure())
    }

    /// Looks in the workbook tables, then in the stored ones.
    pub(crate) fn key_column(&self, column: &ColumnRef) -> Result<KeyColumn, RelationshipError> {
        if let Some(table) = self.table(&column.table) {
            return KeyColumn::of(table, &column.column);
        }
        let (index, table) = self
            .stored_table(&column.table)
            .ok_or(RelationshipError::MissingTable)?;
        let (position, _) = table
            .column_by_id(&column.column)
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
            } => settled_cell_value(
                &self.sheets[sheet],
                self.strings,
                (first_row + row) as usize,
                sheet_column as usize,
                self.slots,
            ),
            KeyColumn::Stored {
                table,
                column: position,
                ..
            } => self
                .stored
                .get(table)
                .and_then(|found| found.columns.get(position as usize))
                .map_or(Value::Blank, |found| found.value(row)),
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
        let one = self.key_column(&relationship.to)?;
        let many = self.key_column(&relationship.from)?;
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

fn data_rows(table: &Table) -> u32 {
    let first_row = table.row_start + u32::from(table.header_row);
    (table.row_end + 1 - u32::from(table.totals_row)).saturating_sub(first_row)
}
