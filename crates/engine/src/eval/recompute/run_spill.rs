//! Runs one spill of a wave: its formula, its cells, and what that changes for
//! others.

use super::waves::{spill_cells, PendingAnchor};
use super::CIRCULAR_MARK;
use crate::convert::usize_from_u32;
use crate::eval::cells::CellsInOrder;
use crate::eval::info::reads_own_value;
use crate::eval::matrix::{count_cells_built, SPILL_MAX_CELLS, SPILL_MAX_COLS};
use crate::eval::place::FormulaOriginGuard;
use crate::eval::*;
use crate::types::CellKey;

pub(in crate::eval) type SpillResult = Result<EvalMatrix, FormulaError>;

impl CellStore {
    /// Runs the formula of `anchor` once. Its old spill stays in place, so that
    /// it can wait for what it turns out to read, unless it reads that spill.
    pub(in crate::eval) fn run_anchor(
        &mut self,
        anchor: PendingAnchor,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> SpillResult {
        let work_before = results.waves().spill_work;
        loop {
            // One formula changes nothing that it reads.
            results.set_final_inputs(!self.circular.is_iterating());
            let result = self.eval_anchor_formula(anchor, &mut EvalPass { affected, results });
            results.set_final_inputs(false);

            if !results.unfinished.is_run_complete() {
                results.waves().spill_work = work_before;
                return result;
            }
            let waves = results.waves();
            let held = self.sheets[anchor.key.sheet]
                .spill
                .installed(anchor.key.local());
            let own = held.map(|range| spill_cells(anchor.key.sheet, range));
            let chosen = waves.chosen.get(anchor.id);
            let reads_itself = own.is_some_and(|cells| {
                self.reads_written(anchor.id, cells)
                    || chosen.is_some_and(|reads| reads.ranges.iter().any(|&at| cells.meets(at)))
            });
            if !reads_itself {
                return result;
            }
            waves.spill_work = work_before;
            self.empty_spill(anchor.id, waves);
        }
    }

    /// Whether the formula `id` reads the value of one of its `own` cells by a
    /// written reference.
    fn reads_written(&self, id: FormulaId, own: CellRange) -> bool {
        self.formula_slots.get(id).is_some_and(|entry| {
            let is_met = entry.reads.cells.iter().any(|&cell| own.contains(cell))
                || entry.reads.ranges.iter().any(|&read| own.meets(read));
            is_met
                && entry
                    .ast
                    .as_ref()
                    .is_some_and(|ast| reads_own_value(ast, own))
        })
    }

    /// Writes the `result` of the spill `anchor` and its cells, and records what
    /// changed and which spills have to run again.
    pub(in crate::eval) fn finish_spill(
        &mut self,
        anchor: PendingAnchor,
        result: SpillResult,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        let PendingAnchor {
            id,
            key,
            can_be_one_value,
        } = anchor;
        let local = key.local();
        let waves = results.waves();
        let data = &mut self.sheets[key.sheet];
        data.spill
            .vacate(local, &mut data.cells, &mut waves.vacated_spill);

        let (value, changed) = match result {
            Ok(matrix) if !can_be_one_value || matrix.cell_count() > 1 => {
                self.install_spill(anchor, matrix, waves)
            }
            // A reference that resolved to one cell is a plain value, as in
            // Excel: it owns no spill cell and spends none of the spill-owner
            // budget.
            one_value => {
                data.spill.forget(local, &mut data.cells);
                let value =
                    one_value.map_or_else(Value::Error, |matrix| cell_value(matrix.into_first()));
                (value, Vec::new())
            }
        };

        let shown = if value == Value::Error(FormulaError::Circular) {
            CIRCULAR_MARK
        } else {
            spilled_slot(&mut self.strings, &value)
        };
        let cells = &self.sheets[key.sheet].cells;
        let shown_before = cells
            .calculated_cell_at(cells.index(usize_from_u32(key.row), usize_from_u32(key.column)));
        // With iteration, a loop's value differs each time it runs.
        let counts = !self.circular.is_iterating()
            || waves.vacated_spill.range().is_some()
            || self.sheets[key.sheet].spill.attempt(local).is_some();
        let shows_other = counts && shown_before != Some(shown);
        self.record_anchor_changes(key, changed, shows_other, waves);
        if shown == CIRCULAR_MARK {
            waves.found_loops.push((key, u32::MAX));
        }

        if self.held_cells(id).is_none() {
            self.finish_formula(id, value, affected, results);
            return;
        }
        // Its cells are there already, so its value can't wait for a loop.
        results.visiting.remove(id);
        self.settle_result(id, value, results);
        if self.circular.is_iterating() {
            self.finish_runtime_formula(key, affected, results);
        }
    }

    /// Evaluates the anchor's formula, and keeps what it read through OFFSET and
    /// INDIRECT.
    fn eval_anchor_formula(&self, anchor: PendingAnchor, pass: &mut EvalPass<'_>) -> SpillResult {
        let PendingAnchor {
            id,
            key,
            can_be_one_value,
        } = anchor;
        // The entry is read in place: evaluating anchors changes values and
        // spills, never formulas.
        let entry = self.formula_slots.get(id).ok_or(FormulaError::Ref)?;
        let Some(stored_ast) = &entry.ast else {
            return Err(entry.source_error().unwrap_or(FormulaError::Value));
        };
        #[cfg(test)]
        FORMULA_EVALUATIONS.with(|count| count.set(count.get() + 1));
        let _origin = FormulaOriginGuard::push(key.local());
        let calculation = not_loaded::Calculation::start();
        let run = pass.results.waves().start(id, entry, &self.random);
        let evaluated = if can_be_one_value {
            let resolved = self.resolve_spill_refs(stored_ast, key.sheet, pass, 0);
            self.eval_anchor_array(&resolved, anchor, pass)
        } else {
            self.eval_anchor_array(stored_ast, anchor, pass)
        };
        pass.results.waves().finish(run, &self.random);
        let result = calculation.settle(evaluated);

        // The formula read a cell on a loop. As in Excel, that comes before cells
        // that block the spill.
        let circular = Value::Error(FormulaError::Circular);
        let matrix = result?;
        if matrix.cells().has_errors() {
            let mut refuse_loop = |value: Value| {
                let is_right = value != circular;
                is_right.then_some(()).ok_or(FormulaError::Circular)
            };
            matrix.try_each(&mut refuse_loop)?;
        }
        Ok(matrix)
    }

    /// The matrix the `anchor`'s formula `ast` evaluates to, charged to the
    /// wave's `spill_work` budget.
    fn eval_anchor_array(
        &self,
        ast: &Ast,
        anchor: PendingAnchor,
        pass: &mut EvalPass<'_>,
    ) -> SpillResult {
        let PendingAnchor {
            key,
            can_be_one_value,
            ..
        } = anchor;
        let sheet = key.sheet;
        let Some(bound) = self.spill_bound(ast, sheet) else {
            // Resolving a missing spill removes its array marker. Keep the
            // scalar expression's error instead of replacing it.
            return match self.eval_ast(ast, sheet, pass, 0) {
                Value::Error(error) => Err(error),
                // A runtime reference that resolved to one cell can leave a
                // scalar expression; its value is the result.
                value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank)
                    if can_be_one_value =>
                {
                    Ok(EvalMatrix::new(1, 1, vec![value]))
                }
                Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                    Err(FormulaError::Value)
                }
            };
        };

        bound.refuse_too_large()?;
        // An array wider than a sheet never spills, so it takes no part of the
        // budget. It is calculated, because an error in an argument comes first.
        let is_too_wide = |columns: usize| columns > SPILL_MAX_COLS;
        let charged = match bound.known() {
            Some(size) if is_too_wide(size.columns) => 0,
            Some(_) | None => bound.cells().unwrap_or(1),
        };
        let work_before = pass.results.waves().spill_work;
        let work = dynamic_recompute_within_limit(work_before, charged).ok_or(FormulaError::Num)?;
        let _origin = FormulaOriginGuard::push(key.local());
        // The formula tells an array, but the calculation can still leave one
        // value: once spill references are resolved, or for a LET too long to
        // write out.
        let (calculated, built) = count_cells_built(|| {
            self.eval_dynamic_array(ast, sheet, pass, 0)
                .unwrap_or_else(|| match self.eval_ast(ast, sheet, pass, 0) {
                    Value::Error(error) => Err(error),
                    value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                        Ok(EvalMatrix::new(1, 1, vec![value]))
                    }
                })
        });

        // A calculation may have more cells than a spill, because it keeps rows
        // that repeat once.
        let evaluated = calculated.and_then(|matrix| {
            if matrix.cell_count() > SPILL_MAX_CELLS {
                return Err(FormulaError::Num);
            }
            Ok(matrix)
        });
        if matches!(&evaluated, Ok(matrix) if is_too_wide(matrix.columns)) {
            return Err(FormulaError::Spill);
        }
        let uncharged = match &evaluated {
            Ok(matrix) => {
                debug_assert!(
                    bound.holds(matrix.rows, matrix.columns),
                    "a spill has the size its formula tells"
                );
                matrix.cell_count().saturating_sub(charged)
            }
            // An array refused only once its source was built costs what a
            // spill of that source costs.
            Err(FormulaError::Num) if bound.cells().is_none() => built,
            Err(_) => 0,
        };

        // An overrun spends the whole budget, so later formulas of the pass
        // fail before reading their ranges.
        let total = dynamic_recompute_within_limit(work, uncharged);
        pass.results.waves().spill_work = total.unwrap_or(usize::MAX);
        total.ok_or(FormulaError::Num).and(evaluated)
    }

    /// Records what the new spill of the anchor `key` changes: the anchors its
    /// vacated range may let spill, the cells it cleared, and the spill
    /// change readers of `A1#` and of the spilled cells see.
    fn record_anchor_changes(
        &mut self,
        key: AbsCellKey,
        changed: Vec<CellKey>,
        shows_other: bool,
        waves: &mut Waves,
    ) {
        let local = key.local();
        let vacated_range = waves.vacated_spill.range();
        // Formulas that use `A1#` read only the anchor cell, so it counts as
        // changed with its range and its spilled cells, too.
        let spill = &self.sheets[key.sheet].spill;
        let installed_range = spill.installed(local);

        // Attempts blocked by the vacated range may spill now. A spill that
        // comes back over the same range still blocks them, and a
        // one-cell spill vacates only its anchor, which keeps its formula;
        // skipping the scan then keeps recalculating many volatile spills
        // (OFFSET, INDIRECT) linear.
        if let Some(vacated) =
            vacated_range.filter(|range| installed_range != Some(*range) && !range.is_anchor_only())
        {
            let colliding = spill.anchors_colliding_with(local, vacated);
            self.run_spills_again(key.sheet, colliding, waves);
        }

        // The install reported the cells whose value changed; the vacated cells
        // it did not write back were cleared.
        let mut cells = waves.vacated_spill.cleared_outside(installed_range);
        cells.extend(changed);
        let is_resized = installed_range != vacated_range;
        if self.keeps_spill_holders && is_resized {
            self.note_resize(key, vacated_range, waves);
        }
        if is_resized || shows_other || !cells.is_empty() {
            self.note_spill_change(key, cells, waves.clock(), waves);
        }
    }

    /// Has the spills of `anchors` run after this one.
    pub(super) fn run_spills_again(
        &self,
        sheet: SheetHandle,
        anchors: Vec<CellKey>,
        waves: &mut Waves,
    ) {
        let formulas = &self.sheets[sheet].formulas;
        for id in anchors.into_iter().filter_map(|at| formulas.id(at)) {
            waves.run_again(id);
        }
    }

    /// Has the readers of the spilled `cells`, and of `anchor` with its `A1#`, run
    /// after this change, if they last ran by `clock`.
    #[inline(never)]
    pub(super) fn note_spill_change(
        &mut self,
        anchor: AbsCellKey,
        cells: Vec<CellKey>,
        clock: u32,
        waves: &mut Waves,
    ) {
        let sheet = anchor.sheet;
        if !cells.is_empty() {
            self.record_recalculated_cells(sheet, &cells);
            let formulas = &mut self.sheets[sheet].formulas;
            formulas.mark_cells_dirty(cells.iter().copied());
            waves.seeded_sheets.insert(sheet);
        }
        for cell in cells {
            let key = AbsCellKey::from_local(sheet, cell);
            waves.changed.push((key, clock));
        }
        waves.changed.push((anchor, clock));
    }

    /// Fills the cells of `matrix`, when nothing is in their way. Returns what
    /// the anchor itself shows, and the other cells whose value changed.
    fn install_spill(
        &mut self,
        anchor: PendingAnchor,
        matrix: EvalMatrix,
        waves: &mut Waves,
    ) -> (EvalResult, Vec<CellKey>) {
        let key = anchor.key;
        let refused = |error| (Value::Error(error), Vec::new());
        let Some(range) = SpillRange::new(key.local(), matrix.rows, matrix.columns) else {
            let data = &mut self.sheets[key.sheet];
            data.spill.forget(key.local(), &mut data.cells);
            return refused(FormulaError::Num);
        };

        // As in Excel, a spill over cells it reads is a circular reference, also
        // when something is in its way. Cells that OFFSET or INDIRECT chose are
        // none: it runs without its own.
        let obstacle = if self.reads_written(anchor.id, spill_cells(key.sheet, range)) {
            Some(FormulaError::Circular)
        } else if self.spill_meets_table(key.sheet, range)
            || self.spill_meets_merge(key.sheet, range)
        {
            Some(FormulaError::Spill)
        } else {
            None
        };
        if let Some(error) = obstacle {
            let data = &mut self.sheets[key.sheet];
            data.spill.refuse(range, &mut data.cells);
            return refused(error);
        }

        self.make_room(key, range, waves);
        let data = &mut self.sheets[key.sheet];
        if let Err(error) = data.spill.admit(range, &mut data.cells, &data.formulas) {
            return refused(error);
        }

        let current_owner_cells = self.sheets.iter().try_fold(0usize, |total, sheet| {
            total.checked_add(sheet.spill.owner_count())
        });
        let within_budget = current_owner_cells
            .and_then(|total| total.checked_add(matrix.cell_count()))
            .is_some_and(|owners| self.limits.admit_spilled(owners));
        let data = &mut self.sheets[key.sheet];
        if !within_budget {
            data.spill.compact(&mut data.cells);
            return refused(FormulaError::Num);
        }
        if !data.spill.reserve(range, &mut data.cells) {
            return refused(FormulaError::Num);
        }

        let strings = &mut self.strings;
        let columns = matrix.columns;
        // `install` and `reinstall` ask for the cells row by row.
        let mut cells = CellsInOrder::of(matrix.cells());
        let value_at = |offset: usize| {
            let (row, column) = (offset.div_euclid(columns), offset % columns);
            cells.spilled_slot(row, column, strings)
        };
        let vacated = &waves.vacated_spill;
        let changed = if vacated.owned_cells() == 0 {
            data.spill.install(range, &mut data.cells, value_at)
        } else {
            data.spill
                .reinstall(range, &mut data.cells, vacated, value_at)
        };
        (cell_value(matrix.into_first()), changed)
    }
}
