use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::{Area, CellPos};
use sheetwrite_xlsx::{FileFormula, FormulaKind, FormulaText};

use super::linked_workbooks::LinkedWorkbooks;
use crate::convert::usize_from_u32;
use crate::formula_rewrite::translate_formula;
use crate::formula_xlsx::formula_from_file;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadedFormula, SavedResult};
use crate::store::CellStore;
use crate::types::{CellKey, FormulaEntry};

/// The formulas of a sheet in the order of the file. They wait here until every sheet, name and
/// table of the workbook is in the store.
#[derive(Debug, Default)]
pub(super) struct SheetFormulas {
    formulas: Vec<(CellKey, Source)>,
    saved: FxHashMap<CellKey, Saved>,
    cleared: FxHashSet<CellKey>,
}

#[derive(Debug)]
enum Source {
    Own(Written),
    SharedFirst(u32, Written),
    /// The formula of a group as if it had been copied from its first cell.
    SharedUse(u32),
}

#[derive(Debug)]
struct Written {
    /// In the editor's spelling, with `=`.
    text: String,
    has_unread_link: bool,
}

impl Written {
    /// `None` for a formula that would read another file's cells, which aren't there.
    fn parse(&self, store: &CellStore, sheet: SheetHandle, at: CellKey) -> Option<FormulaEntry> {
        (!self.has_unread_link).then(|| store.parse_file_formula(&self.text, sheet, at))
    }
}

#[derive(Debug, Default)]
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
            let changed = formula_from_file(&linked.text, is_dynamic);
            Written {
                text: format!("={}", changed.as_deref().unwrap_or(&linked.text)),
                has_unread_link: linked.has_unread_link,
            }
        };

        let source = match formula.kind {
            FormulaKind::Normal => Source::Own(spelled(false)),
            // Excel calculates one entered with Ctrl+Shift+Enter over whole ranges too.
            FormulaKind::Array => Source::Own(spelled(true)),
            FormulaKind::Shared(group) if formula.text.is_empty() => Source::SharedUse(group),
            FormulaKind::Shared(group) => Source::SharedFirst(group, spelled(false)),
        };
        let key = (at.row.index(), at.col.index());
        self.formulas.formulas.push((key, source));
    }
}

impl SheetFormulas {
    pub(super) fn save(&mut self, at: CellKey, style: u32, result: Option<SavedResult>) {
        self.saved.insert(at, Saved { style, result });
    }

    /// The first cell of a shared formula may go too: its text stays for the others.
    pub(super) fn clear(&mut self, area: Area) {
        let is_inside = |(row, column): CellKey| {
            let (first, last) = (area.first(), area.last());
            (first.row.index()..=last.row.index()).contains(&row)
                && (first.col.index()..=last.col.index()).contains(&column)
        };
        self.cleared
            .extend(self.saved.keys().copied().filter(|at| is_inside(*at)));
        self.saved.retain(|at, _| !is_inside(*at));
    }

    /// Reads the formulas against the sheets, names and tables that are in the store. One that the
    /// engine can't read goes to `unreadable`, and its saved result stays as a plain value.
    pub(super) fn bind(
        mut self,
        store: &CellStore,
        sheet: SheetHandle,
        styles: &[u32],
        unreadable: &mut Vec<CellKey>,
    ) -> Vec<LoadedFormula> {
        let mut groups: FxHashMap<u32, SharedFirst> = FxHashMap::default();
        let mut bound = Vec::with_capacity(self.formulas.len());
        for (at, source) in self.formulas {
            let entry = match source {
                Source::Own(written) => written.parse(store, sheet, at),
                Source::SharedFirst(group, written) => {
                    let entry = written.parse(store, sheet, at);
                    let first = SharedFirst {
                        at,
                        text: written.text,
                        entry: entry.clone(),
                    };
                    groups.insert(group, first);
                    entry
                }
                // A group without its first cell has no formula to copy.
                Source::SharedUse(group) => groups
                    .get(&group)
                    .and_then(|first| first.copied_to(store, sheet, at)),
            };

            if self.cleared.contains(&at) {
                continue;
            }

            let Saved { style, result } = self.saved.remove(&at).unwrap_or_default();
            let is_unreadable = entry.as_ref().is_none_or(|parsed| parsed.ast.is_none());
            if is_unreadable {
                unreadable.push(at);
            }

            let keeps_formula = !is_unreadable || result.is_none();
            let own_style = styles.get(usize_from_u32(style)).copied();
            bound.push(LoadedFormula {
                at,
                entry: entry.filter(|_| keeps_formula),
                style: own_style.unwrap_or(style),
                saved: result,
            });
        }

        bound
    }
}

/// The formula that the other cells of its group copy.
struct SharedFirst {
    at: CellKey,
    text: String,
    entry: Option<FormulaEntry>,
}

impl SharedFirst {
    /// Moves the parsed formula, which costs no parse, or its text where that could differ.
    fn copied_to(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
        at: CellKey,
    ) -> Option<FormulaEntry> {
        let entry = self.entry.as_ref()?;
        let rows = at.0.cast_signed() - self.at.0.cast_signed();
        let columns = at.1.cast_signed() - self.at.1.cast_signed();
        let moved = store.moved_formula(entry, sheet, (rows, columns));
        Some(moved.unwrap_or_else(|| {
            let text = translate_formula(&self.text, rows, columns);
            store.parse_file_formula(&text, sheet, at)
        }))
    }
}
