//! Where the expression being evaluated reads its cells from: the formula's
//! origin cell and the shift its relative references move by, in one
//! thread-local, with the guards that set and restore them.

use std::cell::Cell;

use crate::calc::{RangeFlags, RefFlags};
use crate::sheet_handle::SheetHandle;
use crate::types::{CellKey, CellRange};

/// Where the expression being evaluated reads its cells from. One
/// thread-local holds both parts, so a positional name's read finds the cell
/// and sets the shift with one lookup: on some targets each lookup is a call.
struct EvaluationPlace {
    /// The cell whose formula is being evaluated. Each evaluation sets it
    /// and its guard restores the enclosing value, so nested evaluations keep
    /// a stack on the native stack without a heap list.
    origin: Cell<Option<CellKey>>,
    /// Rows and columns that relative references of the expression being
    /// evaluated move by. A conditional-format rule's one parsed expression
    /// is written for the rule range's top-left cell; at every other cell it
    /// reads with that cell's distance from it. A defined name's formula is
    /// written for A1 and reads with the reading cell's row and column. Only
    /// [`read_shifted`] sets it, and the evaluation of a formula cell reads
    /// (0, 0) under any enclosing shift.
    shift: Cell<(u32, u32)>,
}

thread_local! {
    static EVALUATION_PLACE: EvaluationPlace = const {
        EvaluationPlace {
            origin: Cell::new(None),
            shift: Cell::new((0, 0)),
        }
    };
}

/// Sets the formula origin for one evaluation or binding and restores the
/// enclosing origin when dropped.
pub(crate) struct FormulaOriginGuard {
    enclosing: Option<CellKey>,
}

impl FormulaOriginGuard {
    pub(crate) fn push(origin: CellKey) -> Self {
        let enclosing = EVALUATION_PLACE.with(|place| place.origin.replace(Some(origin)));
        Self { enclosing }
    }
}

impl Drop for FormulaOriginGuard {
    fn drop(&mut self) {
        let enclosing = self.enclosing;
        EVALUATION_PLACE.with(|place| place.origin.set(enclosing));
    }
}

/// The cell whose formula is being evaluated, or nothing outside a formula.
pub(crate) fn current_formula_origin() -> Option<CellKey> {
    EVALUATION_PLACE.with(|place| place.origin.get())
}

/// Run `bind` as the formula at `origin`, for work on a formula outside
/// evaluation that reads its defined names: a name whose formula is
/// relative to the cell that uses it is placed for `origin`.
pub(crate) fn with_formula_origin<R>(origin: CellKey, bind: impl FnOnce() -> R) -> R {
    let _origin = FormulaOriginGuard::push(origin);
    bind()
}

/// Run `read` with relative references moved by `shift`, then restore the
/// enclosing shift. A shift of (0, 0) reads a tree this evaluation parsed
/// itself, such as INDIRECT's text: it is placed for the target cell already,
/// so a conditional-format shift must not move it again.
pub(crate) fn read_shifted<T>(shift: (u32, u32), read: impl FnOnce() -> T) -> T {
    // The read runs outside the thread-local's access, so its value goes
    // straight to the caller instead of through the access's result. The
    // two accesses, and a positional name's read of the origin, share one
    // thread-local, so the compiler looks it up once where it sees them
    // together: on some targets each lookup is a call.
    let enclosing = EVALUATION_PLACE.with(|place| place.shift.replace(shift));
    let value = read();
    EVALUATION_PLACE.with(|place| place.shift.set(enclosing));
    value
}

/// The rows and columns relative references move by in this evaluation;
/// see [`EvaluationPlace::shift`].
#[inline]
pub(crate) fn reference_shift() -> (u32, u32) {
    EVALUATION_PLACE.with(|place| place.shift.get())
}

/// The cell at (`row`, `column`) with its relative axes moved by `shift` and
/// its `$` axes as written. The caller keeps every moved axis in the sheet.
#[inline]
pub(crate) const fn shifted_cell(
    (row_shift, col_shift): (u32, u32),
    row: u32,
    column: u32,
    flags: RefFlags,
) -> (u32, u32) {
    (
        if flags.row_abs() {
            row
        } else {
            row.wrapping_add(row_shift)
        },
        if flags.col_abs() {
            column
        } else {
            column.wrapping_add(col_shift)
        },
    )
}

/// The range from `start` to `end` on `sheet` with its relative axes moved
/// by `shift`; see [`shifted_cell`].
#[inline]
pub(crate) const fn shifted_range(
    shift: (u32, u32),
    sheet: SheetHandle,
    (row_start, col_start): (u32, u32),
    (row_end, col_end): (u32, u32),
    flags: RangeFlags,
) -> CellRange {
    let start = shifted_cell(shift, row_start, col_start, flags.start);
    let end = shifted_cell(shift, row_end, col_end, flags.end);
    CellRange::new(sheet, start.0, start.1, end.0, end.1)
}

/// Where a reference node's cell is read in this evaluation: its relative
/// axes moved by the reference shift, its `$` axes as written. The caller
/// that sets a shift keeps every shifted reference inside the sheet.
#[inline]
pub(crate) fn placed_cell(row: u32, column: u32, flags: RefFlags) -> (u32, u32) {
    shifted_cell(reference_shift(), row, column, flags)
}

/// The range a reference node names in this evaluation; see [`placed_cell`].
#[inline]
pub(crate) fn placed_range(
    sheet: SheetHandle,
    start: (u32, u32),
    end: (u32, u32),
    flags: RangeFlags,
) -> CellRange {
    shifted_range(reference_shift(), sheet, start, end, flags)
}
