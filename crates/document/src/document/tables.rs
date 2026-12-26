//! What an edit needs to know of the tables on a sheet before it is made.

use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;

use super::Document;
use crate::address::column_id::ColumnId;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChange;
use crate::document::object::change::ObjectChanges;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::table::{HeaderText, Table};

/// Texts put into header cells rename columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedHeaders {
    /// For [`Document::change`], whose result undoes the renaming.
    pub changes: ObjectChanges,
    /// Formulas that name these columns must follow, and the cells show the new
    /// names.
    pub renamed: Vec<RenamedColumn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamedColumn {
    pub table_id: ObjectId,
    pub column_id: ColumnId,
    pub header: CellPos,
    pub before: HeaderText,
    pub after: HeaderText,
}

/// A table keeps a row for data, so removing them all empties the first one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowsToRemove {
    pub removed: Vec<Lines>,
    /// These cells stay and lose their content.
    pub cleared: Vec<Area>,
}

impl Document {
    /// What the texts make of the tables whose header cells they are put into.
    /// Texts for other cells are passed over, and an empty text is a header that
    /// was cleared. The order of the texts counts: `H1` typed twice gives `H1`
    /// and `H12`.
    #[must_use]
    pub fn type_headers(&self, sheet_id: &SheetId, typed: &[(CellPos, &str)]) -> TypedHeaders {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let mut list = Vec::new();
        let mut renamed = Vec::new();

        for table in self.tables(&scope) {
            let headers: Vec<_> = typed
                .iter()
                .filter_map(|(cell, text)| Some((table.header_at(*cell)?, *text)))
                .collect();
            let after = table.with_headers(&headers);
            if after == *table {
                continue;
            }

            renamed.extend(renamed_columns(table, &after));
            list.push(ObjectChange::Put {
                scope: scope.clone(),
                object: DocumentObject::Table(Box::new(after)),
            });
        }

        TypedHeaders {
            changes: ObjectChanges::new(list).unwrap_or_default(),
            renamed,
        }
    }

    /// Which of these rows to remove instead of all of them, so that every table
    /// that keeps its header keeps a row too.
    #[must_use]
    pub fn rows_to_remove(&self, sheet_id: &SheetId, rows: Lines) -> RowsToRemove {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let mut kept_rows = Vec::new();
        let mut cleared = Vec::new();

        for table in self.tables(&scope) {
            let cells = table.cells();
            let loses_all_data = cells
                .data_rows()
                .filter(|data| rows.covers(*data) && !rows.covers(table.area.lines(Axis::Row)));
            let Some(first) = loses_all_data.map(Lines::first) else {
                continue;
            };

            // Without the header, the edit is refused.
            if cells.has_header && rows.first() <= table.area.first().row.index() {
                continue;
            }

            kept_rows.push(first);
            cleared.extend(row_of(table.area, first));
        }

        kept_rows.sort_unstable();
        kept_rows.dedup();

        let mut removed = Vec::new();
        let mut first = rows.first();
        for row in kept_rows {
            if let Some(last) = row.checked_sub(1) {
                removed.extend(Lines::between(Axis::Row, first, last));
            }

            first = row + 1;
        }

        removed.extend(Lines::between(Axis::Row, first, rows.last()));
        RowsToRemove { removed, cleared }
    }

    fn tables(&self, scope: &ObjectScope) -> impl Iterator<Item = &Table> {
        let objects = self.objects.iter(scope, ObjectType::Table);

        objects.filter_map(|object| {
            let DocumentObject::Table(table) = object else {
                return None;
            };

            Some(&**table)
        })
    }
}

fn row_of(area: Area, row: u32) -> Option<Area> {
    Some(area.with_lines(Lines::between(Axis::Row, row, row)?))
}

fn renamed_columns(before: &Table, after: &Table) -> Vec<RenamedColumn> {
    let columns = before
        .columns
        .as_slice()
        .iter()
        .zip(after.columns.as_slice());
    let first = before.area.first();
    let headers = (first.col.index()..).map_while(Col::new);

    columns
        .zip(headers)
        .filter(|((old, new), _)| old.name != new.name)
        .map(|((old, new), column)| RenamedColumn {
            table_id: before.id.clone(),
            column_id: old.id.clone(),
            header: CellPos {
                col: column,
                ..first
            },
            before: old.name.clone(),
            after: new.name.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests;
