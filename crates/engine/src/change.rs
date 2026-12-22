//! The formulas that an edit changed for good.
//!
//! Undo of a structural edit is the edit back, then these. Formulas follow both
//! edits by the same rules, so only the few that don't end where they started
//! are kept.

use wasm_bindgen::prelude::wasm_bindgen;

use crate::calc::{LostReferences, StructuralEdit, WrittenNames};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};

/// A cell outside the edited cells whose source the edit changed. `at` is its
/// place before the edit, which it has again after the edit back.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CellBefore {
    pub(crate) at: AbsCellKey,
    pub(crate) source: SourceBefore,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SourceBefore {
    Formula(String),
    Reference(AbsCellKey),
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
    /// Six numbers for each cell: its sheet, row and column before the edit,
    /// then those of the cell that a reference cell shows. A formula has
    /// `0xffffffff` as its fourth number.
    #[must_use]
    pub fn cells(&self) -> Vec<u32> {
        let numbers = |cell: &CellBefore| {
            let shown = match &cell.source {
                SourceBefore::Reference(target) => *target,
                SourceBefore::Formula(_) => AbsCellKey {
                    sheet: SheetHandle::NONE,
                    row: 0,
                    column: 0,
                },
            };

            [cell.at, shown].map(|key| [key.sheet.raw(), key.row, key.column])
        };

        self.cells.iter().flat_map(numbers).flatten().collect()
    }

    /// The text of each formula, in the order of the cells; empty for a
    /// reference cell.
    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        self.cells
            .iter()
            .map(|cell| match &cell.source {
                SourceBefore::Formula(text) => text.clone(),
                SourceBefore::Reference(_) => String::new(),
            })
            .collect()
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
        let source = entry.source_before(edit, lost, at.sheet, &self.written);
        self.cells
            .extend(source.map(|source| CellBefore { at, source }));
    }
}
