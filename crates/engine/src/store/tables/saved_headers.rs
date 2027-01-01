//! A saved table whose header cells show other names than its columns have. Excel calls
//! such a file damaged, and Sheetwrite 0.8 wrote it after somebody typed in a header.

use std::borrow::Cow;
use std::collections::BTreeSet;

use sheetwrite_base::{same_name, Area, CellPos};
use sheetwrite_document::{
    A1Reference, BlockCell, BlockParts, CellBlock, CellOffset, DocumentObject, HeaderText, MadeBy,
    ObjectChange, ObjectChanges, ObjectKey, ObjectType, Problem, ProblemCode, ProblemObject,
    Table as TableInDocument,
};

use super::header_text::header_text;
use super::WithoutTable;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// A header cell that doesn't show the name of its column.
struct WrongHeader {
    position: usize,
    at: CellPos,
    /// `None` when the cell has no value of its own, so it gets the column's name. A formula
    /// is none: a header can't have one.
    typed: Option<String>,
}

/// A table after its header cells.
struct NamedByCells {
    table: TableInDocument,
    shown: Vec<(CellPos, HeaderText)>,
    /// `None` when they differed only in spellings that are one name: Excel opens that too.
    problem: Option<Problem>,
}

impl CellStore {
    /// Names the columns of new tables by their header cells, as the last step of a load.
    /// Formulas follow. A table whose header row isn't loaded waits for the next load.
    pub(in crate::store) fn name_columns_after_load(&mut self) {
        // A load can write the same table twice.
        let mut seen = BTreeSet::new();
        let mut waiting = std::mem::take(&mut self.objects.unchecked_tables);
        waiting.retain(|key| seen.insert(key.clone()));
        let mut puts = Vec::new();
        let mut cells = Vec::new();
        let mut problems = Vec::new();
        for key in waiting {
            let object = self.document().objects().object(&key);
            let Some((DocumentObject::Table(table), sheet)) = object.zip(self.sheet_of_table(&key))
            else {
                continue;
            };

            let Some(wrong) = self.wrong_headers(sheet, table) else {
                self.objects.unchecked_tables.push(key);
                continue;
            };
            if wrong.is_empty() {
                continue;
            }

            let sheet_name = &self.tabs.names()[sheet];
            let location = A1Reference::new(Some(sheet_name), header_of(table));
            let named = named_by_cells(table, &wrong, location);
            puts.push(ObjectChange::Put {
                scope: key.scope,
                object: DocumentObject::Table(Box::new(named.table)),
            });
            cells.push((sheet, named.shown));
            problems.extend(named.problem);
        }
        if puts.is_empty() {
            return;
        }

        let Some(changes) = ObjectChanges::new(puts) else {
            debug_assert!(false, "each table is there once");
            return;
        };
        let changed = self.change_document(changes.into(), MadeBy::Peer, WithoutTable::ItsCells);
        let previous = match changed {
            Ok(undo) => undo.changes.objects_before().into_owned(),
            Err(refusal) => {
                self.objects.note_refused_load(refusal);
                return;
            }
        };

        for (sheet, shown) in cells {
            for (at, name) in shown {
                let row = usize_from_u32(at.row.index());
                let column = usize_from_u32(at.col.index());
                let own = &self.sheets[sheet].cells;
                let style = own.style_at(own.index(row, column));
                self.set_string(sheet.raw(), row, column, name.as_str(), style);
            }
        }
        self.objects.note_load(previous, problems);
    }

    /// `None` when a header cell isn't loaded: an unread cell isn't an empty one.
    fn wrong_headers(
        &self,
        sheet: SheetHandle,
        table: &TableInDocument,
    ) -> Option<Vec<WrongHeader>> {
        let mut wrong = Vec::new();
        if table.hides_header {
            return Some(wrong);
        }

        let header = header_of(table);
        let first = header.first();
        let block = self.block_before(sheet, header, BlockParts::Content);
        let Some(content) = block.as_ref().ok().and_then(CellBlock::content) else {
            return Some(wrong);
        };

        let columns = table.columns.as_slice().iter().enumerate();
        for ((position, column), at) in columns.zip(header.cells()) {
            let offset = CellOffset {
                row: 0,
                column: at.col.index() - first.col.index(),
            };
            let Some(cell) = content.cell(offset) else {
                continue;
            };
            if matches!(cell, BlockCell::NotLoaded) {
                return None;
            }

            let shows_name = matches!(cell, BlockCell::Text(text) if text == column.name.as_str());
            if !shows_name {
                let typed = header_text(cell).filter(|text| !text.is_empty());
                wrong.push(WrongHeader {
                    position,
                    at,
                    typed: typed.map(Cow::into_owned),
                });
            }
        }

        Some(wrong)
    }

    /// Its header row is checked when a load has brought the cells.
    pub(super) fn check_headers_of(&mut self, key: ObjectKey) {
        self.objects.unchecked_tables.push(key);
    }
}

const fn header_of(table: &TableInDocument) -> Area {
    let first = table.area.first();
    let last = CellPos {
        row: first.row,
        ..table.area.last()
    };

    Area::new(first, last)
}

fn named_by_cells(
    table: &TableInDocument,
    wrong: &[WrongHeader],
    location: A1Reference,
) -> NamedByCells {
    let typed: Vec<_> = wrong
        .iter()
        .filter_map(|header| Some((header.position, header.typed.as_deref()?)))
        .collect();
    let named = table.with_headers(&typed);

    let mut shown = Vec::with_capacity(wrong.len());
    let mut told = Vec::with_capacity(wrong.len());
    for header in wrong {
        let before = &table.columns.as_slice()[header.position].name;
        let after = &named.columns.as_slice()[header.position].name;
        shown.push((header.at, after.clone()));
        if before == after {
            told.push(format!("{} shows its name again", before.as_str()));
        }
        // Another spelling of the same name is no damage.
        if !same_name(before.as_str(), after.as_str()) {
            told.push(format!("{} is {} now", before.as_str(), after.as_str()));
        }
    }

    let count = u32_from_usize(told.len());
    let message = format!(
        "The header cells of table {} did not match its columns: {}.",
        table.name.as_str(),
        told.join(", ")
    );
    let object = ProblemObject {
        object_type: ObjectType::Table,
        id: table.id.clone(),
        name: Some(table.name.as_str().to_owned()),
    };
    let problem = Problem::new(ProblemCode::Repaired, message)
        .at(location)
        .about(object)
        .in_places(count);
    NamedByCells {
        table: named,
        shown,
        problem: (count > 0).then_some(problem),
    }
}
