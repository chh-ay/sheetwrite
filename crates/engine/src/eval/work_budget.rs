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
/// Putting a list of numbers in order, or finding the one at some place in the
/// order, for each number.
pub(super) const ORDER_NUMBER: usize = 20;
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

/// Between formulas nothing is counted.
const UNCOUNTED: usize = usize::MAX;

thread_local! {
    /// The steps that the formula being calculated has left. It is 0 only for
    /// one that did more than it may, and stays 0 to its end.
    static LEFT: Cell<usize> = const { Cell::new(UNCOUNTED) };
    /// The formulas that a preview calculates spend the preview's steps.
    static IN_PREVIEW: Cell<bool> = const { Cell::new(false) };
}

/// Charges `count` pieces of work of `steps` each. A refusal is final: every
/// later charge of the formula fails too.
#[inline]
pub(super) fn charge(count: usize, steps: usize) -> FormulaResult<()> {
    let left = LEFT.get();
    if left == UNCOUNTED {
        return Ok(());
    }

    let rest = left.saturating_sub(count.saturating_mul(steps));
    LEFT.set(rest);

    if rest == 0 {
        Err(FormulaError::Num)
    } else {
        Ok(())
    }
}

/// Whether the formula did more than it may, also where IFERROR or COUNT took
/// the refusal for an error of its argument.
#[inline]
pub(super) fn is_exceeded() -> bool {
    LEFT.get() == 0
}

/// The budget of one formula, from its start to its end.
#[must_use]
pub(super) struct FormulaBudget {
    /// What the formula that reads this one has left.
    enclosing: usize,
}

impl FormulaBudget {
    #[inline]
    pub(super) fn start() -> Self {
        let enclosing = LEFT.get();
        if !IN_PREVIEW.get() {
            LEFT.set(FORMULA_STEPS);
        }

        Self { enclosing }
    }
}

impl Drop for FormulaBudget {
    #[inline]
    fn drop(&mut self) {
        if !IN_PREVIEW.get() {
            LEFT.set(self.enclosing);
        }
    }
}

/// The budget of a preview with all that it calculates.
#[must_use]
pub(super) struct PreviewBudget;

impl PreviewBudget {
    pub(super) fn start() -> Self {
        LEFT.set(PREVIEW_STEPS);
        IN_PREVIEW.set(true);
        Self
    }
}

impl Drop for PreviewBudget {
    fn drop(&mut self) {
        IN_PREVIEW.set(false);
        LEFT.set(UNCOUNTED);
    }
}
