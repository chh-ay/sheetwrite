//! Runs one spill of a wave: its formula, its cells, and what that changes for
//! others.

use super::waves::{
    spill_cells, PendingAnchor, RunAgain, SpillChange, SpillSettle, Turns, WavePass,
};
use crate::eval::matrix::count_cells_built;
use crate::eval::place::FormulaOriginGuard;
use crate::eval::*;
use crate::types::CellKey;

type SpillResult = Result<EvalMatrix, FormulaError>;

/// What a spill's formula gives while its old spill is still in place.
pub(super) enum EarlyRun {
    Gives(SpillResult),
    /// It read these spills, which have to run first.
    Meets(Vec<FormulaId>),
    /// Its old cells have to be cleared first.
    Unsuitable,
}

impl CellStore {
    /// Runs the spill `anchor` if OFFSET or INDIRECT choose what it reads. No
    /// order tells beforehand which spills these are, and until it knows, nothing
    /// is cleared, so it can step back for them.
    pub(super) fn run_before_clearing(
        &mut self,
        anchor: PendingAnchor,
        turns: &Turns<'_>,
        pass: &mut WavePass<'_>,
    ) -> EarlyRun {
        let PendingAnchor { id, key, .. } = anchor;
        let Some(entry) = self
            .formula_slots
            .get(id)
            .filter(|formula| formula.reads_at_runtime() && !self.circular.is_iterating())
        else {
            return EarlyRun::Unsuitable;
        };
        let held = self.sheets[key.sheet].spill.attempt(key.local());
        let own_cells = held.map(|range| spill_cells(key.sheet, range));
        let is_own = |read: CellRange| own_cells.is_some_and(|own| ranges_meet(read, own));
        let mut cells = entry.reads.cells.iter();
        if cells.any(|&cell| is_own(CellRange::of_cell(cell)))
            || entry.reads.ranges.iter().any(|&range| is_own(range))
        {
            return EarlyRun::Unsuitable;
        }

        let work_before = pass.settle.spill_work;
        let result = match self.evaluate_spill(anchor, |other| turns.is_to_come(other), pass) {
            Ok(result) => result,
            Err(others) => return EarlyRun::Meets(others),
        };
        let record = pass.results.waves.as_deref();
        let chosen = record.and_then(|waves| waves.chosen.get(&id));
        if chosen.is_some_and(|reads| reads.ranges.iter().any(|&range| is_own(range))) {
            pass.settle.spill_work = work_before;
            return EarlyRun::Unsuitable;
        }
        EarlyRun::Gives(result)
    }

    /// The result of the spill `anchor`, after the formulas it met without one.
    /// When `waits_for` holds for some of those, they come back instead.
    fn evaluate_spill(
        &mut self,
        anchor: PendingAnchor,
        waits_for: impl Fn(FormulaId) -> bool,
        pass: &mut WavePass<'_>,
    ) -> Result<SpillResult, Vec<FormulaId>> {
        let id = anchor.id;
        let work_before = pass.settle.spill_work;
        pass.results.unsettle(id);
        self.start_formula(id, pass.results);
        pass.results.unfinished.forget_host_calls();
        let result = loop {
            // One formula changes nothing that it reads.
            let is_iterating = self.circular.is_iterating();
            pass.results.set_final_inputs(!is_iterating);
            let mut run = EvalPass {
                affected: pass.affected,
                results: pass.results,
            };
            let result = self.run_anchor(anchor, &mut run, pass.settle);
            pass.results.set_final_inputs(false);
            let unfinished = &mut pass.results.unfinished;
            if unfinished.is_run_complete() {
                break Ok(result);
            }

            pass.settle.spill_work = work_before;
            let missing = unfinished.missing_ids();
            let others: Vec<FormulaId> = missing.filter(|&other| waits_for(other)).collect();
            if !others.is_empty() {
                unfinished.take_missing();
                break Err(others);
            }
            self.finish_missing(id, pass.affected, pass.results);
        };
        pass.results.visiting.remove(id);
        result
    }

    /// Evaluates the `anchor`, installs its spill, and records in the
    /// settle what changed and which anchors may spill now. `early` is its result
    /// when it ran already.
    pub(super) fn settle_array_anchor(
        &mut self,
        anchor: PendingAnchor,
        early: Option<SpillResult>,
        pass: &mut WavePass<'_>,
    ) {
        let PendingAnchor { id, key, .. } = anchor;
        let local = key.local();
        let sheet = key.sheet;
        let first_change = pass.settle.changes.len();
        let first_again = pass.settle.again.len();
        let shown_before = self.shown_at(key);
        let cleared = &mut self.sheets[sheet];
        cleared
            .spill
            .vacate(local, &mut cleared.cells, &mut pass.settle.vacated_spill);

        let evaluated = early.unwrap_or_else(|| {
            let run = self.evaluate_spill(anchor, |_| false, pass);
            // It waits for none.
            run.unwrap_or(Err(FormulaError::Value))
        });

        let WavePass {
            affected,
            results: memo,
            settle,
        } = pass;
        let changed = match evaluated {
            // A reference that resolved to one cell is a plain value, as in
            // Excel: it owns no spill cell and spends none of the spill-owner
            // budget.
            Ok(matrix) if anchor.can_be_one_value && matrix.values.len() == 1 => {
                let data = &mut self.sheets[sheet];
                if data.spill.attempt(local).is_some() {
                    data.spill.forget(local, &mut data.cells);
                }
                memo.pull(id, cell_value(matrix.into_first()));
                Vec::new()
            }
            result => {
                if let Ok(matrix) = &result {
                    self.make_room(key, matrix, settle);
                }
                self.install_spill_result(key, result, &settle.vacated_spill, memo)
            }
        };
        if self.circular.is_iterating() {
            if let Some(value) = self.finish_runtime_formula(key, affected, memo) {
                memo.pull(id, value);
            }
        }
        // The anchor and any formula it pulled are written before the next
        // anchor runs, after its spill is installed.
        self.flush_pulled(memo);

        // With iteration, a loop's value differs each time it runs.
        let counts = !self.circular.is_iterating()
            || settle.vacated_spill.range().is_some()
            || self.sheets[sheet].spill.attempt(local).is_some();
        let shows_other = counts && self.shown_at(key) != shown_before;
        self.record_anchor_changes(key, changed, shows_other, settle);
        // Whatever ran until now, this formula included, did not see them.
        let ran = memo.waves.as_deref().map_or(0, |record| record.runs.len());
        for change in &mut settle.changes[first_change..] {
            change.after = ran;
        }
        for again in &mut settle.again[first_again..] {
            again.after = ran;
        }
    }

    /// The stored result of the formula at `key`.
    fn shown_at(&self, key: AbsCellKey) -> Option<(u8, u64)> {
        let cells = &self.sheets[key.sheet].cells;
        let index = cells.index(key.row as usize, key.column as usize);
        cells.calculated_cell_at(index)
    }

    /// Runs the anchor's formula once, and keeps what it read through OFFSET and
    /// INDIRECT.
    #[inline(always)]
    fn run_anchor(
        &self,
        anchor: PendingAnchor,
        pass: &mut EvalPass<'_>,
        settle: &mut SpillSettle,
    ) -> SpillResult {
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
        let record = pass.results.waves.as_deref_mut();
        let recorded = record
            .filter(|_| entry.volatile() || entry.reads_at_runtime())
            .map(|waves| waves.start(id, entry, &self.random));
        let evaluated = if can_be_one_value {
            let resolved = self.resolve_spill_refs(stored_ast, key.sheet, pass, 0);
            self.evaluate_anchor(&resolved, anchor, pass, settle)
        } else {
            self.evaluate_anchor(stored_ast, anchor, pass, settle)
        };
        if let Some((waves, run)) = pass.results.waves.as_deref_mut().zip(recorded) {
            waves.finish(run, &self.random);
        }
        let result = calculation.settle(evaluated);
        if !can_be_one_value {
            return result;
        }

        // OFFSET or INDIRECT chose the formula's own cell, or one on a loop.
        // As in Excel, that comes before cells that block the spill.
        let circular = Value::Error(FormulaError::Circular);
        result.and_then(|matrix| {
            if matrix.values.contains(&circular) {
                Err(FormulaError::Circular)
            } else {
                Ok(matrix)
            }
        })
    }

    /// The matrix the `anchor`'s formula `ast` evaluates to, charged to the
    /// settle's `spill_work` budget.
    #[inline(always)]
    fn evaluate_anchor(
        &self,
        ast: &Ast,
        anchor: PendingAnchor,
        pass: &mut EvalPass<'_>,
        settle: &mut SpillSettle,
    ) -> Result<EvalMatrix, FormulaError> {
        let PendingAnchor {
            key,
            can_be_one_value,
            ..
        } = anchor;
        let output_sheet = key.sheet;
        let size_bound = self.spill_bound(ast, output_sheet);
        let spill_work = &mut settle.spill_work;
        match size_bound {
            Some(bound) => {
                bound.refuse_too_large()?;
                let charged = bound.cells().unwrap_or(1);
                let Some(total) = dynamic_recompute_within_limit(*spill_work, charged) else {
                    return Err(FormulaError::Num);
                };
                *spill_work = total;
                let _origin = FormulaOriginGuard::push(key.local());
                // The formula tells an array, but the calculation can still
                // leave one value: once spill references are resolved, or
                // for a LET too long to write out.
                let (evaluated, built) = count_cells_built(|| {
                    match self.eval_dynamic_array(ast, output_sheet, pass, 0) {
                        Some(result) => result,
                        None => match self.eval_ast(ast, output_sheet, pass, 0) {
                            Value::Error(error) => Err(error),
                            value @ (Value::Number(_)
                            | Value::Text(_)
                            | Value::Bool(_)
                            | Value::Blank) => Ok(EvalMatrix::new(1, 1, vec![value])),
                        },
                    }
                });

                let uncharged = match &evaluated {
                    Ok(matrix) => {
                        debug_assert!(
                            bound.holds(matrix.rows, matrix.columns),
                            "a spill has the size its formula tells"
                        );
                        matrix.values.len().saturating_sub(charged)
                    }
                    // An array refused only once its source was built costs
                    // what a spill of that source costs.
                    Err(FormulaError::Num) if bound.cells().is_none() => built,
                    Err(_) => 0,
                };

                // An overrun spends the whole budget, so later formulas of the
                // pass fail before reading their ranges.
                let total = dynamic_recompute_within_limit(*spill_work, uncharged);
                *spill_work = total.unwrap_or(usize::MAX);
                total.ok_or(FormulaError::Num).and(evaluated)
            }
            // Resolving a missing spill removes its array marker. Keep the
            // scalar expression's error instead of replacing it.
            None => match self.eval_ast(ast, output_sheet, pass, 0) {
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
            },
        }
    }

    /// Records what installing the anchor `key` changed: the anchors its
    /// vacated range may let spill, the cells it cleared, and the spill
    /// change readers of `A1#` and of the spilled cells see.
    #[inline(always)]
    fn record_anchor_changes(
        &mut self,
        key: AbsCellKey,
        changed: Vec<(u32, u32)>,
        shows_other: bool,
        settle: &mut SpillSettle,
    ) {
        let local = key.local();
        let output_sheet = key.sheet;
        let vacated_range = settle.vacated_spill.range();
        // Formulas that use `A1#` read only the anchor cell, so it counts as
        // changed with its range and its spilled cells, too.
        let installed_range = self.sheets[output_sheet].spill.installed(local);

        // Attempts blocked by the vacated range may spill now. A spill that
        // comes back over the same range still blocks them, and a
        // one-cell spill vacates only its anchor, which keeps its formula;
        // skipping the scan then keeps recalculating many volatile spills
        // (OFFSET, INDIRECT) linear.
        if let Some(vacated) =
            vacated_range.filter(|range| installed_range != Some(*range) && !range.is_anchor_only())
        {
            let colliding = self.sheets[output_sheet]
                .spill
                .anchors_colliding_with(local, vacated);

            self.run_again(output_sheet, colliding, settle);
        }

        // The install reported the cells whose value changed; the vacated cells
        // it did not write back were cleared.
        let cleared = settle.vacated_spill.cleared_outside(installed_range);
        if !cleared.is_empty() {
            self.note_spill_change(output_sheet, cleared, None, settle);
        }

        let is_resized = installed_range != vacated_range;
        if self.keeps_spill_holders && is_resized {
            settle.note_resize(key, vacated_range);
        }
        if is_resized || shows_other || !changed.is_empty() {
            self.note_spill_change(output_sheet, changed, Some(local), settle);
        }
    }

    /// Has the spills of `anchors` run after this one.
    #[inline(never)]
    pub(super) fn run_again(
        &self,
        sheet: SheetHandle,
        anchors: Vec<CellKey>,
        settle: &mut SpillSettle,
    ) {
        let ids = anchors
            .into_iter()
            .filter_map(|anchor| self.sheets[sheet].formulas.id(anchor));
        settle.again.extend(ids.map(|id| RunAgain { id, after: 0 }));
    }

    /// Has the readers of the spilled `cells`, and of `anchor` with its `A1#`, run
    /// after this change.
    #[inline(never)]
    pub(super) fn note_spill_change(
        &mut self,
        sheet: SheetHandle,
        cells: Vec<CellKey>,
        anchor: Option<CellKey>,
        settle: &mut SpillSettle,
    ) {
        if !cells.is_empty() {
            self.record_recalculated_cells(sheet, &cells);
            let formulas = &mut self.sheets[sheet].formulas;
            formulas.mark_cells_dirty(cells.iter().copied());
            settle.seeded_sheets.insert(sheet);
        }

        let first_cell = settle.changed_cells.len();
        settle.changed_cells.extend(cells);
        settle.changed_cells.extend(anchor);
        if let Some(bounds) = cells_bounds(sheet, &settle.changed_cells[first_cell..]) {
            settle.changes.push(SpillChange {
                first_cell,
                bounds,
                after: 0,
            });
        }
    }

    fn install_spill_result(
        &mut self,
        key: AbsCellKey,
        result: Result<EvalMatrix, FormulaError>,
        vacated: &VacatedSpill,
        results: &mut FormulaResults,
    ) -> Vec<(u32, u32)> {
        let sheet = key.sheet;
        let local = key.local();
        let Some(id) = self.formula_id(key) else {
            return Vec::new();
        };
        let matrix = match result {
            Ok(matrix) => matrix,
            Err(error) => {
                let data = &mut self.sheets[sheet];
                data.spill.forget(local, &mut data.cells);
                results.pull(id, Value::Error(error));
                return Vec::new();
            }
        };
        let Some(range) = SpillRange::new(local, matrix.rows, matrix.columns) else {
            let data = &mut self.sheets[sheet];
            data.spill.forget(local, &mut data.cells);
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        };

        let meets_table = self.spill_meets_table(sheet, range);
        let data = &mut self.sheets[sheet];
        if meets_table {
            data.spill.register_attempt(range);
            data.spill.compact(&mut data.cells);
            results.pull(id, Value::Error(FormulaError::Spill));
            return Vec::new();
        }

        if let Err(error) = data.spill.admit(range, &mut data.cells, &data.formulas) {
            results.pull(id, Value::Error(error));
            return Vec::new();
        }

        let current_owner_cells = self.sheets.iter().try_fold(0usize, |total, data| {
            total.checked_add(data.spill.owner_count())
        });
        let within_budget = current_owner_cells
            .and_then(|total| total.checked_add(matrix.values.len()))
            .is_some_and(|owners| self.limits.admit_spilled(owners));
        let data = &mut self.sheets[sheet];
        if !within_budget {
            data.spill.compact(&mut data.cells);
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        }
        if !data.spill.reserve(range, &mut data.cells) {
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        }

        let first = cell_value(matrix.values.first().cloned().unwrap_or(Value::Blank));
        results.pull(id, first);
        let strings = &mut self.strings;
        let value_at = |offset: usize| spilled_slot(strings, &matrix.values[offset]);
        if vacated.owned_cells() == 0 {
            data.spill.install(range, &mut data.cells, value_at)
        } else {
            data.spill
                .reinstall(range, &mut data.cells, vacated, value_at)
        }
    }
}

const fn ranges_meet(left: CellRange, right: CellRange) -> bool {
    let rows = left.row_start <= right.row_end && right.row_start <= left.row_end;
    let columns = left.col_start <= right.col_end && right.col_start <= left.col_end;
    left.sheet.raw() == right.sheet.raw() && rows && columns
}
