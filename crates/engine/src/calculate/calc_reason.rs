//! Why a formula's own evaluation returned `#CALC!`: Excel's files keep the reason beside the
//! result, as the error's sub-type. [`CalcReason::error`] records it on the thread, and an XLSX
//! export previews the formula and reads it back. A formula that only passes on another cell's
//! `#CALC!` records no reason, as Excel marks that error propagated; nor does a text past Excel's
//! limit, whose sub-type also names the function.

use std::cell::Cell;

use crate::value::types::FormulaError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalcReason {
    /// A function needed one value per cell and got an array, as
    /// `=BYROW(A1:A2,LAMBDA(r,SEQUENCE(2)))`.
    NestedArray,
    /// The result would be an empty array, as a FILTER that keeps no row.
    EmptyArray,
    /// The result is a LAMBDA that nothing called, as `=LAMBDA(x,x)`.
    Lambda,
}

impl From<CalcReason> for u8 {
    fn from(reason: CalcReason) -> Self {
        match reason {
            CalcReason::NestedArray => 1,
            CalcReason::EmptyArray => 3,
            CalcReason::Lambda => 24,
        }
    }
}

thread_local! {
    static LAST_REASON: Cell<Option<CalcReason>> = const { Cell::new(None) };
}

impl CalcReason {
    /// The `#CALC!` error, recording this reason as the latest on the thread.
    #[cold]
    #[inline(never)]
    pub(crate) fn error(self) -> FormulaError {
        LAST_REASON.with(|last| last.set(Some(self)));
        FormulaError::Calc
    }
}

pub(super) fn take_calc_reason() -> Option<CalcReason> {
    LAST_REASON.with(Cell::take)
}
