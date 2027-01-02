use std::borrow::Cow;

use rustc_hash::FxHashSet;
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::Formula;
use sheetwrite_xlsx::{FileFormula, FormulaKind, FormulaText, ObjectFormula};

use super::linked_workbooks::LinkedWorkbooks;
use super::outside_data::reads_outside_data;
use crate::eval::analysis;
use crate::formula_binding::spell_and_parse;
use crate::formula_xlsx::{formula_from_file, old_formula_from_file};
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{called_functions, Calculation, UnreadFormulas};
use crate::store::names::NamesByValues;
use crate::store::CellStore;
use crate::types::CellKey;

#[derive(Debug)]
pub(super) struct SheetTable {
    pub(super) name: String,
    pub(super) area: Area,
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
        let (spelled, found) = spell(&formula.text, table, calculation, self.links);
        let place = (at.row.index(), at.col.index());
        let names = self.names.on_sheet(sheet);
        let (text, entry) = spell_and_parse(&spelled, found, place, self.store, names);
        entry?.ast.as_ref()?;

        Formula::new(&format!("={text}"))
    }
}

/// The text in the editor's spelling.
fn spell<'t>(
    written: &'t str,
    table: &str,
    calculation: Calculation,
    links: &LinkedWorkbooks,
) -> (Cow<'t, str>, Calculation) {
    let linked = links.spell(written);
    let is_outside = linked.has_unread_link || reads_outside_data(written);
    let found = if is_outside {
        Calculation::Outside
    } else {
        calculation
    };
    let changed = match found {
        Calculation::OldStyle => old_formula_from_file(&linked.text, table),
        Calculation::Outside | Calculation::WholeRanges => formula_from_file(&linked.text, table),
    };
    (changed.map_or(linked.text, Cow::Owned), found)
}

#[derive(Debug, Default)]
pub(super) struct ArrayFormulas {
    pub(super) has_any: bool,
    /// Entered with Ctrl+Shift+Enter.
    pub(super) old: FxHashSet<CellKey>,
}

pub(super) struct FormulaReader<'a> {
    pub(super) formulas: &'a mut UnreadFormulas,
    pub(super) arrays: &'a mut ArrayFormulas,
    pub(super) links: &'a LinkedWorkbooks,
    pub(super) tables: &'a [SheetTable],
}

impl FormulaReader<'_> {
    fn table_at(&self, at: CellPos) -> &str {
        let mut tables = self.tables.iter();
        let holder = tables.find(|table| table.area.contains(at));
        holder.map_or("", |table| &table.name)
    }

    fn spell<'t>(
        &self,
        written: &'t str,
        at: CellPos,
        calculation: Calculation,
    ) -> (Cow<'t, str>, Calculation) {
        let table = if written.contains('[') {
            self.table_at(at)
        } else {
            ""
        };
        spell(written, table, calculation, self.links)
    }
}

impl FormulaText for FormulaReader<'_> {
    /// Leaves `text` empty: the formula is kept here, so the block needn't hold it too.
    fn convert(&mut self, at: CellPos, formula: FileFormula<'_>, _text: &mut String) {
        let key = (at.row.index(), at.col.index());
        match formula.kind {
            FormulaKind::Normal => {
                let (text, calculation) = self.spell(formula.text, at, Calculation::OldStyle);
                self.formulas.push(key, &text, calculation);
            }
            // Excel calculates one entered with Ctrl+Shift+Enter over whole ranges too.
            FormulaKind::Array => {
                let (text, calculation) = self.spell(formula.text, at, Calculation::WholeRanges);
                self.formulas.push(key, &text, calculation);
                self.arrays.has_any = true;
                if !formula.is_marked {
                    self.arrays.old.insert(key);
                }
            }
            // Excel takes the text of the first cell, whatever the others say.
            FormulaKind::Shared(group)
                if formula.text.is_empty() || self.formulas.has_group(group) =>
            {
                self.formulas.push_copy(group, key);
            }
            FormulaKind::Shared(group) => {
                let (text, calculation) = self.spell(formula.text, at, Calculation::OldStyle);
                self.formulas.push_first(group, key, &text, calculation);
            }
        }
    }
}

/// The bits of the engine modules with the functions that the formulas name.
pub(super) fn modules_of(formulas: &UnreadFormulas) -> u32 {
    let functions = formulas.texts().flat_map(called_functions);
    let ids = functions.filter_map(analysis::lookup);
    ids.fold(0, |modules, id| modules | analysis::module(id).bit())
}
