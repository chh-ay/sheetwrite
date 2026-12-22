//! What an edit changed that the edit back does not restore.
//!
//! Undo of a structural edit is the edit back, then this record. Formulas,
//! defined names and tables follow both edits by the same rules, so the record
//! holds only the few that do not end where they started.

use crate::calc::{LostReferences, NamedRangeRef, StructuralEdit, WrittenNames};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::tables::Table;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};

/// What an edit changed for good, as it was before. Tables go back first, then
/// names, then cells, because each is written in terms of the ones before it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Before {
    pub(crate) tables: Vec<Table>,
    pub(crate) names: Vec<NameBefore>,
    pub(crate) cells: Vec<CellBefore>,
}

/// A defined name in one scope: a sheet's, or `None` for the workbook's.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NameBefore {
    Range(NamedRangeRef),
    Formula {
        name: String,
        scope: Option<SheetHandle>,
        source: String,
    },
}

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
