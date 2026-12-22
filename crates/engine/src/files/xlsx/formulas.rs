use rustc_hash::FxHashMap;
use sheetwrite_base::CellPos;
use sheetwrite_xlsx::{FileFormula, FormulaKind, FormulaText};

use super::linked_workbooks::LinkedWorkbooks;
use crate::convert::usize_from_u32;
use crate::formula_rewrite::translate_formula;
use crate::formula_xlsx::formula_from_file;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadedFormula, SavedResult};
use crate::store::CellStore;
use crate::types::FormulaEntry;

/// The formulas of a sheet in the order of the file. They wait here until every sheet, name and
/// table of the workbook is in the store.
#[derive(Debug, Default)]
pub(super) struct SheetFormulas {
    formulas: Vec<SheetFormula>,
    saved: FxHashMap<(usize, usize), Saved>,
}

#[derive(Debug)]
struct SheetFormula {
    row: usize,
    column: usize,
    source: Source,
}

#[derive(Debug)]
enum Source {
    /// In the editor's spelling, with `=`.
    Own(String),
    SharedFirst(u32, String),
    /// The formula of a group as if it had been copied from its first cell.
    SharedUse(u32),
}

#[derive(Debug)]
struct Saved {
    style: u32,
    result: Option<SavedResult>,
}

pub(super) struct FormulaReader<'a> {
    formulas: &'a mut SheetFormulas,
    links: &'a LinkedWorkbooks,
}

impl<'a> FormulaReader<'a> {
    pub(super) const fn new(formulas: &'a mut SheetFormulas, links: &'a LinkedWorkbooks) -> Self {
        Self { formulas, links }
    }
}

impl FormulaText for FormulaReader<'_> {
    /// Leaves `text` empty: the formula is kept here, so the block needn't hold it too.
    fn convert(&mut self, at: CellPos, formula: FileFormula<'_>, _text: &mut String) {
        let spelled = |is_dynamic| {
            let linked = self.links.spell(formula.text);
            let text = linked.as_deref().unwrap_or(formula.text);
            let changed = formula_from_file(text, is_dynamic);
            format!("={}", changed.as_deref().unwrap_or(text))
        };

        let source = match formula.kind {
            FormulaKind::Normal => Source::Own(spelled(false)),
            // Excel calculates one entered with Ctrl+Shift+Enter over whole ranges too.
            FormulaKind::Array => Source::Own(spelled(true)),
            FormulaKind::Shared(group) if formula.text.is_empty() => Source::SharedUse(group),
            FormulaKind::Shared(group) => Source::SharedFirst(group, spelled(false)),
        };
        self.formulas.formulas.push(SheetFormula {
            row: usize_from_u32(at.row.index()),
            column: usize_from_u32(at.col.index()),
            source,
        });
    }
}

struct SharedFirst {
    row: usize,
    column: usize,
    text: String,
    entry: FormulaEntry,
}

impl SheetFormulas {
    pub(super) fn save(
        &mut self,
        row: usize,
        column: usize,
        style: u32,
        result: Option<SavedResult>,
    ) {
        self.saved.insert((row, column), Saved { style, result });
    }

    pub(super) fn needed_size(&self) -> (usize, usize) {
        self.formulas.iter().fold((0, 0), |size, formula| {
            (size.0.max(formula.row + 1), size.1.max(formula.column + 1))
        })
    }

    /// Reads the formulas against the sheets, names and tables that are in the store.
    pub(super) fn bind(
        mut self,
        store: &CellStore,
        sheet: SheetHandle,
        styles: &[u32],
    ) -> Vec<LoadedFormula> {
        let mut groups: FxHashMap<u32, SharedFirst> = FxHashMap::default();
        let mut bound = Vec::with_capacity(self.formulas.len());
        for SheetFormula {
            row,
            column,
            source,
        } in self.formulas
        {
            let entry = match source {
                Source::Own(text) => Some(store.parse_file_formula(&text, sheet, row, column)),
                Source::SharedFirst(group, text) => {
                    let entry = store.parse_file_formula(&text, sheet, row, column);
                    let first = SharedFirst {
                        row,
                        column,
                        text,
                        entry: entry.clone(),
                    };
                    groups.insert(group, first);
                    Some(entry)
                }
                // A group without its first cell has no formula to copy.
                Source::SharedUse(group) => groups
                    .get(&group)
                    .map(|first| first.copied_to(store, sheet, row, column)),
            };

            let saved = self.saved.remove(&(row, column));
            let style = saved.as_ref().map_or(0, |saved| saved.style);
            bound.push(LoadedFormula {
                row,
                column,
                entry,
                style: styles.get(usize_from_u32(style)).copied().unwrap_or(style),
                saved: saved.and_then(|saved| saved.result),
            });
        }

        bound
    }
}

impl SharedFirst {
    /// Moves the parsed formula, which costs no parse, or its text where that could differ.
    fn copied_to(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
        row: usize,
        column: usize,
    ) -> FormulaEntry {
        let rows = row as i64 - self.row as i64;
        let columns = column as i64 - self.column as i64;
        let moved = store.moved_formula(&self.entry, sheet, rows, columns);
        moved.unwrap_or_else(|| {
            let text = translate_formula(&self.text, rows as i32, columns as i32);
            store.parse_file_formula(&text, sheet, row, column)
        })
    }
}
