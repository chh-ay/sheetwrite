//! What an edit needs to know of the tables on a sheet before it is made.

use std::collections::BTreeSet;

use sheetwrite_base::{name_key, Area, Axis, CellPos, LineShift, Lines, Shift};

use super::Document;
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectChange;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::rules::workbook_names;
use crate::table::{HeaderText, Table};

/// Texts put into header cells rename columns.
#[derive(Clone, Debug)]
pub struct TypedHeaders {
    /// The tables with their new names.
    pub tables: Vec<ObjectChange>,
    /// What each header cell that was typed into must show.
    pub shown: Vec<(CellPos, HeaderText)>,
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
        let mut tables = Vec::new();
        let mut shown = Vec::new();

        for table in self.tables(&scope) {
            let headers: Vec<_> = typed
                .iter()
                .filter_map(|(cell, text)| Some((table.header_at(*cell)?, *text)))
                .collect();
            if headers.is_empty() {
                continue;
            }

            let after = table.with_headers(&headers);
            let typed_into: BTreeSet<_> = headers.iter().map(|(position, _)| *position).collect();
            // The first row of the table is its header.
            let named = table.area.cells().zip(after.columns.as_slice());
            shown.extend(
                named
                    .enumerate()
                    .filter(|(position, _)| typed_into.contains(position))
                    .map(|(_, (cell, column))| (cell, column.name.clone())),
            );

            if after != *table {
                tables.push(ObjectChange::Put {
                    scope: scope.clone(),
                    object: DocumentObject::Table(Box::new(after)),
                });
            }
        }

        TypedHeaders { tables, shown }
    }

    /// The table with a name, in any letter case, and where it is.
    #[must_use]
    pub fn table_named(&self, name: &str) -> Option<(SheetId, &Table)> {
        let key = self
            .objects
            .named(&[ObjectType::Table], &name_key(name))
            .next()?;
        let DocumentObject::Table(table) = self.objects.object(&key)? else {
            return None;
        };

        match key.scope {
            ObjectScope::Sheet(sheet_id) => Some((sheet_id, table)),
            ObjectScope::Workbook => None,
        }
    }

    /// Whether a table or a defined name has this name, so that a new table can't.
    #[must_use]
    pub fn is_table_name_taken(&self, name: &str) -> bool {
        workbook_names::is_taken(&self.objects, name)
    }

    /// The header cells of the columns that this shift has just brought into tables, with
    /// the names that they must show.
    #[must_use]
    pub fn inserted_headers(&self, sheet_id: &SheetId, shift: Shift) -> Vec<(CellPos, HeaderText)> {
        let (lines, rows) = match shift {
            Shift::Lines(lines) => (lines, None),
            Shift::Part(part) => (part.shift(), Some(part.across())),
            Shift::Cut(_) => return Vec::new(),
        };
        let LineShift::Insert(inserted) = lines else {
            return Vec::new();
        };
        if inserted.axis() != Axis::Column {
            return Vec::new();
        }

        let is_new = |cell: CellPos| {
            inserted.contains(cell.col.index())
                && rows.is_none_or(|across| across.contains(cell.row.index()))
        };
        let scope = ObjectScope::Sheet(sheet_id.clone());
        self.tables(&scope)
            .flat_map(|table| {
                // The first row of the table is its header, unless that is hidden.
                let columns = table.area.cells().zip(table.columns.as_slice());
                columns.filter(|(cell, _)| table.header_at(*cell).is_some())
            })
            .filter(|(cell, _)| is_new(*cell))
            .map(|(cell, column)| (cell, column.name.clone()))
            .collect()
    }

    /// The header cells of tables among these, one row for each table.
    #[must_use]
    pub fn headers_in(&self, sheet_id: &SheetId, cells: Area) -> Vec<Area> {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let on_cells = self.objects.meeting(&scope, ObjectType::Table, &[cells]);
        let tables = on_cells.into_iter().filter_map(|object| {
            if let DocumentObject::Table(table) = object {
                Some(table)
            } else {
                None
            }
        });

        tables
            .filter(|table| !table.hides_header)
            .filter_map(|table| row_of(table.area, table.area.first().row.index()))
            .filter_map(|header| header.intersection(cells))
            .collect()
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

#[cfg(test)]
mod tests;
