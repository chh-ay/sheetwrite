//! Read-only model tables whose rows only Excel's data model holds. The
//! host decodes Excel's column store and sends each column once, as Excel
//! stored it: one data identifier per row and the column's values by
//! identifier. Measures, relationships and model pivots read them as they
//! read workbook tables; nothing edits them.

use std::rc::Rc;

use wasm_bindgen::prelude::wasm_bindgen;

use super::CellStore;
use crate::convert::usize_from_u32;
use crate::types::Value;

/// Excel's data identifier of the first value ([MS-XLDM] 2.3.2.1). Excel
/// writes a blank as 2; the identifiers below this one read as blank.
const FIRST_ID: i32 = 3;
/// Most stored tables one workbook may hold.
const MAX_STORED_TABLES: usize = 1_024;
/// Most columns one stored table may hold.
const MAX_STORED_COLUMNS: usize = 16_384;

/// `kind` of a number column: its values read as numbers.
const KIND_NUMBER: u8 = 0;
/// `kind` of a true/false column: Excel stores 0 and 1.
const KIND_BOOLEAN: u8 = 1;

/// The values of a column by data identifier.
#[derive(Debug)]
enum StoredValues {
    /// Not sent yet: every row reads as blank.
    Pending,
    /// Identifier `k` is text `k - 3`.
    Text(Box<[Rc<str>]>),
    /// Identifier `k` is number `k - 3`.
    Numbers(Box<[f64]>),
    /// Identifier `k` is `(k + base) / magnitude`, Excel's value encoding.
    Arithmetic { base: f64, magnitude: f64 },
}

/// One column of a stored table.
#[derive(Debug)]
pub(crate) struct StoredColumn {
    pub(crate) id: Box<str>,
    boolean: bool,
    /// Excel's data identifier of each row, in Excel's storage order.
    ids: Box<[i32]>,
    values: StoredValues,
}

impl StoredColumn {
    /// The value of data row `row`.
    pub(crate) fn value(&self, row: u32) -> Value {
        let Some(&id) = self.ids.get(usize_from_u32(row)) else {
            return Value::Blank;
        };
        if id < FIRST_ID {
            return Value::Blank;
        }
        let number = match &self.values {
            StoredValues::Pending => return Value::Blank,
            StoredValues::Text(texts) => {
                return texts
                    .get(index_of(id))
                    .map_or(Value::Blank, |text| Value::Text(Rc::clone(text)));
            }
            StoredValues::Numbers(numbers) => match numbers.get(index_of(id)) {
                Some(&number) => number,
                None => return Value::Blank,
            },
            StoredValues::Arithmetic { base, magnitude } => (f64::from(id) + base) / magnitude,
        };
        if self.boolean {
            Value::Bool(number != 0.0)
        } else {
            Value::number(number)
        }
    }
}

/// The dictionary index of data identifier `id`, which is at least [`FIRST_ID`].
fn index_of(id: i32) -> usize {
    usize::try_from(id - FIRST_ID).unwrap_or(usize::MAX)
}

/// One read-only model table.
#[derive(Debug)]
pub(crate) struct StoredTable {
    pub(crate) id: Box<str>,
    pub(crate) name: Box<str>,
    pub(crate) rows: u32,
    pub(crate) columns: Vec<StoredColumn>,
}

impl StoredTable {
    /// The heap bytes the table holds: its names, every column's data
    /// identifiers and its values by identifier.
    pub(crate) fn retained_bytes(&self) -> usize {
        let columns: usize = self
            .columns
            .iter()
            .map(|column| {
                let values = match &column.values {
                    StoredValues::Pending | StoredValues::Arithmetic { .. } => 0,
                    StoredValues::Text(texts) => texts
                        .iter()
                        // An `Rc<str>` holds two counts beside its text.
                        .map(|text| size_of::<Rc<str>>() + 2 * size_of::<usize>() + text.len())
                        .sum(),
                    StoredValues::Numbers(numbers) => size_of_val::<[f64]>(numbers),
                };
                size_of::<StoredColumn>()
                    + column.id.len()
                    + size_of_val::<[i32]>(&column.ids)
                    + values
            })
            .sum();
        self.id.len() + self.name.len() + columns
    }

    pub(crate) fn column_by_id(&self, id: &str) -> Option<(u32, &StoredColumn)> {
        self.columns
            .iter()
            .enumerate()
            .find(|(_, column)| &*column.id == id)
            .and_then(|(index, column)| Some((u32::try_from(index).ok()?, column)))
    }
}

/// Whether every identifier of `ids` is blank or names one of `count` values.
fn ids_fit(ids: &[i32], rows: u32, count: Option<usize>) -> bool {
    ids.len() == usize_from_u32(rows)
        && ids
            .iter()
            .all(|&id| id < FIRST_ID || count.is_none_or(|count| index_of(id) < count))
}

#[wasm_bindgen]
impl CellStore {
    /// Adds the read-only table `id`, or replaces the one with that ID, with
    /// `rows` data rows and the columns `columnIds`, whose values come with
    /// the `setStored…Column` calls; until then a column reads as blank.
    /// Returns `false`, changing nothing, past the table or column limits.
    #[wasm_bindgen(js_name = setStoredTable)]
    pub fn set_stored_table(
        &mut self,
        id: String,
        name: String,
        rows: u32,
        column_ids: Vec<String>,
    ) -> bool {
        let tables = self.stored_tables.get_or_insert_with(Box::default);
        let existing = tables.iter().position(|table| *table.id == *id);
        if column_ids.len() > MAX_STORED_COLUMNS
            || (existing.is_none() && tables.len() >= MAX_STORED_TABLES)
        {
            return false;
        }
        let table = StoredTable {
            id: id.into(),
            name: name.into(),
            rows,
            columns: column_ids
                .into_iter()
                .map(|column| StoredColumn {
                    id: column.into(),
                    boolean: false,
                    ids: Box::default(),
                    values: StoredValues::Pending,
                })
                .collect(),
        };
        match existing {
            Some(index) => tables[index] = table,
            None => tables.push(table),
        }
        self.stored_tables_changed();
        true
    }

    /// Removes every read-only table.
    #[wasm_bindgen(js_name = clearStoredTables)]
    pub fn clear_stored_tables(&mut self) {
        if self.stored_tables.take().is_some() {
            self.stored_tables_changed();
        }
    }

    /// Sets column `column` of stored table `table` to text: `ids` holds
    /// Excel's data identifier of each row (2 blank, `k` from 3 the text
    /// `k - 3`), and text `i` is `text` from the end of text `i - 1` (0 for
    /// the first) to `ends[i]`, in UTF-16 code units. Returns `false`,
    /// changing nothing, for an unknown table or column or identifiers that
    /// do not fit.
    #[wasm_bindgen(js_name = setStoredTextColumn)]
    pub fn set_stored_text_column(
        &mut self,
        table: &str,
        column: u32,
        ids: Vec<i32>,
        text: String,
        ends: Vec<u32>,
    ) -> bool {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut start = 0;
        let mut texts = Vec::with_capacity(ends.len());
        for &end in &ends {
            let end = usize_from_u32(end);
            let Some(slice) = units.get(start..end) else {
                return false;
            };
            texts.push(Rc::from(String::from_utf16_lossy(slice)));
            start = end;
        }
        self.set_stored_column(table, column, ids, false, StoredValues::Text(texts.into()))
    }

    /// Sets column `column` of stored table `table` to numbers by data
    /// identifier: `k` from 3 is `numbers[k - 3]`. `kind` 1 reads 0 and 1 as
    /// FALSE and TRUE. See [`Self::set_stored_text_column`].
    #[wasm_bindgen(js_name = setStoredNumberColumn)]
    pub fn set_stored_number_column(
        &mut self,
        table: &str,
        column: u32,
        kind: u8,
        ids: Vec<i32>,
        numbers: Vec<f64>,
    ) -> bool {
        (kind == KIND_NUMBER || kind == KIND_BOOLEAN)
            && self.set_stored_column(
                table,
                column,
                ids,
                kind == KIND_BOOLEAN,
                StoredValues::Numbers(numbers.into()),
            )
    }

    /// Sets column `column` of stored table `table` to Excel's value
    /// encoding: identifier `k` from 3 is `(k + base) / magnitude`. See
    /// [`Self::set_stored_number_column`].
    #[wasm_bindgen(js_name = setStoredArithmeticColumn)]
    pub fn set_stored_arithmetic_column(
        &mut self,
        table: &str,
        column: u32,
        kind: u8,
        ids: Vec<i32>,
        base: f64,
        magnitude: f64,
    ) -> bool {
        if (kind != KIND_NUMBER && kind != KIND_BOOLEAN)
            || magnitude == 0.0
            || !magnitude.is_finite()
            || !base.is_finite()
        {
            return false;
        }
        self.set_stored_column(
            table,
            column,
            ids,
            kind == KIND_BOOLEAN,
            StoredValues::Arithmetic { base, magnitude },
        )
    }
}

impl CellStore {
    fn set_stored_column(
        &mut self,
        table: &str,
        column: u32,
        ids: Vec<i32>,
        boolean: bool,
        values: StoredValues,
    ) -> bool {
        let count = match &values {
            StoredValues::Text(texts) => Some(texts.len()),
            StoredValues::Numbers(numbers) => Some(numbers.len()),
            StoredValues::Arithmetic { .. } | StoredValues::Pending => None,
        };
        let Some(found) = self
            .stored_tables
            .as_deref_mut()
            .and_then(|tables| tables.iter_mut().find(|candidate| &*candidate.id == table))
        else {
            return false;
        };
        let rows = found.rows;
        let Some(target) = found.columns.get_mut(usize_from_u32(column)) else {
            return false;
        };
        if !ids_fit(&ids, rows, count) {
            return false;
        }
        target.boolean = boolean;
        target.ids = ids.into();
        target.values = values;
        self.stored_tables_changed();
        true
    }

    /// The stored table with ID `id`.
    pub(crate) fn stored_table(&self, id: &str) -> Option<(usize, &StoredTable)> {
        self.stored_tables
            .as_deref()?
            .iter()
            .enumerate()
            .find(|(_, table)| &*table.id == id)
    }

    /// Every stored table, in the order the host sent them.
    pub(crate) fn stored_table_list(&self) -> &[StoredTable] {
        self.stored_tables.as_deref().map_or(&[], Vec::as_slice)
    }

    /// Model pivots read stored tables, so they build again.
    fn stored_tables_changed(&mut self) {
        if self.invalidate_model_pivots() {
            self.settle_pivots();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_column_reads_excel_identifiers_as_its_values() {
        let mut store = CellStore::new();
        assert!(store.set_stored_table(
            "t".into(),
            "T".into(),
            4,
            vec!["a".into(), "b".into(), "c".into()]
        ));
        assert!(store.set_stored_text_column(
            "t",
            0,
            vec![3, 2, 4, 3],
            "EastWest".into(),
            vec![4, 8]
        ));
        assert!(store.set_stored_arithmetic_column(
            "t",
            1,
            KIND_NUMBER,
            vec![4, 2, 137, 3],
            -2.0,
            100.0
        ));
        assert!(store.set_stored_number_column(
            "t",
            2,
            KIND_BOOLEAN,
            vec![3, 4, 2, 4],
            vec![0.0, 1.0]
        ));
        let Some((_, table)) = store.stored_table("t") else {
            panic!("the table is stored");
        };
        let read = |column: usize| -> Vec<Value> {
            (0..4).map(|row| table.columns[column].value(row)).collect()
        };
        assert_eq!(
            read(0),
            vec![
                Value::text("East"),
                Value::Blank,
                Value::text("West"),
                Value::text("East")
            ]
        );
        assert_eq!(
            read(1),
            vec![
                Value::Number(0.02),
                Value::Blank,
                Value::Number(1.35),
                Value::Number(0.01)
            ]
        );
        assert_eq!(
            read(2),
            vec![
                Value::Bool(false),
                Value::Bool(true),
                Value::Blank,
                Value::Bool(true)
            ]
        );
    }

    #[test]
    fn identifiers_that_do_not_fit_change_nothing() {
        let mut store = CellStore::new();
        assert!(store.set_stored_table("t".into(), "T".into(), 2, vec!["a".into()]));
        assert!(!store.set_stored_text_column("t", 0, vec![3, 5], "ab".into(), vec![1, 2]));
        assert!(!store.set_stored_text_column("t", 0, vec![3], "ab".into(), vec![1, 2]));
        assert!(!store.set_stored_text_column("u", 0, vec![3, 3], "ab".into(), vec![1, 2]));
        assert!(!store.set_stored_text_column("t", 1, vec![3, 3], "ab".into(), vec![1, 2]));
        let Some((_, table)) = store.stored_table("t") else {
            panic!("the table is stored");
        };
        assert_eq!(table.columns[0].value(0), Value::Blank);
    }
}
