//! The rows of a workbook's tables at one moment, so that it can change while a model is made.

use std::rc::Rc;

use rustc_hash::FxHashMap;
use sheetwrite_document::{PackedColumn, PackedValues, StoredColumnType};

use crate::eval::{fold_case_into, text_from_value};
use crate::families::{is_resident, Module};
use crate::store::relationships::KeyColumn;
use crate::store::CellStore;
use crate::types::Value;

/// A table on a sheet whose rows a save needs.
#[derive(Debug)]
pub struct WantedTable {
    pub id: String,
    /// The columns whose own format shows dates. A cell's format counts before it.
    pub date_columns: Vec<String>,
}

/// The rows of tables on sheets and of calculated columns, as they were at one moment.
#[derive(Debug, Default)]
pub struct ModelRows {
    /// By the ids of the table and the column.
    pub(super) columns: FxHashMap<(String, String), RawColumn>,
}

/// Each value once. Texts that differ only in case are one value, as in Excel's model.
#[derive(Debug, Default)]
pub(super) struct RawColumn {
    /// As in [`PackedColumn`].
    pub(super) ids: Vec<i32>,
    values: Vec<Value>,
    has_plain_number: bool,
    pub(super) has_error: bool,
}

/// Finds the id of a value that was there before.
#[derive(Debug, Default)]
struct RawColumnBuilder {
    column: RawColumn,
    numbers: FxHashMap<u64, i32>,
    texts: FxHashMap<String, i32>,
    logicals: [Option<i32>; 2],
    folded: String,
}

const BLANK_ID: i32 = PackedColumn::FIRST_ID - 1;

impl RawColumnBuilder {
    fn push(&mut self, value: Value, shows_date: bool) {
        let new_id =
            PackedColumn::FIRST_ID + crate::convert::i32_from_usize(self.column.values.len());
        let id = match &value {
            Value::Blank => BLANK_ID,
            Value::Text(text) if text.is_empty() => BLANK_ID,
            Value::Error(_) => {
                self.column.has_error = true;
                BLANK_ID
            }
            Value::Number(number) => {
                self.column.has_plain_number |= !shows_date;
                // Negative zero is zero.
                *self
                    .numbers
                    .entry((number + 0.0).to_bits())
                    .or_insert(new_id)
            }
            Value::Bool(is_true) => *self.logicals[usize::from(*is_true)].get_or_insert(new_id),
            Value::Text(text) => {
                self.folded.clear();
                fold_case_into(text, &mut self.folded);
                if let Some(id) = self.texts.get(self.folded.as_str()) {
                    *id
                } else {
                    self.texts.insert(self.folded.clone(), new_id);
                    new_id
                }
            }
        };
        self.column.ids.push(id);
        if id == new_id {
            self.column.values.push(value);
        }
    }
}

impl RawColumn {
    fn on_sheet(store: &CellStore, column: KeyColumn, is_date_column: bool) -> Self {
        let mut raw = RawColumnBuilder::default();
        for row in 0..column.rows() {
            let value = store.key_value(column, row);
            let shows_date = matches!(value, Value::Number(_))
                && store.key_shows_date(column, row).unwrap_or(is_date_column);
            raw.push(value, shows_date);
        }
        raw.column
    }

    /// The type that Excel gives a column of these values.
    pub(super) fn own_type(&self) -> StoredColumnType {
        let is_logical = |value: &Value| matches!(value, Value::Bool(_));
        if !self.values.is_empty() && self.values.iter().all(is_logical) {
            StoredColumnType::Logical
        } else if self.fits(StoredColumnType::Date)
            && !self.values.is_empty()
            && !self.has_plain_number
        {
            StoredColumnType::Date
        } else if self.fits(StoredColumnType::WholeNumber) {
            StoredColumnType::WholeNumber
        } else if self.fits(StoredColumnType::Decimal) {
            StoredColumnType::Decimal
        } else {
            StoredColumnType::Text
        }
    }

    pub(super) fn fits(&self, column_type: StoredColumnType) -> bool {
        const WHOLE_MAX: f64 = 9_007_199_254_740_991.0;
        let fits = |value: &Value| match (column_type, value) {
            (StoredColumnType::Text, _)
            | (StoredColumnType::Logical, Value::Bool(_))
            | (StoredColumnType::Decimal | StoredColumnType::Date, Value::Number(_)) => true,
            (StoredColumnType::WholeNumber, Value::Number(number)) => {
                number.fract() == 0.0 && number.abs() <= WHOLE_MAX
            }
            // Excel keeps four decimal places.
            (StoredColumnType::Currency, Value::Number(number)) => {
                let units = (number * 10_000.0).round();
                units.abs() <= WHOLE_MAX && units / 10_000.0 - number == 0.0
            }
            _ => false,
        };
        self.values.iter().all(fits)
    }

    /// Whether each row has a value that no other row has.
    pub(super) const fn is_key(&self) -> bool {
        self.values.len() == self.ids.len()
    }

    /// The values must fit the type.
    pub(super) fn packed(self, column_type: StoredColumnType) -> Option<PackedColumn> {
        if column_type != StoredColumnType::Text {
            let number = |value: &Value| match value {
                Value::Number(number) => *number,
                Value::Bool(is_true) => f64::from(u8::from(*is_true)),
                Value::Text(_) | Value::Blank | Value::Error(_) => 0.0,
            };
            let numbers = self.values.iter().map(number).collect();
            return PackedColumn::new(column_type, self.ids, PackedValues::Numbers(numbers));
        }

        // `1` and "1" become the same text.
        let mut texts = RawColumnBuilder::default();
        for value in &self.values {
            let text = text_from_value(value).unwrap_or_default();
            texts.push(Value::text(&*text), false);
        }
        let new_ids = texts.column.ids;
        let new_id = |id: i32| match usize::try_from(id - PackedColumn::FIRST_ID) {
            Ok(place) => new_ids[place],
            Err(_) => id,
        };
        let ids = self.ids.into_iter().map(new_id).collect();
        let values = texts.column.values.into_iter();
        let distinct = values.filter_map(|value| match value {
            Value::Text(text) => Some(text),
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => None,
        });
        PackedColumn::new(
            column_type,
            ids,
            PackedValues::Texts(distinct.collect::<Box<[Rc<str>]>>()),
        )
    }
}

impl ModelRows {
    /// `None` while the code for calculated columns isn't loaded.
    #[must_use]
    pub fn of(store: &CellStore, tables: &[WantedTable]) -> Option<Self> {
        let calculated = store.calculated_columns();
        if !calculated.is_empty() && !is_resident(Module::Dax) {
            return None;
        }

        let mut columns = FxHashMap::default();
        for wanted in tables {
            for (id, column) in store.key_columns_of(&wanted.id) {
                let raw = RawColumn::on_sheet(store, column, wanted.date_columns.contains(&id));
                columns.insert((wanted.id.clone(), id), raw);
            }
        }
        for column in calculated {
            let mut raw = RawColumnBuilder::default();
            let values = store.calculated_column_values(column).unwrap_or_default();
            for value in &*values {
                raw.push(value.clone(), false);
            }
            let ids = (
                column.table_id.as_str().to_owned(),
                column.id.as_str().to_owned(),
            );
            columns.insert(ids, raw.column);
        }
        Some(Self { columns })
    }
}
