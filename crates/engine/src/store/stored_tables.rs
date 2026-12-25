//! Only Excel's data model holds the rows of these read-only tables. They arrive from its part of
//! the file, one whole table at a time.

use std::rc::Rc;

use sheetwrite_document::{PackedColumn, PackedValue};

use super::CellStore;
use crate::convert::u32_from_usize;
use crate::types::Value;

#[derive(Debug)]
pub struct StoredColumn {
    pub id: Box<str>,
    pub rows: PackedColumn,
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
pub struct StoredTable {
    pub id: Box<str>,
    pub name: Box<str>,
    pub rows: u32,
    pub columns: Vec<StoredColumn>,
}

impl StoredTable {
    pub(crate) fn retained_bytes(&self) -> usize {
        let columns = self.columns.iter().map(|column| {
            size_of::<StoredColumn>() + column.id.len() + column.rows.retained_bytes()
        });
        self.id.len() + self.name.len() + columns.sum::<usize>()
    }

    pub(crate) fn column_by_id(&self, id: &str) -> Option<(u32, &StoredColumn)> {
        let index = self.columns.iter().position(|column| &*column.id == id)?;
        Some((u32_from_usize(index), &self.columns[index]))
    }
}

#[derive(Debug, Default)]
pub(crate) struct StoredTables {
    /// In the order they arrived.
    list: Vec<StoredTable>,
    /// How many have arrived, those that replaced another one too.
    arrival_count: u64,
}

impl StoredTables {
    /// Replaces the table with the same id.
    fn put(&mut self, table: StoredTable) {
        self.arrival_count += 1;
        let mut tables = self.list.iter_mut();
        match tables.find(|existing| existing.id == table.id) {
            Some(existing) => *existing = table,
            None => self.list.push(table),
        }
    }
}

impl CellStore {
    /// Replaces the table with the same id.
    pub fn add_stored_table(&mut self, table: StoredTable) {
        self.stored_tables
            .get_or_insert_with(Box::default)
            .put(table);
        self.settle_pivots();
    }

    /// They are in the order they arrived.
    pub(crate) fn stored_table_list(&self) -> &[StoredTable] {
        self.stored_tables
            .as_deref()
            .map_or(&[], |tables| &tables.list)
    }

    /// Another number whenever a stored table has arrived.
    pub(crate) fn stored_table_arrivals(&self) -> u64 {
        self.stored_tables
            .as_deref()
            .map_or(0, |tables| tables.arrival_count)
    }
}
