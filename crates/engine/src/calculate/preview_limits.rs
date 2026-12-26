//! Smaller resource limits for one read-only formula preview. Every hook starts with one
//! thread-local read; none runs per expression or per range cell.

use std::cell::Cell;

use crate::sheet::SheetData;
use crate::value::types::FormulaError;
use crate::value::types::KIND_EMPTY;
use crate::value::types::KIND_NUMBER;
use crate::value::types::LITERAL_KIND_BITS;

/// The limit for cells read through typed scans of kind and payload arrays.
pub(super) const PREVIEW_TYPED_CELLS: usize = 1_000_000;
/// The limit for cells read one by one: paged cells, formula and spill cells, and every cell copied
/// into an array.
pub(super) const PREVIEW_CELL_READS: usize = 50_000;
pub(super) const PREVIEW_ARRAY_CELLS: usize = 10_000;
/// LAMBDA calls and the source-tree nodes the safety walk visits.
pub(super) const PREVIEW_WORK: usize = 50_000;
/// A text is charged when a function builds it and again when a function or the result reads it.
pub(super) const PREVIEW_TEXT_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Default)]
struct Budget {
    typed: usize,
    cells: usize,
    work: usize,
    text: usize,
    exceeded: bool,
}

thread_local! {
    static ACTIVE: Cell<Option<Budget>> = const { Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Tests read it to show that a refused read scans nothing, which no value can show.
    pub(super) static KINDS_SCANNED: Cell<usize> = const { Cell::new(0) };
}

/// Dropping it restores the enclosing state, so an early return or a nested preview leaves nothing
/// behind.
pub(super) struct PreviewScope {
    enclosing: Option<Budget>,
}

impl PreviewScope {
    pub(super) fn enter() -> Self {
        let enclosing = ACTIVE.with(|active| active.replace(Some(Budget::default())));
        Self { enclosing }
    }

    pub(super) fn exceeded(&self) -> bool {
        ACTIVE.with(|active| active.get().is_some_and(|budget| budget.exceeded))
    }

    pub(super) fn charge_work(&self, steps: usize) -> Result<(), FormulaError> {
        charge(|budget| add(&mut budget.work, steps, PREVIEW_WORK))
    }
}

impl Drop for PreviewScope {
    fn drop(&mut self) {
        let enclosing = self.enclosing;
        ACTIVE.with(|active| active.set(enclosing));
    }
}

#[inline]
fn active() -> bool {
    ACTIVE.with(|active| active.get().is_some())
}

const fn add(counter: &mut usize, amount: usize, limit: usize) -> bool {
    *counter = counter.saturating_add(amount);
    *counter <= limit
}

/// A refusal is sticky: once a limit is passed, every later charge fails too, so no partial answer
/// survives.
#[cold]
#[inline(never)]
fn charge(update: impl FnOnce(&mut Budget) -> bool) -> Result<(), FormulaError> {
    ACTIVE.with(|active| {
        let Some(mut budget) = active.get() else {
            return Ok(());
        };
        let accepted = !budget.exceeded && update(&mut budget);
        budget.exceeded |= !accepted;
        active.set(Some(budget));
        if accepted {
            Ok(())
        } else {
            Err(FormulaError::Num)
        }
    })
}

pub(super) struct Checkpoint(Option<Budget>);

/// Use this for a read that may give up after its charge and leave its cells to another reader,
/// which charges them again.
#[inline]
pub(super) fn checkpoint() -> Checkpoint {
    Checkpoint(ACTIVE.with(Cell::get))
}

#[cold]
#[inline(never)]
pub(super) fn rewind(checkpoint: Checkpoint) {
    ACTIVE.with(|active| active.set(checkpoint.0));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RangeRead {
    Typed,
    /// Only number literals and empty cells bypass per-cell evaluation.
    Numbers,
    Cells,
}

/// Call this once per read, never inside the read's loop.
#[inline]
pub(super) fn range(
    data: &SheetData,
    (row_start, col_start): (usize, usize),
    (rows, columns): (usize, usize),
    read: RangeRead,
) -> Result<(), FormulaError> {
    if active() {
        charge_range(data, (row_start, col_start), (rows, columns), read)
    } else {
        Ok(())
    }
}

#[cold]
#[inline(never)]
fn charge_range(
    data: &SheetData,
    (row_start, col_start): (usize, usize),
    (rows, columns): (usize, usize),
    read: RangeRead,
) -> Result<(), FormulaError> {
    let cells = rows.saturating_mul(columns);
    let dense = data.cells.dense_sources();
    let Some(sources) = dense.filter(|_| read != RangeRead::Cells) else {
        return charge(|budget| add(&mut budget.cells, cells, PREVIEW_CELL_READS));
    };
    // The typed cells are charged before the scan, so a read past the budget,
    // or any read after a refusal, scans no kinds.
    charge(|budget| add(&mut budget.typed, cells, PREVIEW_TYPED_CELLS))?;
    #[cfg(test)]
    KINDS_SCANNED.with(|scanned| scanned.set(scanned.get() + cells));

    let kinds = sources.raw().kinds;
    let mut computed = 0usize;
    for column in col_start..col_start + columns {
        let start = data.cells.index(row_start, column);
        // Every reader clips its range to the sheet before it charges it.
        computed += kinds[start..start + rows]
            .iter()
            .filter(|&&kind| match read {
                RangeRead::Typed => kind & !LITERAL_KIND_BITS != 0,
                RangeRead::Numbers => !matches!(kind, KIND_EMPTY | KIND_NUMBER),
                RangeRead::Cells => true,
            })
            .count();
    }
    charge(|budget| add(&mut budget.cells, computed, PREVIEW_CELL_READS))
}

#[inline]
pub(super) fn cell() -> Result<(), FormulaError> {
    if active() {
        charge(|budget| add(&mut budget.cells, 1, PREVIEW_CELL_READS))
    } else {
        Ok(())
    }
}

/// Charge an array before it is allocated.
#[inline]
pub(super) fn array(cells: usize) -> Result<(), FormulaError> {
    if active() && cells > PREVIEW_ARRAY_CELLS {
        charge(|_| false)
    } else {
        Ok(())
    }
}

#[inline]
pub(super) fn work(steps: usize) -> Result<(), FormulaError> {
    if active() {
        charge(|budget| add(&mut budget.work, steps, PREVIEW_WORK))
    } else {
        Ok(())
    }
}

#[inline]
pub(super) fn text(bytes: usize) -> Result<(), FormulaError> {
    if active() {
        charge(|budget| add(&mut budget.text, bytes, PREVIEW_TEXT_BYTES))
    } else {
        Ok(())
    }
}
