use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::Formula;
use sheetwrite_xlsx::{FileFormula, FormulaKind, FormulaText, ObjectFormula};

use super::called_functions::called_functions;
use super::linked_workbooks::LinkedWorkbooks;
use super::outside_data::reads_outside_data;
use crate::convert::usize_from_u32;
use crate::eval::analysis;
use crate::formula_rewrite::translate_formula;
use crate::formula_xlsx::{
    formula_from_file, old_formula_from_file, with_intersections, with_rows_of_columns,
};
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadedFormula, SavedResult};
use crate::store::names::{NamesByValues, NamesOnSheet};
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};

/// The formulas of a sheet in the order of the file. They wait here until every sheet, name and
/// table of the workbook is in the store.
#[derive(Debug, Default)]
pub(super) struct SheetFormulas {
    formulas: Vec<(CellKey, Source)>,
    saved: FxHashMap<CellKey, Saved>,
    shared_groups: FxHashSet<u32>,
    /// Array formulas entered with Ctrl+Shift+Enter.
    old_arrays: FxHashSet<CellKey>,
    has_arrays: bool,
    /// Formulas that were taken out. Others can still copy the text of one.
    removed: FxHashSet<CellKey>,
}

#[derive(Debug)]
pub(super) struct SheetTable {
    pub(super) name: String,
    pub(super) area: Area,
}

/// A formula that the engine can't read, with its text.
#[derive(Debug)]
pub(super) struct Unreadable {
    pub(super) at: CellKey,
    pub(super) text: String,
    pub(super) has_saved_value: bool,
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
    calculation: Calculation,
}

/// How Excel gets the result of a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Calculation {
    /// It reads another file's cells, or a server or program, and only its saved result is there.
    Outside,
    /// It takes one value of a range where a value is asked for. Its text has no `@` there yet.
    OldStyle,
    /// It calculates over whole ranges.
    WholeRanges,
}

/// Reads the formulas of objects, such as a table's column. The names and tables of the workbook
/// are in the store.
pub(super) struct ObjectFormulaReader<'a> {
    links: &'a LinkedWorkbooks,
    store: &'a CellStore,
    names: NamesByValues,
}

impl<'a> ObjectFormulaReader<'a> {
    pub(super) fn new(links: &'a LinkedWorkbooks, store: &'a CellStore) -> Self {
        Self {
            links,
            store,
            names: store.names_by_values(),
        }
    }

    /// The formula as the document has it. `at` is the cell it is written for, and `table` the one
    /// that `[@Price]` means. `None` for one that Sheetwrite can't calculate.
    pub(super) fn read(
        &self,
        formula: &ObjectFormula,
        table: &str,
        sheet: SheetHandle,
        at: CellPos,
    ) -> Option<Formula> {
        let calculation = if formula.is_array {
            Calculation::WholeRanges
        } else {
            Calculation::OldStyle
        };
        let mut written = Written::from_file(&formula.text, table, calculation, self.links);
        let place = (at.row.index(), at.col.index());
        let names = self.names.on_sheet(sheet);
        let entry = written.intersect_and_parse(self.store, names, place)?;
        entry.ast.as_ref()?;

        Formula::new(&written.text)
    }
}

impl Written {
    fn from_file(
        formula: &str,
        table: &str,
        calculation: Calculation,
        links: &LinkedWorkbooks,
    ) -> Self {
        let linked = links.spell(formula);
        let is_outside = linked.has_unread_link || reads_outside_data(formula);
        let found = if is_outside {
            Calculation::Outside
        } else {
            calculation
        };
        let changed = match found {
            Calculation::OldStyle => old_formula_from_file(&linked.text, table),
            Calculation::Outside | Calculation::WholeRanges => {
                formula_from_file(&linked.text, table)
            }
        };

        Self {
            text: format!("={}", changed.as_deref().unwrap_or(&linked.text)),
            calculation: found,
        }
    }

    /// `None` for a formula that Sheetwrite can't calculate. Only here are the names and tables of
    /// the workbook known, so an old-style formula gets its `@` and `[@Price]` now, in its text too.
    fn intersect_and_parse(
        &mut self,
        store: &CellStore,
        names: NamesOnSheet<'_>,
        at: CellKey,
    ) -> Option<FormulaEntry> {
        if let Some(changed) = store.with_own_names_beside_variables(&self.text, names.sheet()) {
            self.text = changed;
        }
        match self.calculation {
            Calculation::Outside => return None,
            Calculation::OldStyle => {
                if let Some(changed) = with_intersections(&self.text, names) {
                    self.text = changed;
                }
                let (row, column) = at;
                let sheet = names.sheet();
                let cell = AbsCellKey { sheet, row, column };
                let has_several_rows = |table: Option<&str>| store.has_several_rows(table, cell);
                if let Some(changed) = with_rows_of_columns(&self.text, has_several_rows) {
                    self.text = changed;
                }
            }
            Calculation::WholeRanges => {}
        }
        Some(store.parse_file_formula(&self.text, names.sheet(), at))
    }
}

#[derive(Debug, Default)]
struct Saved {
    style: u32,
    result: Option<SavedResult>,
}

pub(super) struct FormulaReader<'a> {
    pub(super) formulas: &'a mut SheetFormulas,
    pub(super) links: &'a LinkedWorkbooks,
    pub(super) tables: &'a [SheetTable],
}

impl FormulaReader<'_> {
    fn table_at(&self, at: CellPos) -> &str {
        let mut tables = self.tables.iter();
        let holder = tables.find(|table| table.area.contains(at));
        holder.map_or("", |table| &table.name)
    }
}

impl FormulaText for FormulaReader<'_> {
    /// Leaves `text` empty: the formula is kept here, so the block needn't hold it too.
    fn convert(&mut self, at: CellPos, formula: FileFormula<'_>, _text: &mut String) {
        let table = if formula.text.contains('[') {
            self.table_at(at)
        } else {
            ""
        };
        let spelled =
            |calculation| Written::from_file(formula.text, table, calculation, self.links);

        let source = match formula.kind {
            FormulaKind::Normal => Source::Own(spelled(Calculation::OldStyle)),
            // Excel calculates one entered with Ctrl+Shift+Enter over whole ranges too.
            FormulaKind::Array => Source::Own(spelled(Calculation::WholeRanges)),
            // Excel takes the text of the first cell, whatever the others say.
            FormulaKind::Shared(group)
                if formula.text.is_empty() || self.formulas.shared_groups.contains(&group) =>
            {
                Source::SharedUse(group)
            }
            FormulaKind::Shared(group) => {
                let first = spelled(Calculation::OldStyle);
                self.formulas.shared_groups.insert(group);
                Source::SharedFirst(group, first)
            }
        };
        let key = (at.row.index(), at.col.index());
        self.formulas.has_arrays |= formula.kind == FormulaKind::Array;
        if formula.kind == FormulaKind::Array && !formula.is_marked {
            self.formulas.old_arrays.insert(key);
        }

        self.formulas.formulas.push((key, source));
    }
}

impl SheetFormulas {
    pub(super) fn save(&mut self, at: CellKey, style: u32, result: Option<SavedResult>) {
        self.saved.insert(at, Saved { style, result });
    }

    pub(super) fn has(&self, at: CellKey) -> bool {
        self.saved.contains_key(&at)
    }

    /// Takes the formula of a cell out, if there is one.
    pub(super) fn remove(&mut self, at: CellKey) -> bool {
        let is_formula = self.saved.remove(&at).is_some();
        if is_formula {
            self.removed.insert(at);
        }

        is_formula
    }

    pub(super) const fn has_arrays(&self) -> bool {
        self.has_arrays
    }

    /// The bits of the engine modules with the functions that the formulas name.
    pub(super) fn modules(&self) -> u32 {
        let texts = self.formulas.iter().filter_map(|(_, source)| match source {
            Source::Own(written) | Source::SharedFirst(_, written) => Some(&written.text),
            Source::SharedUse(_) => None,
        });
        let functions = texts.flat_map(|text| called_functions(text));
        let ids = functions.filter_map(analysis::lookup);
        ids.fold(0, |modules, id| modules | analysis::module(id).bit())
    }

    pub(super) fn is_removed(&self, at: CellKey) -> bool {
        self.removed.contains(&at)
    }

    pub(super) fn is_old_array(&self, at: CellKey) -> bool {
        self.old_arrays.contains(&at)
    }

    /// Reads the formulas against the sheets, names and tables that are in the store. One that the
    /// engine can't read goes to `unreadable`, and its saved result stays as a plain value.
    pub(super) fn bind(
        mut self,
        store: &CellStore,
        names: NamesOnSheet<'_>,
        styles: &[u32],
        unreadable: &mut Vec<Unreadable>,
    ) -> Vec<LoadedFormula> {
        let sheet = names.sheet();
        let mut groups: FxHashMap<u32, SharedFirst> = FxHashMap::default();
        let mut bound = Vec::with_capacity(self.formulas.len());
        for (at, source) in self.formulas {
            let (entry, own_text, group) = match source {
                Source::Own(mut written) => {
                    let entry = written.intersect_and_parse(store, names, at);
                    (entry, Some(written.text), None)
                }
                Source::SharedFirst(group, mut written) => {
                    let entry = written.intersect_and_parse(store, names, at);
                    let first = SharedFirst {
                        at,
                        text: written.text,
                        entry: entry.clone(),
                    };
                    groups.insert(group, first);
                    (entry, None, Some(group))
                }
                // A group without its first cell has no formula to copy.
                Source::SharedUse(group) => {
                    let first = groups.get(&group);
                    let entry = first.and_then(|copied| copied.copied_to(store, sheet, at));
                    (entry, None, Some(group))
                }
            };

            if self.removed.contains(&at) {
                continue;
            }

            let Saved { style, mut result } = self.saved.remove(&at).unwrap_or_default();
            let is_unreadable = entry.as_ref().is_none_or(|parsed| parsed.ast.is_none());
            if is_unreadable {
                let first = group.and_then(|index| groups.get(&index));
                let text = own_text.or_else(|| Some(first?.text_at(at)));
                let shown = text.unwrap_or_default();
                // Without a saved result, nothing else of the formula would be left.
                let only_text = (entry.is_none() && !shown.is_empty())
                    .then(|| SavedResult::Text(shown.clone()));
                unreadable.push(Unreadable {
                    at,
                    text: shown,
                    has_saved_value: result.is_some(),
                });
                result = result.or(only_text);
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
    const fn distance_to(&self, at: CellKey) -> (i32, i32) {
        (
            at.0.cast_signed() - self.at.0.cast_signed(),
            at.1.cast_signed() - self.at.1.cast_signed(),
        )
    }

    fn text_at(&self, at: CellKey) -> String {
        let (rows, columns) = self.distance_to(at);
        translate_formula(&self.text, rows, columns)
    }

    /// Moves the parsed formula, which costs no parse, or its text where that could differ.
    fn copied_to(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
        at: CellKey,
    ) -> Option<FormulaEntry> {
        let entry = self.entry.as_ref()?;
        let (rows, columns) = self.distance_to(at);
        let moved = store.moved_formula(entry, sheet, (rows, columns));
        Some(moved.unwrap_or_else(|| {
            let text = translate_formula(&self.text, rows, columns);
            store.parse_file_formula(&text, sheet, at)
        }))
    }
}
