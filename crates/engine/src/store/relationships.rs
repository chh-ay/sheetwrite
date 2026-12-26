//! The data model of the document, and which row a relationship leads to. The document says which
//! relationships there can be; here the values of their keys are checked, which change with the
//! cells.

use sheetwrite_document::{
    CalculatedColumn, DateTable, DocumentObject, Measure, ModelColumn, NumberFormat, ObjectChanges,
    ObjectScope, ObjectType, ObjectWriter, OnDemandObject, Relationship, StoredColumnType, StyleId,
};

use super::CellStore;
use crate::cells::payload_str_id;
use crate::convert::usize_from_u32;
use crate::data_model::{KeyCell, KeyIndex, KeyProblem, KEY_ERROR, NO_MATCH};
use crate::eval::settled_cell_value;
use crate::families::{is_resident, Module};
use crate::sheet_handle::SheetHandle;
use crate::tables::{Table, TableColumn};
use crate::types::{string_from_pool_ref, Value, KIND_STRING};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationshipError {
    MissingTable,
    MissingColumn,
    Keys(KeyProblem),
}

impl RelationshipError {
    /// The stable name of the reason, for programs.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::MissingTable => "missing-table",
            Self::MissingColumn => "missing-column",
            Self::Keys(KeyProblem::OneSideType { .. }) => "primary-key-type",
            Self::Keys(KeyProblem::ManySideType { .. }) => "foreign-key-type",
            Self::Keys(KeyProblem::DuplicateKey { .. }) => "duplicate-key",
        }
    }

    /// Where it is, counted from 0 below the header.
    fn rows(self) -> Vec<u32> {
        match self {
            Self::MissingTable | Self::MissingColumn => Vec::new(),
            Self::Keys(KeyProblem::OneSideType { row } | KeyProblem::ManySideType { row }) => {
                vec![row]
            }
            Self::Keys(KeyProblem::DuplicateKey { first, second }) => vec![first, second],
        }
    }
}

/// `{"unmatched":2}`, how many foreign keys lead to no row, or
/// `{"problem":"duplicate-key","rows":[1,4]}`.
#[must_use]
pub fn relationship_answer(keys: Result<usize, RelationshipError>) -> String {
    let mut out = String::new();
    let mut answer = ObjectWriter::open(&mut out);
    match keys {
        Ok(unmatched) => answer.json("unmatched", &unmatched.to_string()),
        Err(error) => {
            answer.string("problem", error.code());
            answer.json("rows", &format!("{:?}", error.rows()));
        }
    }
    answer.close();
    out
}

/// The rows are on the sheet, or in a stored table's column.
#[derive(Clone, Copy, Debug)]
pub(crate) enum KeyColumn {
    Cells {
        sheet: SheetHandle,
        first_row: u32,
        rows: u32,
        column: u32,
    },
    Stored {
        table: usize,
        column: u32,
        rows: u32,
    },
}

pub(crate) struct RelationshipRows {
    /// A row without a match has a [`KeyIndex::build`] marker.
    pub(crate) rows: Vec<u32>,
    pub(crate) from: KeyColumn,
}

impl KeyColumn {
    pub(crate) const fn rows(self) -> u32 {
        match self {
            Self::Cells { rows, .. } | Self::Stored { rows, .. } => rows,
        }
    }

    fn of(table: &Table, column_id: &str) -> Result<Self, RelationshipError> {
        let column = table
            .columns
            .iter()
            .find(|column| column.id == column_id)
            .ok_or(RelationshipError::MissingColumn)?;
        Ok(Self::at(table, column))
    }

    pub(super) fn at(table: &Table, column: &TableColumn) -> Self {
        let first_row = table.row_start + u32::from(table.header_row);
        let end = table.row_end + 1 - u32::from(table.totals_row);
        Self::Cells {
            sheet: table.sheet,
            first_row,
            rows: end.saturating_sub(first_row),
            column: column.column,
        }
    }
}

impl CellStore {
    pub(crate) fn relationships(&self) -> impl Iterator<Item = &Relationship> {
        let objects = self.model_objects(ObjectType::Relationship);
        objects.filter_map(|object| {
            if let OnDemandObject::Relationship(relationship) = object {
                Some(relationship)
            } else {
                None
            }
        })
    }

    pub(crate) fn measures(&self) -> impl Iterator<Item = &Measure> {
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
    pub(crate) fn calculated_columns(&self) -> Vec<&CalculatedColumn> {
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

    fn model_objects(&self, object_type: ObjectType) -> impl Iterator<Item = &OnDemandObject> {
        let objects = self.document().objects();
        objects
            .iter(&ObjectScope::Workbook, object_type)
            .filter_map(DocumentObject::on_demand)
    }

    /// Has the pivots over the data model calculated again if the model is another one, given what
    /// `undo` says of it.
    pub(super) fn model_has_changed(&mut self, undo: &ObjectChanges) {
        let is_of_model = |object_type| {
            matches!(
                object_type,
                ObjectType::Relationship
                    | ObjectType::Measure
                    | ObjectType::CalculatedColumn
                    | ObjectType::DateTable
            )
        };
        if undo.iter().any(|(key, _)| is_of_model(key.object_type)) {
            self.invalidate_model_pivots();
        }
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
                let stored = &self.stored_table_list()[table].columns[usize_from_u32(column)];
                return stored.rows.column_type() == StoredColumnType::Date;
            }
        };

        let mut has_date = false;
        for row in 0..key.rows() {
            match self.key_value(key, row) {
                Value::Blank => {}
                Value::Number(_)
                    if self.cell_shows_date(sheet, first_row + row, column) == Some(true) =>
                {
                    has_date = true;
                }
                Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => {
                    return false
                }
            }
        }
        has_date
    }

    /// `None` for a cell without a number format of its own.
    fn cell_shows_date(&self, sheet: SheetHandle, row: u32, column: u32) -> Option<bool> {
        let cells = &self.sheets[sheet].cells;
        let index = cells.index(usize_from_u32(row), usize_from_u32(column));
        let number = StyleId::from_number(cells.style_at(index));
        let format = self
            .styles
            .get(number)
            .and_then(|style| style.number_format.as_ref());
        format.map(NumberFormat::shows_date)
    }

    /// Checks the keys as the cells are now, also of a relationship that isn't in the model yet.
    /// Gives how many foreign keys lead to no row. `None` while the code for it isn't loaded.
    #[must_use]
    pub fn check_relationship(
        &self,
        relationship: &Relationship,
    ) -> Option<Result<usize, RelationshipError>> {
        is_resident(Module::Pivot).then(|| self.check_relationship_family(relationship))
    }

    #[inline(never)]
    fn check_relationship_family(
        &self,
        relationship: &Relationship,
    ) -> Result<usize, RelationshipError> {
        let RelationshipRows { rows, .. } = self.relationship_rows(relationship)?;
        // An error as a key leads to no row either.
        let unmatched = rows
            .iter()
            .filter(|row| matches!(**row, NO_MATCH | KEY_ERROR));
        Ok(unmatched.count())
    }

    /// Tables are kept by slot, so this scans.
    #[inline(never)]
    pub(super) fn table_by_id(&self, id: &str) -> Option<&Table> {
        self.bindings.tables.with_id(id).map(|(_, table)| table)
    }

    /// Looks in the workbook tables, then in the stored ones.
    pub(crate) fn key_column(&self, column: &ModelColumn) -> Result<KeyColumn, RelationshipError> {
        if let Some(table) = self.table_by_id(column.table_id.as_str()) {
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

    /// The columns of a table on a sheet, by their ids.
    pub(crate) fn key_columns_of(&self, table_id: &str) -> Vec<(String, KeyColumn)> {
        let table = self.table_by_id(table_id);
        let columns = table.into_iter().flat_map(|table| {
            let columns = table.columns.iter();
            columns.map(|column| (column.id.to_string(), KeyColumn::at(table, column)))
        });
        columns.collect()
    }

    /// `None` for a cell without a number format of its own, and for a stored column.
    pub(crate) fn key_shows_date(&self, key: KeyColumn, row: u32) -> Option<bool> {
        let KeyColumn::Cells {
            sheet,
            first_row,
            column,
            ..
        } = key
        else {
            return None;
        };
        self.cell_shows_date(sheet, first_row + row, column)
    }

    pub(crate) fn key_value(&self, key: KeyColumn, row: u32) -> Value {
        match key {
            KeyColumn::Cells {
                sheet,
                first_row,
                column,
                ..
            } => settled_cell_value(
                &self.sheets[sheet],
                &self.strings,
                usize_from_u32(first_row + row),
                usize_from_u32(column),
                &self.formula_slots,
            ),
            KeyColumn::Stored { table, column, .. } => {
                self.stored_table_list()[table].columns[usize_from_u32(column)].value(row)
            }
        }
    }

    /// Literal text is borrowed from the string pool; a settled value would copy it into a new
    /// `Rc<str>`. A stored column's text is shared.
    fn key_cell(&self, key_column: KeyColumn, row: u32) -> KeyCell<'_> {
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
                string_id.and_then(|id| Some((string_from_pool_ref(&self.strings, id)?, id)));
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
