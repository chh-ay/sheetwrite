//! Why a formula's own evaluation returned `#CALC!`.
//!
//! Excel's files keep the reason beside a `#CALC!` result, as the error's
//! sub-type. Evaluation creates every `#CALC!` through [`CalcReason::error`],
//! which records the reason on the thread; an XLSX export previews a formula
//! that shows `#CALC!` and reads the reason back ([`take_calc_reason`]). A
//! formula that only passes on another cell's `#CALC!` records no reason, as
//! Excel marks that error propagated. A text result past Excel's limit
//! (`eval/text.rs`) records none either: Excel's sub-type for it, 9, also
//! names the function, which these reasons do not carry.

use std::cell::Cell;

use crate::types::FormulaError;

/// Why a formula returned `#CALC!`, as the sub-types Excel 16.0 writes for
/// the error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "analysis"),
    expect(
        dead_code,
        reason = "only the analysis functions (LAMBDA, BYROW, MAP) return two of the reasons"
    )
)]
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

/// The reason the latest [`CalcReason::error`] on this thread recorded,
/// clearing it.
pub(super) fn take_calc_reason() -> Option<CalcReason> {
    LAST_REASON.with(Cell::take)
}
