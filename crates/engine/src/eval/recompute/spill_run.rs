use super::pending_spills::SpillNode;
use super::phases::Phase;
use super::spill_changes::SpillOutcome;
use super::spill_walk::{PassState, SpillOrder};
use crate::calc::Ast;
use crate::eval::array::dynamic_recompute_within_limit;
use crate::eval::matrix::EvalMatrix;
use crate::eval::{cell_value, iteration, spilled_slot, EvalPass};
use crate::formula_slots::FormulaResults;
use crate::sheet_handle::SheetHandle;
use crate::spill::{spill_ownership_within_budget, SpillRange, VacatedSpill};
use crate::store::CellStore;
use crate::types::{
    AbsCellKey, CellKey, EvalResult, FormulaEntry, FormulaError, FormulaResult, Value, KIND_ERROR,
};

enum SpillResult {
    /// Owns no spill cell: a reference to one cell, or no array after all.
    One(EvalResult),
    Array(EvalMatrix),
}

fn one_value(result: Value) -> FormulaResult<SpillResult> {
    match result {
        Value::Error(error) => Err(error),
        value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
            Ok(SpillResult::One(value))
        }
    }
}

/// `#NUM!` guards against a spill that never settles. It runs again only when
/// an earlier one changed what it read, so no order needs more runs.
fn refusal(spill: SpillNode, order: &mut SpillOrder) -> Option<FormulaError> {
    if let Some(Phase::Refused(error)) = order.phases.get(spill.id) {
        return Some(error);
    }
    let runs = order.run_counts.entry(spill.id).or_insert(0);
    *runs += 1;
    if *runs <= order.phases.len() + 1 {
        return None;
    }
    debug_assert!(false, "a spill keeps changing what it reads");
    Some(FormulaError::Num)
}

impl CellStore {
    /// Returns whether the run shows if the spill is in a loop; a loop can run
    /// through a cell that did not change.
    pub(super) fn run_spill(
        &mut self,
        spill: SpillNode,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) -> bool {
        let undelivered = order.take_open_loop(spill.id);
        let refusal = refusal(spill, order);
        let phase = refusal.map_or(Phase::Settled, |_| Phase::Finished);
        order.phases.set(spill.id, phase);
        let mut outcome = self.refresh_spill(spill, refusal, pass, order);
        self.publish_spill(spill, &outcome, pass, order);
        outcome.cells.extend(undelivered);
        self.follow_spill(spill, outcome, pass, order)
    }

    pub(super) fn refresh_spill(
        &mut self,
        spill: SpillNode,
        refusal: Option<FormulaError>,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) -> SpillOutcome {
        let SpillNode { id, anchor, .. } = spill;
        let local = anchor.local();
        let value_before = self.settled_slot(spill, pass.results);
        pass.results.unsettle(id);
        // Before the cells are released: a formula that iterates over its own
        // cells starts from their values.
        let result = self
            .formula_slots
            .get(id)
            .is_some_and(FormulaEntry::produces_array)
            .then(|| {
                if self.iteration.is_some() {
                    iteration::enter_runtime_formula(anchor);
                }
                match refusal {
                    Some(error) => Err(error),
                    None => self.evaluate_spill(spill, pass, &mut order.spill_work),
                }
            });
        let data = &mut self.sheets[anchor.sheet];
        data.spill
            .vacate(local, &mut data.cells, &mut order.vacated);

        let changed = if let Some(result) = result {
            let changed = self.install_spill_result(anchor, result, &order.vacated, pass.results);
            self.finish_iterating_spill(spill, pass);
            changed
        } else {
            // An edit replaced the formula that gave an array.
            let data = &mut self.sheets[anchor.sheet];
            data.spill.forget(local, &mut data.cells);
            self.evaluate_one(id, pass.affected, pass.results);
            Vec::new()
        };
        self.flush_pulled(pass.results);

        let vacated_range = order.vacated.range();
        let installed_range = self.sheets[anchor.sheet].spill.installed(local);
        let mut cells = order.vacated.cleared_outside(installed_range);
        cells.extend(changed);
        let value = self.settled_slot(spill, pass.results);
        let resized = installed_range != vacated_range;
        SpillOutcome {
            released: vacated_range.filter(|range| installed_range != Some(*range)),
            resized,
            value_changed: value_before.is_some() && value_before != value,
            moved: resized || self.has_moved(anchor, value_before, &cells, &order.vacated),
            cells,
        }
    }

    /// `cells` are those that changed.
    fn has_moved(
        &self,
        anchor: AbsCellKey,
        value_before: Option<(u8, u64)>,
        cells: &[CellKey],
        vacated: &VacatedSpill,
    ) -> bool {
        let Some(limits) = self.iteration.as_deref() else {
            return false;
        };
        let moved =
            |cell: AbsCellKey, before: Option<(u8, u64)>| match (before, self.shown_slot(cell)) {
                (Some(before), Some(now)) => limits.slot_moved(before, now),
                (before, now) => before != now,
            };
        moved(anchor, value_before)
            || cells.iter().any(|&cell| {
                moved(
                    AbsCellKey::from_local(anchor.sheet, cell),
                    vacated.value_at(cell),
                )
            })
    }

    /// `None` when no formula of this pass can have read it.
    fn settled_slot(&self, spill: SpillNode, results: &FormulaResults) -> Option<(u8, u64)> {
        if !results.is_settled(spill.id) {
            return None;
        }
        self.shown_slot(spill.anchor)
    }

    pub(super) fn shown_slot(&self, cell: AbsCellKey) -> Option<(u8, u64)> {
        let cells = &self.sheets.get(cell.sheet.index())?.cells;
        let (row, column) = cell.position();
        cells
            .contains_cell(row, column)
            .then(|| cells.calculated_cell_at(cells.index(row, column)))
            .flatten()
    }

    pub(super) fn waits_for_data(&self, anchor: AbsCellKey) -> bool {
        let loading = u64::try_from(FormulaError::Loading.slot()).ok();
        self.shown_slot(anchor)
            .is_some_and(|(kind, payload)| kind == KIND_ERROR && Some(payload) == loading)
    }

    fn evaluate_spill(
        &self,
        spill: SpillNode,
        pass: &mut PassState<'_>,
        spill_work: &mut usize,
    ) -> FormulaResult<SpillResult> {
        let SpillNode { id, anchor, .. } = spill;
        let sheet = anchor.sheet;
        let entry = self.formula_slots.get(id).ok_or(FormulaError::Ref)?;
        let ast = entry.ast.as_ref().ok_or(FormulaError::Value)?;
        let mut eval_pass = EvalPass {
            affected: pass.affected,
            results: pass.results,
        };
        eval_pass.results.visiting.insert(id);
        let result = self.run_recorded(id, anchor, entry, &mut eval_pass, |pass| {
            if entry.has_spill_refs() {
                let resolved = self.resolve_spill_refs(ast, sheet, pass, 0);
                self.evaluate_array(&resolved, sheet, true, pass, spill_work)
            } else {
                self.evaluate_array(ast, sheet, false, pass, spill_work)
            }
        });
        eval_pass.results.visiting.remove(id);
        result
    }

    /// Settles a loop that `spill` closed through OFFSET or INDIRECT.
    fn finish_iterating_spill(&self, spill: SpillNode, pass: &mut PassState<'_>) {
        if self.iteration.is_none() {
            return;
        }
        let mut eval_pass = EvalPass {
            affected: pass.affected,
            results: pass.results,
        };
        if let Some(value) = self.finish_runtime_formula(spill.anchor, &mut eval_pass) {
            pass.results.pull(spill.id, value);
        }
    }

    fn evaluate_array(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        has_spill_refs: bool,
        pass: &mut EvalPass<'_>,
        spill_work: &mut usize,
    ) -> FormulaResult<SpillResult> {
        let Some(bound) = self.dynamic_array_bound(ast, sheet, pass) else {
            return one_value(self.eval_ast(ast, sheet, pass, 0));
        };
        let bound = bound?;
        *spill_work =
            dynamic_recompute_within_limit(*spill_work, bound).ok_or(FormulaError::Num)?;
        // A LET over one cell can leave no array once its references resolve.
        let matrix = match self.eval_dynamic_array(ast, sheet, pass, 0) {
            Some(matrix) => matrix?,
            None if has_spill_refs => return one_value(self.eval_ast(ast, sheet, pass, 0)),
            None => return Err(FormulaError::Value),
        };

        // A bound is an upper limit except for shapes known only after
        // evaluation; charge whatever the result holds beyond it. An overrun
        // spends the whole budget, so later formulas of the pass fail before
        // reading their ranges.
        let excess = matrix.values.len().saturating_sub(bound);
        let total = dynamic_recompute_within_limit(*spill_work, excess);
        *spill_work = total.unwrap_or(usize::MAX);
        total.ok_or(FormulaError::Num)?;
        if has_spill_refs && matrix.values.len() == 1 {
            return Ok(SpillResult::One(matrix.into_first()));
        }
        Ok(SpillResult::Array(matrix))
    }

    /// Returns the cells besides the anchor whose value changed.
    fn install_spill_result(
        &mut self,
        anchor: AbsCellKey,
        result: FormulaResult<SpillResult>,
        vacated: &VacatedSpill,
        results: &mut FormulaResults,
    ) -> Vec<CellKey> {
        let (sheet, local) = (anchor.sheet, anchor.local());
        let Some(id) = self.formula_id(anchor) else {
            return Vec::new();
        };
        let matrix = match result {
            Ok(SpillResult::Array(matrix)) => matrix,
            Ok(SpillResult::One(value)) => {
                let data = &mut self.sheets[sheet];
                data.spill.forget(local, &mut data.cells);
                results.pull(id, cell_value(value));
                return Vec::new();
            }
            Err(error) => {
                let data = &mut self.sheets[sheet];
                data.spill.forget(local, &mut data.cells);
                results.pull(id, Value::Error(error));
                return self.hold_waiting_cells(sheet, vacated, None, error);
            }
        };
        let Some(range) = SpillRange::new(local, matrix.rows, matrix.columns) else {
            let data = &mut self.sheets[sheet];
            data.spill.forget(local, &mut data.cells);
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        };
        if let Err(error) = self.reserve_spill(sheet, range) {
            results.pull(id, Value::Error(error));
            return self.hold_waiting_cells(sheet, vacated, Some(range), error);
        }

        let first = cell_value(matrix.values.first().cloned().unwrap_or(Value::Blank));
        results.pull(id, first);
        let strings = &mut self.strings;
        let data = &mut self.sheets[sheet];
        let value_at = |offset: usize| spilled_slot(strings, &matrix.values[offset]);
        if vacated.owned_cells() == 0 {
            data.spill.install(range, &mut data.cells, value_at)
        } else {
            data.spill
                .reinstall(range, &mut data.cells, vacated, value_at)
        }
    }

    /// The range stays registered when it is refused, so a change inside it
    /// runs the formula again.
    fn reserve_spill(&mut self, sheet: SheetHandle, range: SpillRange) -> FormulaResult<()> {
        let data = &mut self.sheets[sheet];
        data.spill.admit(range, &mut data.cells, &data.formulas)?;
        let owned_cells = self.sheets.iter().try_fold(range.cells(), |total, data| {
            total.checked_add(data.spill.owner_count())
        });
        let is_within_budget = owned_cells.is_some_and(|owned| {
            owned <= self.spill_owner_cell_limit && spill_ownership_within_budget(owned)
        });
        let data = &mut self.sheets[sheet];
        if !is_within_budget {
            data.spill.compact(&mut data.cells);
            return Err(FormulaError::Num);
        }
        if !data.spill.reserve(range, &mut data.cells) {
            return Err(FormulaError::Num);
        }
        Ok(())
    }

    /// While the new result waits for unloaded cells, the old cells show that
    /// instead of a value that is out of date.
    fn hold_waiting_cells(
        &mut self,
        sheet: SheetHandle,
        vacated: &VacatedSpill,
        wanted: Option<SpillRange>,
        error: FormulaError,
    ) -> Vec<CellKey> {
        if error != FormulaError::Loading {
            return Vec::new();
        }
        let slot = spilled_slot(&mut self.strings, &Value::Error(error));
        let data = &mut self.sheets[sheet];
        data.spill.hold(vacated, wanted, &mut data.cells, slot)
    }
}
