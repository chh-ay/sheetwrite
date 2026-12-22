//! The formulas that an edit changed for good.
//!
//! Undo of a structural edit is the edit back, then these. Formulas follow both
//! edits by the same rules, so only the few that don't end where they started
//! are kept.

use wasm_bindgen::prelude::wasm_bindgen;

use super::names::NameScope;
use super::CellStore;
use crate::calc::{Ast, LostReferences, StructuralEdit, WrittenNames};
use crate::sheet_handle::SheetHandle;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};

/// Whether the formula cell at `[sheet, row, column]` stays out of a losses walk.
type CellFilter<'a> = dyn Fn(SheetHandle, u32, u32) -> bool + 'a;

/// A change of a formula's tree on its sheet, then the change back. The way back
/// can change a tree that the change itself left alone.
type RoundTrip<'a> = dyn Fn(&mut Ast, SheetHandle) + 'a;

/// A cell outside the edited cells whose source the edit changed. `at` is its
/// place before the edit, which it has again after the edit back.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CellBefore {
    pub(crate) at: AbsCellKey,
    pub(crate) source: String,
}

/// The formulas outside the edited cells that undoing an edit has to write
/// again, because the edit back does not restore them.
#[wasm_bindgen]
#[derive(Debug)]
pub struct LostFormulas {
    cells: Vec<CellBefore>,
}

impl LostFormulas {
    pub(crate) const fn new(cells: Vec<CellBefore>) -> Self {
        Self { cells }
    }
}

#[wasm_bindgen]
impl LostFormulas {
    /// Three numbers for each cell: its sheet, row and column before the edit.
    #[wasm_bindgen(js_name = cells)]
    #[must_use]
    pub fn cells(&self) -> Vec<u32> {
        self.cells
            .iter()
            .flat_map(|cell| [cell.at.sheet.raw(), cell.at.row, cell.at.column])
            .collect()
    }

    /// The text of each formula, in the order of the cells.
    #[wasm_bindgen(js_name = sources)]
    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        self.cells.iter().map(|cell| cell.source.clone()).collect()
    }
}

/// Follows an edit in the formulas of a sheet and collects the ones it
/// changes for good.
pub(crate) struct LostSources<'a> {
    cells: &'a mut Vec<CellBefore>,
    written: WrittenNames<'a>,
}

impl<'a> LostSources<'a> {
    pub(crate) const fn new(cells: &'a mut Vec<CellBefore>, written: WrittenNames<'a>) -> Self {
        Self { cells, written }
    }

    /// Follows `edit` in the formula `entry` of `names.sheet`, which was at
    /// `cell` before the edit.
    pub(crate) fn follow(
        &mut self,
        entry: &mut FormulaEntry,
        edit: &impl StructuralEdit,
        names: NameScope<'_>,
        cell: CellKey,
    ) {
        let mut lost = LostReferences::default();
        entry.follow_edit(edit, names, &mut lost);
        if !lost.is_empty() {
            self.keep(
                entry,
                edit,
                &lost,
                AbsCellKey::from_local(names.sheet, cell),
            );
        }
    }

    /// Out of line: few formulas of an edit lose a reference.
    #[cold]
    #[inline(never)]
    fn keep(
        &mut self,
        entry: &FormulaEntry,
        edit: &impl StructuralEdit,
        lost: &LostReferences,
        at: AbsCellKey,
    ) {
        let before = entry.source_before(edit, lost, &self.written);

        self.cells
            .extend(before.map(|source| CellBefore { at, source }));
    }
}

/// What undoing a move has to write again, because the move back does not
/// restore it.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct MoveLosses {
    cells: Vec<u32>,
    names: Vec<String>,
}

#[wasm_bindgen]
impl MoveLosses {
    /// Three numbers for each formula cell: its sheet, row and column.
    #[wasm_bindgen(js_name = cells)]
    #[must_use]
    pub fn cells(&self) -> Vec<u32> {
        self.cells.clone()
    }

    /// Each defined name after its sheet and a line break; the sheet is empty
    /// for a name of the workbook.
    #[wasm_bindgen(js_name = names)]
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.names.clone()
    }
}

impl CellStore {
    /// The formulas and names, except the formulas of the cells that `skip`
    /// names, that `there_and_back` does not leave as they were. A name's formula
    /// has no sheet of its own.
    pub(crate) fn losses_there_and_back(
        &self,
        skip: &CellFilter<'_>,
        there_and_back: &RoundTrip<'_>,
    ) -> MoveLosses {
        let changes = |ast: &Ast, sheet| {
            let mut moved = ast.clone();
            there_and_back(&mut moved, sheet);

            moved != *ast
        };
        let cells = SheetHandle::enumerate(self.sheets.iter())
            .filter(|&(sheet, _)| self.sheet_alive[sheet])
            .flat_map(|(sheet, data)| {
                data.formulas
                    .iter(&self.formula_slots)
                    .map(move |((row, column), entry)| (sheet, row, column, entry))
            })
            .filter(|&(sheet, row, column, entry)| {
                let formula = entry.ast.as_ref();
                formula.is_some_and(|ast| !skip(sheet, row, column) && changes(ast, sheet))
            })
            .flat_map(|(sheet, row, column, _)| [sheet.raw(), row, column])
            .collect();

        let names = self
            .bindings
            .names
            .definitions()
            .filter(|(_, _, definition)| changes(&definition.tree(), SheetHandle::NONE))
            .map(|(scope, name, _)| {
                let sheet = scope.map_or_else(String::new, |sheet| sheet.raw().to_string());
                format!("{sheet}\n{name}")
            })
            .collect();

        MoveLosses { cells, names }
    }
}
