//! What one formula may cost, in a cell and in a preview.
//!
//! `=SMALL(B:B,A:A)` sorts a million numbers a million times. Without a limit it
//! holds the page for hours. A formula past its budget is `#NUM!`, whatever
//! stands around the part that was too much, and a preview past its smaller one
//! says that the formula is too large to calculate while typing.
//!
//! The budget counts work and not time, so a formula gives the same result on
//! every machine. It belongs to one formula alone: what else is calculated
//! doesn't change a result.
//!
//! Work is charged where a range is read, an array is built or a function is
//! called for one element, before that work begins. Nothing is charged for a
//! single cell or an operator.

use std::cell::Cell;

use crate::types::{FormulaError, FormulaResult};

/// A step takes about a nanosecond on a 2025 laptop, so a formula ends after
/// about a second there.
const FORMULA_STEPS: usize = 1_000_000_000;
/// About 8 milliseconds: a preview is calculated with every key.
const PREVIEW_STEPS: usize = 8_000_000;

/// Reading a number of a column into a running result, such as a sum.
pub(super) const READ_NUMBER: usize = 1;
/// Reading a cell into a list, for a function that needs all of them at once.
pub(super) const LIST_CELL: usize = 5;
/// Reading a cell as a value: a copy into an array, or a criterion that isn't
/// compared column by column.
pub(super) const READ_VALUE: usize = 10;
/// Looking up what a formula in a range gave.
pub(super) const READ_RESULT: usize = 20;
/// A value written into an array.
pub(super) const BUILD_VALUE: usize = 2;
/// Calling a function for one element, on top of what the call reads.
pub(super) const CALL: usize = 60;
/// A byte of text built or read.
pub(super) const TEXT_BYTE: usize = 2;
/// Trying one cash flow at all the rates that a solver takes.
pub(super) const SOLVE_FLOW: usize = 100;

#[derive(Clone, Copy)]
struct Budget {
    spent: usize,
    limit: usize,
}

impl Budget {
    const fn of(limit: usize) -> Self {
        Self { spent: 0, limit }
    }

    const fn is_spent(self) -> bool {
        self.spent > self.limit
    }
}

thread_local! {
    /// The formula being calculated. Between formulas nothing is refused.
    static BUDGET: Cell<Budget> = const { Cell::new(Budget::of(usize::MAX)) };
}

/// Charges `count` pieces of work of `steps` each. A refusal is final: every
/// later charge of the formula fails too.
#[inline]
pub(super) fn charge(count: usize, steps: usize) -> FormulaResult<()> {
    let mut budget = BUDGET.get();
    budget.spent = budget.spent.saturating_add(count.saturating_mul(steps));
    BUDGET.set(budget);

    if budget.is_spent() {
        Err(FormulaError::Num)
    } else {
        Ok(())
    }
}

/// The budget of one formula, or of a preview with all that it calculates.
#[must_use]
pub(super) struct Spending {
    /// What the reader of this formula has left. `None` for a formula that a
    /// preview calculates, because it spends the preview's budget.
    enclosing: Option<Budget>,
}

impl Spending {
    #[inline]
    pub(super) fn of_formula() -> Self {
        let is_in_preview = BUDGET.get().limit == PREVIEW_STEPS;
        Self {
            enclosing: (!is_in_preview).then(|| BUDGET.replace(Budget::of(FORMULA_STEPS))),
        }
    }

    pub(super) fn of_preview() -> Self {
        Self {
            enclosing: Some(BUDGET.replace(Budget::of(PREVIEW_STEPS))),
        }
    }

    /// Whether the formula did more than it may, also where IFERROR or COUNT
    /// took the refusal for an error of its argument.
    #[inline]
    pub(super) fn is_exceeded(&self) -> bool {
        BUDGET.get().is_spent()
    }
}

impl Drop for Spending {
    #[inline]
    fn drop(&mut self) {
        if let Some(enclosing) = self.enclosing {
            BUDGET.set(enclosing);
        }
    }
}
