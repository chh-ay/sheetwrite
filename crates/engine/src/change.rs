//! What an edit changed that the edit back does not restore.
//!
//! Undo of a structural edit is the edit back plus this record. Formulas,
//! defined names and tables follow both edits by the same rules, so the record
//! holds only the few that do not end where they started.

use crate::calc::{LostReferences, StructuralEdit, WrittenNames};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};

/// The text a formula had before an edit, by the cell that holds it after.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FormulaBefore {
    pub(crate) at: AbsCellKey,
    pub(crate) source: String,
}

/// Collects the formulas an edit changes for good while they follow it.
pub(crate) struct LostFormulas<'a> {
    written: WrittenNames<'a>,
    formulas: Vec<FormulaBefore>,
}

impl<'a> LostFormulas<'a> {
    pub(crate) const fn new(written: WrittenNames<'a>) -> Self {
        Self {
            written,
            formulas: Vec::new(),
        }
    }

    /// Follows `edit` in the formula `entry` of `names.sheet`, which is at
    /// `cell` after the edit.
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
            self.keep(entry, edit, &lost, AbsCellKey::from_local(names.sheet, cell));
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
        self.formulas.push(FormulaBefore {
            at,
            source: entry.source_before(edit, lost, &self.written),
        });
    }

    pub(crate) fn into_formulas(self) -> Vec<FormulaBefore> {
        self.formulas
    }
}
