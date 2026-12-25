//! Only Excel's data model holds the rows of these read-only tables. They arrive from its part of
//! the file, one whole table at a time.

use std::rc::Rc;

use sheetwrite_document::{PackedColumn, PackedValue};

use super::CellStore;
use crate::types::Value;

#[derive(Debug)]
pub(crate) struct StoredColumn {
    pub(crate) id: Box<str>,
    pub(crate) rows: PackedColumn,
}

impl StoredColumn {
    pub(crate) fn value(&self, row: u32) -> Value {
        match self.rows.value(row) {
            PackedValue::Blank => Value::Blank,
            PackedValue::Text(text) => Value::Text(Rc::clone(text)),
            PackedValue::Number(number) => Value::number(number),
            PackedValue::Logical(is_true) => Value::Bool(is_true),
        }
    }
}

#[derive(Debug)]
pub(crate) struct StoredTable {
    pub(crate) id: Box<str>,
    pub(crate) name: Box<str>,
    pub(crate) rows: u32,
    pub(crate) columns: Vec<StoredColumn>,
}

impl StoredTable {
    pub(crate) fn retained_bytes(&self) -> usize {
        let columns = self.columns.iter().map(|column| {
            size_of::<StoredColumn>() + column.id.len() + column.rows.retained_bytes()
        });
        self.id.len() + self.name.len() + columns.sum::<usize>()
    }

    pub(crate) fn column_by_id(&self, id: &str) -> Option<(u32, &StoredColumn)> {
        self.columns
            .iter()
            .enumerate()
            .find(|(_, column)| &*column.id == id)
            .and_then(|(index, column)| Some((u32::try_from(index).ok()?, column)))
    }
}

impl CellStore {
    /// Replaces the table with the same id.
    pub(crate) fn add_stored_table(&mut self, table: StoredTable) {
        let tables = self.stored_tables.get_or_insert_with(Box::default);
        let existing = tables.iter().position(|existing| existing.id == table.id);
        match existing {
            Some(index) => tables[index] = table,
            None => tables.push(table),
        }

        // Model pivots read stored tables, so they build again.
        if self.invalidate_model_pivots() {
            self.settle_pivots();
        }
    }

    pub(crate) fn stored_table(&self, id: &str) -> Option<(usize, &StoredTable)> {
        self.stored_tables
            .as_deref()?
            .iter()
            .enumerate()
            .find(|(_, table)| &*table.id == id)
    }

    /// They are in the order they arrived.
    pub(crate) fn stored_table_list(&self) -> &[StoredTable] {
        self.stored_tables.as_deref().map_or(&[], Vec::as_slice)
    }
}
