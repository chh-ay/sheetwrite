//! Iterative calculation, Excel's treatment of circular references when the
//! workbook turns it on.
//!
//! A loop is found when a formula reads one that waits for it. Its members are then
//! swept, see [`super::unfinished`], each reading the latest value of the others, until
//! none moves by more than the maximum change or the iteration limit is spent. A loop
//! that does not converge keeps its last values, as in Excel. Formulas that read it run
//! once, after it settles.

use rustc_hash::FxHashSet;

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet::formula_error_with_entry;
use crate::sorting::{key96, sort_by_key96, sort_cells_row_major};
use crate::store::CellStore;
use crate::types::{AbsCellKey, EvalResult, FormulaError, Value};

use super::unfinished::LoopStart;
use super::value::cached_formula_value;
use crate::formula_slots::{FormulaId, FormulaWork};

/// Excel accepts 1 to 32,767 iterations.
const MAX_ITERATIONS: u32 = 32_767;

/// The limits of iterative calculation; the store keeps one only while
/// iteration is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct IterationLimits {
    max_iterations: u32,
    max_change: f64,
}

impl IterationLimits {
    pub(crate) fn new(max_iterations: u32, max_change: f64) -> Option<Self> {
        let valid = (1..=MAX_ITERATIONS).contains(&max_iterations)
            && max_change.is_finite()
            && max_change >= 0.0;
        valid.then_some(Self {
            max_iterations,
            max_change,
        })
    }

    pub(crate) const fn max_iterations(self) -> u32 {
        self.max_iterations
    }

    pub(crate) const fn max_change(self) -> f64 {
        self.max_change
    }

    /// Whether a value moved by more than the maximum change. Only numbers
    /// have a distance; any other change keeps the sweep going.
    pub(super) fn moved(self, previous_value: &Value, next_value: &Value) -> bool {
        match (previous_value, next_value) {
            (Value::Number(previous), Value::Number(next)) => {
                let change = (previous - next).abs();
                change > self.max_change || change.is_nan()
            }
            _ => previous_value != next_value,
        }
    }
}

impl CellStore {
    /// What a formula showed before this pass, where iteration starts: 0
    /// for a circular reference a pass without iteration left, as in Excel,
    /// and for one that waited: from `#GETTING_DATA`, its loop would wait in
    /// every sweep, also once everything is loaded.
    pub(super) fn starting_value(&self, key: AbsCellKey) -> EvalResult {
        let local = key.local();
        let Some(sheet) = self.sheets.get(key.sheet.index()) else {
            return Value::Number(0.0);
        };
        let (row, column) = (usize_from_u32(local.0), usize_from_u32(local.1));
        if !sheet.cells.contains_cell(row, column) {
            return Value::Number(0.0);
        }

        let error =
            formula_error_with_entry(sheet, local, sheet.formulas.get(local, &self.formula_slots));
        if error == Some(FormulaError::Loading) {
            return Value::Number(0.0);
        }

        let index = sheet.cells.index(row, column);
        cached_formula_value(sheet, &self.strings, index, error)
    }

    /// The circular references among the formulas that show one, as one
    /// run per loop: its cell count, then each cell's sheet, row and column,
    /// in row-major order. A formula that only reads a loop is in none of them.
    pub(crate) fn circular_loops(&mut self) -> Vec<u32> {
        // One that iterates is no circular reference; its formulas hold a value.
        let shows_0 = |formulas: &&Vec<FormulaId>| {
            let mut ids = formulas.iter();
            !self.circular.is_iterating() || ids.any(|&id| self.circular.formulas().contains(id))
        };
        let known = self.circular.spill_loops().iter();
        let mut loops: Vec<Vec<FormulaId>> = known
            .map(|spill_loop| &spill_loop.formulas)
            .filter(shows_0)
            .cloned()
            .collect();

        // Removed formulas leave the set before their ids are freed.
        let is_listed: FxHashSet<FormulaId> = loops.iter().flatten().copied().collect();
        let circular = self.circular.formulas().ids();
        let mut others = FormulaWork::default();
        others.extend(circular.filter(|id| !is_listed.contains(id)));
        if !others.is_empty() {
            loops.extend(self.loops_among(&others, LoopStart::Empty));
        }

        let cells_of = |members: Vec<FormulaId>| {
            let locations = members
                .iter()
                .filter_map(|&id| self.formula_slots.location(id));
            let mut cells: Vec<AbsCellKey> = locations.collect();
            sort_cells_row_major(&mut cells);
            cells
        };
        let mut by_cell: Vec<Vec<AbsCellKey>> = loops.into_iter().map(cells_of).collect();
        sort_by_key96(&mut by_cell, |cells| {
            let first = cells.first();
            first.map_or(0, |cell| key96(cell.sheet.raw(), cell.row, cell.column))
        });
        let mut runs = Vec::new();
        for cells in by_cell {
            runs.push(u32_from_usize(cells.len()));
            for cell in cells {
                runs.extend([cell.sheet.raw(), cell.row, cell.column]);
            }
        }
        runs
    }

    pub(super) fn formula_ids<'a>(
        &'a self,
        cells: &'a [AbsCellKey],
    ) -> impl Iterator<Item = FormulaId> + 'a {
        cells.iter().filter_map(|&cell| self.formula_id(cell))
    }
}
