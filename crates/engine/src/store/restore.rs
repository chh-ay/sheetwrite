//! Putting back what a structural edit changed for good.

use super::*;
use crate::change::{Before, CellBefore, SourceBefore};
use crate::convert::usize_from_u32;

impl CellStore {
    /// Puts back the tables, defined names and cells that `before` records,
    /// after the edit back has run. The next commit recalculates them. Returns
    /// `false` when a cell had no memory left for its source.
    pub(crate) fn restore(&mut self, before: Before) -> bool {
        self.restore_tables(before.tables);
        self.restore_names(before.names);
        let mut complete = true;
        for cell in before.cells {
            complete &= self.restore_source(cell);
        }
        complete
    }

    /// Tables go back together before any formula binds to them, since a
    /// formula can read several.
    fn restore_tables(&mut self, tables: Vec<Table>) {
        let replaced: Vec<_> = tables
            .into_iter()
            .map(|table| {
                let slots = &mut self.bindings.tables;
                match slots.with_id(&table.id).map(|(slot, _)| slot) {
                    Some(slot) => (slot, slots.replace(slot, table)),
                    None => (slots.insert(table), None),
                }
            })
            .collect();
        for (slot, previous) in replaced {
            self.after_table_edit(slot, previous.as_ref());
        }
    }

    /// Gives the cell its source again and keeps its style, which a structural
    /// edit never changes outside the edited cells.
    fn restore_source(&mut self, CellBefore { at, source }: CellBefore) -> bool {
        let (row, column) = (usize_from_u32(at.row), usize_from_u32(at.column));
        let cells = &self.sheets[at.sheet].cells;
        let style = cells.style_at(cells.index(row, column));
        let entry = match source {
            SourceBefore::Formula(text) => {
                self.parse_formula_entry(&text, at.sheet, at.row, at.column)
            }
            SourceBefore::Reference(target) => FormulaEntry::reference(target),
        };
        let revision = self.local_dirty_revision();
        self.replace_cell_source(CellSourceWrite {
            sheet: at.sheet,
            row,
            column,
            kind: KIND_FORMULA,
            payload: 0,
            style,
            source: Some(entry),
            revision,
            hydrating: false,
        })
    }
}
