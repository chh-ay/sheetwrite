//! The data model of the document, and which row a relationship leads to. The document says which
//! relationships there can be; here the values of their keys are checked, which change with the
//! cells.

use sheetwrite_document::{
    CalculatedColumn, DateTable, Measure, ModelColumn, ObjectChanges, ObjectScope, ObjectType,
    OnDemandObject, Relationship, StoredColumnType, StyleId,
};

use super::CellStore;
use crate::cells::payload_str_id;
use crate::convert::usize_from_u32;
use crate::data_model::{KeyCell, KeyIndex, KeyProblem, KEY_ERROR, NO_MATCH};
use crate::eval::number_format::shows_date;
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
        self.model_objects(ObjectType::Relationship, |object| match object {
            OnDemandObject::Relationship(relationship) => Some(relationship),
            _ => None,
        })
    }

    pub(crate) fn measures(&self) -> impl Iterator<Item = &Measure> {
        self.model_objects(ObjectType::Measure, |object| match object {
            OnDemandObject::Measure(measure) => Some(measure),
            _ => None,
        })
    }

    /// In the order in which people see them.
    pub(crate) fn calculated_columns(&self) -> Vec<&CalculatedColumn> {
        let columns = self.model_objects(ObjectType::CalculatedColumn, |object| match object {
            OnDemandObject::CalculatedColumn(column) => Some(column),
            _ => None,
        });
        let mut in_order: Vec<_> = columns.collect();
        in_order.sort_by_key(|column| column.position);
        in_order
    }

    /// A filter on one of these replaces every other filter on its table: the columns that somebody
    /// marked, and as in Excel each primary key that shows dates.
    pub(crate) fn date_columns(&self) -> Vec<ModelColumn> {
        let marked = self.model_objects(ObjectType::DateTable, |object| match object {
            OnDemandObject::DateTable(table) => Some(table),
            _ => None,
        });
        let marked = marked.map(|DateTable { id, column_id }| ModelColumn {
            table_id: id.clone(),
            column_id: column_id.clone(),
        });
        let keys = self.relationships().map(|found| &found.primary_key);
        let dates = keys.filter(|key| self.key_column(key).is_ok_and(|key| self.is_of_dates(key)));
        marked.chain(dates.cloned()).collect()
    }

    fn model_objects<'s, T: 's>(
        &'s self,
        object_type: ObjectType,
        pick: fn(&'s OnDemandObject) -> Option<&'s T>,
    ) -> impl Iterator<Item = &'s T> {
        let objects = self.document().objects();
        objects
            .iter(&ObjectScope::Workbook, object_type)
            .filter_map(move |object| pick(object.on_demand()?))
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
                Value::Number(_) if self.cell_shows_date(sheet, first_row + row, column) => {
                    has_date = true;
                }
                _ => return false,
            }
        }
        has_date
    }

    fn cell_shows_date(&self, sheet: SheetHandle, row: u32, column: u32) -> bool {
        let cells = &self.sheets[sheet].cells;
        let index = cells.index(usize_from_u32(row), usize_from_u32(column));
        let style = self.styles.get(StyleId::from_number(cells.style_at(index)));
        let format = style.and_then(|style| style.number_format.as_ref());
        format.is_some_and(shows_date)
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

    pub(super) fn key_value(&self, column: KeyColumn, row: u32) -> Value {
        match column {
            KeyColumn::Cells {
                sheet,
                first_row,
                column: sheet_column,
                ..
            } => settled_cell_value(
                &self.sheets[sheet],
                &self.strings,
                (first_row + row) as usize,
                sheet_column as usize,
                &self.formula_slots,
            ),
            KeyColumn::Stored {
                table,
                column: position,
                ..
            } => self
                .stored_table_list()
                .get(table)
                .and_then(|found| found.columns.get(position as usize))
                .map_or(Value::Blank, |found| found.value(row)),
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
