//! The rule for a formula that needs something that is not loaded yet, such
//! as the module with a function's code: it shows `#GETTING_DATA`, whatever it
//! computed without it. An error value alone can't carry that, because
//! `=IFERROR(ERF(1),0)` would take it for an error of the formula.

use std::cell::Cell;

use crate::types::{FormulaError, FormulaResult, Value};

thread_local! {
    /// Whether the formula that is being calculated has met something that is
    /// not loaded.
    static MET: Cell<bool> = const { Cell::new(false) };
}

/// Makes the formula that is being calculated wait. Returns the error that
/// ends the part which can't go on.
#[cold]
#[inline(never)]
pub(crate) fn wait() -> FormulaError {
    MET.with(|met| met.set(true));
    FormulaError::Loading
}

/// The value of another formula's cell, as the formula being calculated reads
/// it: a formula that reads a waiting one waits too.
#[inline]
pub(super) fn read(value: Value) -> Value {
    if matches!(value, Value::Error(FormulaError::Loading)) {
        wait();
    }
    value
}

/// The calculation of one formula, from [`Self::start`] to [`Self::settle`].
/// A formula can calculate another one it reads in between.
#[must_use]
pub(super) struct Calculation {
    /// Whether the formula that reads this one was waiting already.
    reader_waits: bool,
}

impl Calculation {
    #[inline]
    pub(super) fn start() -> Self {
        Self {
            reader_waits: MET.with(|met| met.replace(false)),
        }
    }

    /// The formula's `result`, or `#GETTING_DATA` when it met something that
    /// is not loaded. Its reader then waits too.
    #[inline]
    pub(super) fn settle<T>(self, result: FormulaResult<T>) -> FormulaResult<T> {
        if MET.with(Cell::get) {
            return Err(FormulaError::Loading);
        }
        MET.with(|met| met.set(self.reader_waits));
        result
    }
}
