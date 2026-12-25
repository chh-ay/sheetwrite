//! A saved table whose header cells show other names than its columns have. Excel calls
//! such a file damaged, and Sheetwrite 0.8 wrote it after somebody typed in a header.

use std::borrow::Cow;

use sheetwrite_base::{Area, CellPos, Col};
use sheetwrite_document::{
    BlockCell, BlockParts, CellOffset, DocumentObject, HeaderText, MadeBy, ObjectChange,
    ObjectChanges, ObjectKey, ObjectType, Problem, ProblemCode, ProblemObject,
    Table as TableInDocument,
};

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::{boolean_text, text_from_value};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::Value;

/// An unread cell isn't an empty one.
struct NotLoaded;

/// A table after its header cells, with the cells that have to show a name.
struct NamedByCells {
    table: TableInDocument,
    shown: Vec<(CellPos, HeaderText)>,
    problem: Problem,
}

/// `None` for a formula too: a header can't have one, so its cell shows the name.
fn header_text(cell: BlockCell<'_>) -> Result<Option<Cow<'_, str>>, NotLoaded> {
    let text = match cell {
        BlockCell::NotLoaded => return Err(NotLoaded),
        BlockCell::Blank | BlockCell::Formula(_) => return Ok(None),
        BlockCell::Text(text) => Cow::Borrowed(text),
        BlockCell::Number(number) => {
            let value = Value::Number(number);
            let shown = text_from_value(&value).ok().map(Cow::into_owned);
            return Ok(shown.map(Cow::Owned));
        }
        BlockCell::Bool(is_true) => Cow::Borrowed(boolean_text(is_true)),
        BlockCell::Error(error) => Cow::Borrowed(error.shown_text()),
    };

    Ok((!text.is_empty()).then_some(text))
}

impl CellStore {
    /// Names the columns of new tables by their header cells, as the last step of a load.
    /// Formulas follow. A table whose header row isn't loaded waits for the next load.
    pub(in crate::store) fn name_columns_after_load(&mut self) {
        let waiting = std::mem::take(&mut self.objects.unchecked_tables);
        let mut puts = Vec::new();
        let mut cells = Vec::new();
        let mut problems = Vec::new();
        for key in waiting {
            let object = self.document().objects().object(&key);
            let Some((DocumentObject::Table(table), sheet)) = object.zip(self.sheet_of_table(&key))
            else {
                continue;
            };

            match self.named_by_cells(sheet, table) {
                Ok(None) => {}
                Ok(Some(named)) => {
                    let object = DocumentObject::Table(Box::new(named.table));
                    let scope = key.scope;
                    puts.push(ObjectChange::Put { scope, object });
                    cells.push((sheet, named.shown));
                    problems.push(named.problem);
                }
                Err(NotLoaded) => self.objects.unchecked_tables.push(key),
            }
        }
        if puts.is_empty() {
            return;
        }

        let changed = ObjectChanges::new(puts)
            .and_then(|changes| self.change_document_objects(changes, MadeBy::Peer).ok());
        let Some(previous) = changed else {
            return;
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

    /// `None` when every cell shows the name of its column.
    fn named_by_cells(
        &self,
        sheet: SheetHandle,
        table: &TableInDocument,
    ) -> Result<Option<NamedByCells>, NotLoaded> {
        if table.hides_header {
            return Ok(None);
        }

        let first = table.area.first();
        let last = CellPos {
            row: first.row,
            col: table.area.last().col,
        };
        let block = self.block_before(sheet, Area::new(first, last), BlockParts::Content);
        let Some(content) = block.as_ref().ok().and_then(|block| block.content()) else {
            return Ok(None);
        };

        let before = table.columns.as_slice();
        let mut changed = Vec::new();
        let mut typed = Vec::new();
        for (position, column) in before.iter().enumerate() {
            let offset = CellOffset {
                row: 0,
                column: u32_from_usize(position),
            };
            let Some(cell) = content.cell(offset) else {
                continue;
            };
            let is_text = matches!(cell, BlockCell::Text(_));
            let text = header_text(cell)?;
            if is_text && text.as_deref() == Some(column.name.as_str()) {
                continue;
            }

            changed.push(position);
            typed.extend(text.map(|text| (position, text)));
        }
        if changed.is_empty() {
            return Ok(None);
        }

        let texts: Vec<_> = typed.iter().map(|(at, text)| (*at, &**text)).collect();
        let named = table.with_headers(&texts);
        let renamed = before.iter().zip(named.columns.as_slice()).enumerate();
        let renamed: Vec<_> = renamed
            .filter(|(position, _)| changed.contains(position))
            .collect();

        let told: Vec<_> = renamed
            .iter()
            .map(|(_, (old, new))| {
                let (old, new) = (old.name.as_str(), new.name.as_str());
                if old == new {
                    format!("{old} shows its name again")
                } else {
                    format!("{old} is {new} now")
                }
            })
            .collect();
        let message = format!(
            "The header cells of table {} did not match its columns: {}.",
            table.name.as_str(),
            told.join(", ")
        );
        let shown = renamed.iter().filter_map(|(position, (_, new))| {
            let col = Col::new(first.col.index() + u32_from_usize(*position))?;
            let at = CellPos {
                row: first.row,
                col,
            };
            Some((at, new.name.clone()))
        });
        let shown = shown.collect();

        let object = ProblemObject {
            object_type: ObjectType::Table,
            id: table.id.clone(),
            name: Some(table.name.as_str().to_owned()),
        };
        let problem = Problem {
            count: Some(u32_from_usize(changed.len())),
            ..Problem::new(ProblemCode::Repaired, message).about(object)
        };

        Ok(Some(NamedByCells {
            table: named,
            shown,
            problem,
        }))
    }

    /// Its header row is checked when a load has brought the cells.
    pub(super) fn check_headers_of(&mut self, key: ObjectKey) {
        self.objects.unchecked_tables.push(key);
    }
}
