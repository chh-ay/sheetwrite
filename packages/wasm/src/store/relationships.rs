//! Table relationships of the full engine: the definitions core sends
//! and their key checks. Core admits the structure (tables, no cycle); the
//! engine checks the key values, which change with the cells.

use wasm_bindgen::prelude::wasm_bindgen;

use super::CellStore;
use crate::sheet_handle::SheetHandle;
use crate::cells::payload_str_id;
use crate::convert::u32_from_usize;
use crate::data_model::{KeyCell, KeyIndex, KeyProblem, KEY_ERROR, NO_MATCH};
use crate::eval::settled_cell_value;
use crate::tables::{Table, TableColumn};
use crate::types::{string_from_pool_ref, KIND_STRING};

/// Most relationships one workbook may hold; twin of `MAX_RELATIONSHIPS` in
/// `packages/core/src/data-model.ts`.
const MAX_RELATIONSHIPS: usize = 1_024;
/// Strings per relationship in a `setRelationships` payload.
const RELATIONSHIP_STRIDE: usize = 5;

/// Status codes of `relationshipStatus`; twins of `RELATIONSHIP_STATUS` in
/// `packages/core/src/store/data-engine.ts`.
const STATUS_OK: u32 = 0;
const STATUS_MISSING_TABLE: u32 = 1;
const STATUS_MISSING_COLUMN: u32 = 2;
const STATUS_ONE_SIDE_TYPE: u32 = 3;
const STATUS_MANY_SIDE_TYPE: u32 = 4;
const STATUS_DUPLICATE_KEY: u32 = 5;
/// Marks an empty slot of a status record.
const NO_ROW: u32 = u32::MAX;

/// One table column by stable IDs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColumnRef {
    pub(crate) table: String,
    pub(crate) column: String,
}

/// The `to.table` of a calculated column's record. A table ID is never a
/// lone NUL; twin of `CALCULATED_COLUMN_RECORD` in
/// `packages/core/src/store/data-engine.ts`.
pub(crate) const CALCULATED_COLUMN: &str = "\u{0}";

/// The `to.table` of a date column's record. A table ID is never a lone
/// control character; twin of `DATE_COLUMN_RECORD` in
/// `packages/core/src/store/data-engine.ts`.
pub(crate) const DATE_COLUMN: &str = "\u{1}";

/// One relationship: `from` is the many side, `to` the one side.
///
/// The same payload carries the data model's measures, calculated columns
/// and date columns. A record whose `to.table` is empty is a measure, and
/// one whose `to.table` is [`CALCULATED_COLUMN`] is a calculated column:
/// `from.table` is its home table, `from.column` its formula and
/// `to.column` its name. One whose `to.table` is [`DATE_COLUMN`] names in
/// `from` a date table's date column, whose filters replace every filter on
/// its table.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Relationship {
    pub(crate) id: String,
    pub(crate) from: ColumnRef,
    pub(crate) to: ColumnRef,
    /// Whether filters follow the relationship without `USERELATIONSHIP`.
    pub(crate) active: bool,
}

impl Relationship {
    pub(crate) const fn is_measure(&self) -> bool {
        self.to.table.is_empty()
    }

    pub(crate) fn is_calculated_column(&self) -> bool {
        self.to.table == CALCULATED_COLUMN
    }

    pub(crate) fn is_date_column(&self) -> bool {
        self.to.table == DATE_COLUMN
    }

    /// Whether the record joins two table columns: neither a measure, a
    /// calculated column nor a date column.
    pub(crate) fn is_link(&self) -> bool {
        !self.is_measure() && !self.is_calculated_column() && !self.is_date_column()
    }
}

/// Why a relationship's keys do not resolve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RelationshipError {
    MissingTable,
    MissingColumn,
    Keys(KeyProblem),
}

/// The data rows of one table column: where they are on the sheet, or
/// which stored table's column holds them.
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

/// The many-side rows of a relationship mapped to their one-side rows.
pub(crate) struct RelationshipRows {
    /// The one-side row of each many-side row, or a [`KeyIndex::build`] marker.
    pub(crate) rows: Vec<u32>,
    /// The many-side key column.
    pub(crate) from: KeyColumn,
}

impl KeyColumn {
    /// The column's data rows.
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

    /// The data rows of `column`, which belongs to `table`.
    pub(super) fn at(table: &Table, column: &TableColumn) -> Self {
        let first_row = table.row_start + u32::from(table.header_row);
        let end = table.row_end + 1 - u32::from(table.totals_row);
        Self::Cells {
            sheet: table.sheet as usize,
            first_row,
            rows: end.saturating_sub(first_row),
            column: column.column,
        }
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Replaces every relationship, measure, calculated column and date
    /// column with the packed definitions: five strings each, `[id,
    /// fromTable, fromColumn, toTable, toColumn]`, by stable table and column
    /// IDs, `[id, homeTable, formula, "", name]` for a measure, `[id,
    /// homeTable, formula, "\0", name]` for a calculated column, or `[id,
    /// table, column, "\u{1}", ""]` for the date column of a date table.
    /// `inactive` lists the record indices of the inactive relationships,
    /// which filters follow only where a measure's `USERELATIONSHIP` turns
    /// them on. Returns `false`, changing nothing, for a malformed payload.
    #[wasm_bindgen(js_name = setRelationships)]
    pub fn set_relationships(&mut self, strings: Vec<String>, inactive: Vec<u32>) -> bool {
        if !strings.len().is_multiple_of(RELATIONSHIP_STRIDE)
            || strings.len().div_euclid(RELATIONSHIP_STRIDE) > MAX_RELATIONSHIPS
        {
            return false;
        }

        let mut parts = strings.into_iter();
        let mut relationships = Vec::with_capacity(parts.len().div_euclid(RELATIONSHIP_STRIDE));
        while let (Some(id), Some(from_table), Some(from_column), Some(to_table), Some(to_column)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) {
            relationships.push(Relationship {
                id,
                from: ColumnRef {
                    table: from_table,
                    column: from_column,
                },
                to: ColumnRef {
                    table: to_table,
                    column: to_column,
                },
                active: !inactive.contains(&u32_from_usize(relationships.len())),
            });
        }
        self.relationships = (!relationships.is_empty()).then(|| Box::new(relationships));
        // Only model pivots read relationships, so formulas stay clean.
        if self.invalidate_model_pivots() {
            self.settle_pivots();
        }
        true
    }

    /// `[code, firstRow, secondRow, unmatched]` for the relationship with
    /// `id`, or an empty array for an unknown ID. Codes: 0 ok, 1 missing
    /// table, 2 missing column, 3 and 4 a key of the wrong kind on the one
    /// or the many side (`firstRow`), 5 a duplicate one-side key (both
    /// rows). Rows are data-row offsets in their table. `unmatched` counts
    /// the non-blank many-side keys that match no one-side row. The keys
    /// are checked now, from the settled cell values.
    #[wasm_bindgen(js_name = relationshipStatus)]
    pub fn relationship_status(&self, id: &str) -> Vec<u32> {
        // Only the pivot family fills the relationships.
        if self.relationships.is_none() {
            return Vec::new();
        }
        self.relationship_status_family(id)
    }

    /// The `relationshipStatus` record of a relationship that is not saved:
    /// the keys of `fromTable`'s `fromColumn` (the many side) checked against
    /// those of `toTable`'s `toColumn` (the one side). A caller checks a
    /// relationship with it before committing one. Empty while the pivot
    /// family is not loaded; the call asks for it.
    #[wasm_bindgen(js_name = relationshipKeyStatus)]
    pub fn relationship_key_status(
        &self,
        from_table: String,
        from_column: String,
        to_table: String,
        to_column: String,
    ) -> Vec<u32> {
        if !crate::families::is_resident(crate::families::Module::Pivot) {
            return Vec::new();
        }
        self.relationship_key_status_family(from_table, from_column, to_table, to_column)
    }
}

/// The pivot family's bodies of the queries above: entries of its module.
impl CellStore {
    #[inline(never)]
    fn relationship_status_family(&self, id: &str) -> Vec<u32> {
        let Some(relationship) = self.relationships.as_deref().and_then(|relationships| {
            relationships
                .iter()
                .find(|candidate| candidate.is_link() && candidate.id == id)
        }) else {
            return Vec::new();
        };
        self.status_record(relationship).to_vec()
    }

    #[inline(never)]
    fn relationship_key_status_family(
        &self,
        from_table: String,
        from_column: String,
        to_table: String,
        to_column: String,
    ) -> Vec<u32> {
        let relationship = Relationship {
            id: String::new(),
            from: ColumnRef {
                table: from_table,
                column: from_column,
            },
            to: ColumnRef {
                table: to_table,
                column: to_column,
            },
            active: true,
        };
        self.status_record(&relationship).to_vec()
    }
}

impl CellStore {
    /// `[code, firstRow, secondRow, unmatched]` for the keys of `relationship`.
    fn status_record(&self, relationship: &Relationship) -> [u32; 4] {
        match self.relationship_rows(relationship) {
            Ok(RelationshipRows { rows: map, .. }) => {
                // Error keys match no row, so they count as unmatched.
                let unmatched = map
                    .iter()
                    .filter(|&&target| target == NO_MATCH || target == KEY_ERROR)
                    .count();
                [STATUS_OK, NO_ROW, NO_ROW, unmatched as u32]
            }
            Err(RelationshipError::MissingTable) => [STATUS_MISSING_TABLE, NO_ROW, NO_ROW, 0],
            Err(RelationshipError::MissingColumn) => [STATUS_MISSING_COLUMN, NO_ROW, NO_ROW, 0],
            Err(RelationshipError::Keys(KeyProblem::OneSideType { row })) => {
                [STATUS_ONE_SIDE_TYPE, row, NO_ROW, 0]
            }
            Err(RelationshipError::Keys(KeyProblem::ManySideType { row })) => {
                [STATUS_MANY_SIDE_TYPE, row, NO_ROW, 0]
            }
            Err(RelationshipError::Keys(KeyProblem::DuplicateKey { first, second })) => {
                [STATUS_DUPLICATE_KEY, first, second, 0]
            }
        }
    }

    /// The table with stable ID `id`. Tables are kept by slot, so this scans.
    #[inline(never)]
    pub(super) fn table_by_id(&self, id: &str) -> Option<&Table> {
        self.bindings.tables.with_id(id).map(|(_, table)| table)
    }

    /// The key column `column` names, if its table and column exist: a
    /// workbook table's, or else a stored table's.
    pub(crate) fn key_column(&self, column: &ColumnRef) -> Result<KeyColumn, RelationshipError> {
        if let Some(table) = self.table_by_id(&column.table) {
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

    /// The settled value of data row `row` of `column`.
    pub(super) fn key_value(&self, column: KeyColumn, row: u32) -> crate::types::Value {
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
                .map_or(crate::types::Value::Blank, |found| found.value(row)),
        }
    }

    /// The key of data row `row` of `key_column`. Literal text is borrowed from
    /// the string pool; a settled value would copy it into a new `Rc<str>`.
    /// A stored column's text is shared, so its value copies nothing either.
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

    /// Checks both key columns of `relationship` and maps each many-side
    /// row to its one-side row (see [`KeyIndex::build`]). The sorted index is
    /// freed here; the map lives only as long as its caller keeps it.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_payloads_change_nothing_and_an_empty_one_frees_the_model() {
        let mut store = CellStore::new();
        let relationship = ["r", "orders", "customer", "customers", "id"];
        assert!(store.set_relationships(relationship.map(String::from).to_vec(), Vec::new()));

        assert!(!store.set_relationships(vec!["r".into(), "orders".into()], Vec::new()));
        assert!(store.relationships.is_some());

        assert!(store.set_relationships(Vec::new(), Vec::new()));
        assert!(store.relationships.is_none());
    }
}
