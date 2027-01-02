//! Formulas as they were before a step of an edit that may be taken back.
//!
//! Each is saved whole, bound to its names and tables, before its first change. The way
//! back moves and writes cells again, which rewrites and parses formulas; the saved ones
//! then replace whatever came of that. So nothing is worked out again.
//!
//! The way back can also change a formula that the step left alone. That one is saved on
//! the way back.

use super::{FormulaBits, FormulaId, FormulaStore};
use crate::types::{AbsCellKey, FormulaEntry};

/// A formula and its cell before the step.
pub(crate) type SavedFormula = (AbsCellKey, FormulaEntry);

/// What a step did to formulas.
pub(crate) struct ChangedFormulas {
    pub(crate) before: Vec<SavedFormula>,
    /// The cells that hold changed or new formulas after the step.
    pub(crate) places_after: Vec<AbsCellKey>,
}

#[derive(Default)]
pub(super) struct SavedFormulas {
    /// The formulas that are saved, and those that the step made.
    known: FormulaBits,
    formulas: Vec<SavedFormula>,
}

impl FormulaStore {
    /// From now on, saves each formula before its first change. One that only moves with its
    /// cell isn't saved, because the move back brings it back. So whoever moves cells has to
    /// save, before the move, every formula that this step or its way back can change.
    ///
    /// Not those of `already_saved`, for the way back of the step that changed them.
    pub(crate) fn begin_saving(&mut self, already_saved: impl Iterator<Item = FormulaId>) {
        let mut saved = SavedFormulas::default();
        for id in already_saved {
            saved.known.insert(id);
        }
        self.saved = Some(Box::new(saved));
    }

    pub(crate) fn end_saving(&mut self) -> ChangedFormulas {
        let SavedFormulas { known, formulas } = self
            .saved
            .take()
            .map_or_else(Default::default, |saved| *saved);
        ChangedFormulas {
            before: formulas,
            places_after: known.ids().filter_map(|id| self.location(id)).collect(),
        }
    }

    /// Everything that changes, replaces or removes a formula calls this first.
    #[inline]
    pub(super) fn save(&mut self, id: FormulaId) {
        if self.saved.is_some() {
            self.save_once(id);
        }
    }

    /// Out of line, because most changes save nothing.
    #[inline(never)]
    fn save_once(&mut self, id: FormulaId) {
        let is_known = |saved: &SavedFormulas| saved.known.contains(id);
        if self.saved.as_deref().is_none_or(is_known) {
            return;
        }

        let before = self.location(id).zip(self.get(id).cloned());
        if let (Some(formula), Some(saved)) = (before, self.saved.as_deref_mut()) {
            saved.known.insert(id);
            saved.formulas.push(formula);
        }
    }

    /// A formula that is made now isn't one from before the step.
    #[inline]
    pub(super) fn save_nothing_of(&mut self, id: FormulaId) {
        if let Some(saved) = self.saved.as_deref_mut() {
            saved.known.insert(id);
        }
    }
}
