//! The rule for a formula that needs something that is not loaded yet, a cell
//! or the module with a function's code: it shows `#GETTING_DATA`, whatever it
//! computed without it. An error value alone can't carry that, because
//! `=IFERROR(ERF(1),0)` would take it for an error of the formula.

use std::cell::Cell;

use crate::formula_slots::FormulaStore;
use crate::sheet::{formula_error_with_entry, SheetData};
use crate::types::{CellKey, FormulaError, FormulaResult};

use super::work_budget::{self, FormulaBudget};

thread_local! {
    /// How often a calculation met something that is not loaded. A count
    /// needs no reset: a formula compares it before and after itself, so
    /// ordinary formulas never write it, and one that is calculated in the
    /// middle of its reader keeps its own answer.
    static MET: Cell<u32> = const { Cell::new(0) };
}

/// Makes the formula that is being calculated wait, and with it the formulas
/// that read it.
#[cold]
#[inline(never)]
pub(crate) fn wait() {
    MET.with(|met| met.set(met.get().wrapping_add(1)));
}

/// The error of a cell whose page has not arrived. The formula that reads it
/// waits, so `=IFERROR(SUM(A1:A10),0)` can't show 0 while half the rows are
/// missing.
#[cold]
#[inline(never)]
pub(crate) fn unread_cell() -> FormulaError {
    wait();
    FormulaError::Loading
}

/// The calculation of one formula, from its start.
#[must_use]
pub(super) struct Calculation {
    met_before: u32,
    _budget: FormulaBudget,
}

impl Calculation {
    #[inline]
    pub(super) fn start() -> Self {
        Self {
            met_before: MET.with(Cell::get),
            _budget: FormulaBudget::start(),
        }
    }

    /// Ends the calculation with what the formula shows instead of its result:
    /// `#GETTING_DATA` when it met something that is not loaded, and `#NUM!`
    /// when it did more work than one formula may.
    #[inline]
    pub(super) fn finish(self) -> FormulaResult<()> {
        if MET.with(Cell::get) != self.met_before {
            Err(FormulaError::Loading)
        } else if work_budget::is_exceeded() {
            Err(FormulaError::Num)
        } else {
            Ok(())
        }
    }
}

/// Called with the error of another formula's cell that the formula being
/// calculated reads: a formula that reads a waiting one waits too.
#[inline]
pub(super) fn read_error(error: FormulaError) {
    if error == FormulaError::Loading {
        wait();
    }
}

/// The formulas of `sheet` that wait: a waiting formula shows
/// `#GETTING_DATA`, so nothing else has to remember it.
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
