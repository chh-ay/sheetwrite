//! Undo of a structural edit is the edit back, then the formulas kept here. Formulas follow both
//! edits by the same rules, so only the few that don't end where they started are kept.

use super::names::NameScope;
use super::CellStore;
use crate::calc::{any_reference, Ast, LostReferences, StructuralEdit, WrittenNames};
use crate::sheet_handle::SheetHandle;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};
use rustc_hash::FxHashSet;

pub(crate) type CellFilter<'a> = dyn Fn(SheetHandle, u32, u32) -> bool + 'a;

/// A change of a formula's tree on its sheet, then the change back. The way back
/// can change a tree that the change itself left alone.
type RoundTrip<'a> = dyn Fn(&mut Ast, SheetHandle) + 'a;

/// The cell is outside the edited ones. `at` is its place before the edit, which it has again after
/// the edit back.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CellBefore {
    pub(crate) at: AbsCellKey,
    pub(crate) source: String,
}

/// What undoing an edit has to write again, because the edit back does not restore it.
#[derive(Debug)]
pub struct LostFormulas {
    cells: Vec<CellBefore>,
}

impl LostFormulas {
    pub(crate) const fn new(cells: Vec<CellBefore>) -> Self {
        Self { cells }
    }
}

impl LostFormulas {
    #[must_use]
    pub fn cells(&self) -> Vec<u32> {
        self.cells
            .iter()
            .flat_map(|cell| [cell.at.sheet.raw(), cell.at.row, cell.at.column])
            .collect()
    }

    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        self.cells.iter().map(|cell| cell.source.clone()).collect()
    }
}

/// Cells whose formula somebody has kept before the edit. Writing its text again would cost
/// more than the rest of the edit.
pub(crate) type KeptCells = FxHashSet<AbsCellKey>;

pub(crate) struct LostSources<'a> {
    cells: &'a mut Vec<CellBefore>,
    written: WrittenNames<'a>,
    kept: &'a KeptCells,
}

impl<'a> LostSources<'a> {
    pub(crate) const fn new(
        cells: &'a mut Vec<CellBefore>,
        written: WrittenNames<'a>,
        kept: &'a KeptCells,
    ) -> Self {
        Self {
            cells,
            written,
            kept,
        }
    }

    /// `cell` is its place before the edit.
    pub(crate) fn follow(
        &mut self,
        entry: &mut FormulaEntry,
        edit: &impl StructuralEdit,
        names: NameScope<'_>,
        cell: CellKey,
    ) {
        let mut lost = LostReferences::default();
        entry.follow_edit(edit, names, &mut lost);
        let at = AbsCellKey::from_local(names.sheet, cell);
        if !lost.is_empty() && !self.kept.contains(&at) {
            self.keep(entry, edit, &lost, at);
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

/// What undoing a move has to write again, because the move back does not restore it.
#[derive(Debug, Default)]
pub struct MoveLosses {
    cells: Vec<u32>,
    names: Vec<String>,
}

impl MoveLosses {
    #[must_use]
    pub fn cells(&self) -> Vec<u32> {
        self.cells.clone()
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.names.clone()
    }
}

impl CellStore {
    /// Collects the formulas and names that `there_and_back` does not leave as they were, without
    /// the cells that `skip` names. A name's formula has no sheet of its own.
    pub(crate) fn losses_there_and_back(
        &self,
        skip: &CellFilter<'_>,
        there_and_back: &RoundTrip<'_>,
    ) -> MoveLosses {
        let changes = |ast: &Ast, sheet| {
            any_reference(ast, &|reference| {
                let before = reference.clone();
                there_and_back(reference, sheet);
                *reference != before
            })
        };
        let cells = SheetHandle::enumerate(self.sheets.iter())
            .filter(|&(sheet, _)| self.tabs.is_live(sheet))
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
