//! The rule for a formula that needs something that is not loaded yet, a cell
//! or the module with a function's code: it shows `#GETTING_DATA`, whatever it
//! computed without it. An error value alone can't carry that, because
//! `=IFERROR(ERF(1),0)` would take it for an error of the formula.

use std::cell::Cell;

use crate::calculate::formula_slots::FormulaStore;
use crate::sheet::{formula_error_with_entry, SheetData};
use crate::value::types::CellKey;
use crate::value::types::FormulaError;
use crate::value::types::FormulaResult;

thread_local! {
    /// How often a calculation met something that is not loaded. A formula compares it before and
    /// after itself, so it needs no reset, and one that is calculated in the middle of its reader
    /// keeps its own answer.
    static MET: Cell<u32> = const { Cell::new(0) };
}

/// Makes the formula that is being calculated wait, and with it the formulas
/// that read it.
#[cold]
#[inline(never)]
pub(crate) fn wait() {
    MET.with(|met| met.set(met.get().wrapping_add(1)));
}

/// The formula that reads the cell waits, so `=IFERROR(SUM(A1:A10),0)` can't show 0 while half the
/// rows are missing.
#[cold]
#[inline(never)]
pub(crate) fn unread_cell() -> FormulaError {
    wait();
    FormulaError::Loading
}

#[derive(Clone, Copy)]
#[must_use]
pub(super) struct Calculation {
    met_before: u32,
}

impl Calculation {
    #[inline]
    pub(super) fn start() -> Self {
        Self {
            met_before: MET.with(Cell::get),
        }
    }

    /// A waiting formula shows `#GETTING_DATA` instead of its result.
    #[inline]
    pub(super) fn waits(self) -> bool {
        MET.with(Cell::get) != self.met_before
    }

    pub(super) fn settle<T>(self, result: FormulaResult<T>) -> FormulaResult<T> {
        if self.waits() {
            return Err(FormulaError::Loading);
        }

        result
    }
}

/// Call this with the error of another formula's cell: a formula that reads a waiting one waits
/// too.
#[inline]
pub(super) fn read_error(error: FormulaError) {
    if error == FormulaError::Loading {
        wait();
    }
}

/// A waiting formula shows `#GETTING_DATA`, so nothing else has to remember it.
pub(crate) fn waiting_formulas(sheet: &SheetData, slots: &FormulaStore) -> Vec<CellKey> {
    sheet
        .formulas
        .iter(slots)
        .filter(|&(key, entry)| {
            formula_error_with_entry(sheet, key, Some(entry)) == Some(FormulaError::Loading)
        })
        .map(|(key, _)| key)
        .collect()
}
