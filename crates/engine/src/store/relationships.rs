//! The data model of the document, and which row a relationship leads to. The document says which
//! relationships there can be; here the values of their keys are checked, which change with the
//! cells.

use sheetwrite_document::{ObjectChanges, ObjectType, Relationship};

use super::CellStore;
use crate::data_model::{KeyProblem, KEY_ERROR, NO_MATCH};
use crate::families::{is_resident, Module};
use crate::sheet_handle::SheetHandle;
use crate::tables::{Table, TableColumn};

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

    pub(crate) fn of(table: &Table, column_id: &str) -> Result<Self, RelationshipError> {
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
        let RelationshipRows { rows, .. } = self.model_rows().relationship_rows(relationship)?;
        // An error as a key leads to no row either.
        let unmatched = rows
            .iter()
            .filter(|row| matches!(**row, NO_MATCH | KEY_ERROR));
        Ok(unmatched.count())
    }
}
