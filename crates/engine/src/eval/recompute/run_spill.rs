//! Runs one spill: its formula, its cells, and what that changes for
//! others.

use super::spill_order::{spill_cells, PendingAnchor};
use super::CIRCULAR_MARK;
use crate::convert::usize_from_u32;
use crate::eval::cells::CellsInOrder;
use crate::eval::info::reads_own_value;
use crate::eval::matrix::{SPILL_MAX_CELLS, SPILL_MAX_COLS};
use crate::eval::place::FormulaOriginGuard;
use crate::eval::*;
use crate::spill::SpillState;
use crate::store::circular::SpillLoop;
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
        loop {
            // One formula changes nothing that it reads, but a watched run records it.
            let is_watched = results.unfinished.is_watched();
            results.set_final_inputs(!self.circular.is_iterating() && !is_watched);
            let result = self.eval_anchor_formula(anchor, &mut EvalPass { affected, results });
            results.set_final_inputs(false);

            if !results.unfinished.is_run_complete() {
                return result;
            }
            let spill_pass = results.spill_pass();
            let held = self.sheets[anchor.key.sheet]
                .spill
                .installed(anchor.key.local());
            let own = held.map(|range| spill_cells(anchor.key.sheet, range));
            let chosen = spill_pass.chosen.get(anchor.id);
            let reads_itself = own.is_some_and(|cells| {
                self.reads_written(anchor.id, cells)
                    || chosen.is_some_and(|reads| reads.ranges.iter().any(|&at| cells.meets(at)))
            });
            if !reads_itself {
                return result;
            }
            self.empty_spill(anchor.id, spill_pass);
        }
    }

    /// Whether the formula `id` reads the value of one of its `own` cells by a
    /// written reference.
    pub(in crate::eval) fn reads_written(&self, id: FormulaId, own: CellRange) -> bool {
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
        self.circular.forget_loop_of(id);
        let spill_pass = results.spill_pass();
        let data = &mut self.sheets[key.sheet];
        data.spill
            .vacate(local, &mut data.cells, &mut spill_pass.vacated_spill);

        let (given, changed) = match result {
            Ok(matrix) if !can_be_one_value || matrix.cell_count() > 1 => {
                self.install_spill(anchor, matrix, affected, results)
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

        // While loops iterate, one that can't shows 0 to its readers too, whenever
        // they were typed.
        let is_circular = given == Value::Error(FormulaError::Circular);
        let shows_0 = is_circular && self.circular.is_iterating();
        let value = if shows_0 { Value::Number(0.0) } else { given };
        let shown = if value == Value::Error(FormulaError::Circular) {
            CIRCULAR_MARK
        } else {
            spilled_slot(&mut self.strings, &value)
        };
        let cells = &self.sheets[key.sheet].cells;
        let shown_before = cells
            .calculated_cell_at(cells.index(usize_from_u32(key.row), usize_from_u32(key.column)));
        let spill_pass = results.spill_pass();
        // With iteration, a loop's value differs each time it runs.
        let counts = !self.circular.is_iterating()
            || spill_pass.vacated_spill.range().is_some()
            || self.sheets[key.sheet].spill.attempt(local).is_some();
        // Before its first result in the pass, its readers waited for it.
        let has_readers = spill_pass.has_run(id);
        let shows_other = has_readers && counts && shown_before != Some(shown);
        self.record_anchor_changes(key, changed, shows_other, spill_pass);
        if is_circular && !shows_0 {
            self.ask_loops_beside(anchor, affected, results);
        }

        if self.held_cells(id).is_none() {
            self.finish_formula(id, value, results);
            if shows_0 {
                self.circular.insert(id);
            }
            return;
        }
        // Its cells are there already, so its value can't wait for a loop.
        results.visiting.remove(id);
        self.settle_result(id, value, results);
        self.sweep_open_loop(id, results);
    }

    /// Evaluates the anchor's formula, and keeps what it read through OFFSET and
    /// INDIRECT.
    pub(in crate::eval) fn eval_anchor_formula(
        &self,
        anchor: PendingAnchor,
        pass: &mut EvalPass<'_>,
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
        let run = pass.results.spill_pass().start(id, entry, &self.random);
        let evaluated = if can_be_one_value {
            let resolved = self.resolve_spill_refs(stored_ast, key.sheet, pass, 0);
            self.eval_anchor_array(&resolved, anchor, pass)
        } else {
            self.eval_anchor_array(stored_ast, anchor, pass)
        };
        pass.results.spill_pass().finish(run, &self.random);
        let met_loop = std::mem::take(&mut pass.results.unfinished.met_loop);
        let result = calculation.settle(evaluated);

        // The formula read a cell on a loop. As in Excel, that comes before cells
        // that block the spill.
        let circular = Value::Error(FormulaError::Circular);
        if met_loop && !self.circular.is_iterating() {
            return Err(FormulaError::Circular);
        }
        let matrix = result?;
        // A search asks only for the size.
        if matrix.cells().has_errors() && !pass.results.unfinished.is_search() {
            let mut refuse_loop = |value: Value| {
                let is_right = value != circular;
                is_right.then_some(()).ok_or(FormulaError::Circular)
            };
            matrix.try_each(&mut refuse_loop)?;
        }
        Ok(matrix)
    }

    /// The matrix the `anchor`'s formula `ast` evaluates to.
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
        // An array past its sheet's edge fills no cells, but an error in an
        // argument comes before `#SPILL!`. One cell can still be a plain value.
        let data = &self.sheets[sheet];
        let fits = |size: &Extent| {
            size.cells() > 1
                && data.cells.is_inside(
                    usize_from_u32(key.row) + size.rows - 1,
                    usize_from_u32(key.column) + size.columns - 1,
                )
        };
        if let Some(size) = bound.known().filter(fits) {
            let held = data.spill.installed(key.local());
            let freed = held.map_or(0, SpillRange::cells);
            if !self.has_room_for_spill(size.cells(), freed) {
                return Err(FormulaError::Num);
            }
        }
        let _origin = FormulaOriginGuard::push(key.local());
        // The formula tells an array, but the calculation can still leave one
        // value: once spill references are resolved, or for a LET too long to
        // write out.
        let matrix = self
            .eval_dynamic_array(ast, sheet, pass, 0)
            .unwrap_or_else(|| match self.eval_ast(ast, sheet, pass, 0) {
                Value::Error(error) => Err(error),
                value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                    Ok(EvalMatrix::new(1, 1, vec![value]))
                }
            })?;
        // A calculation may have more cells than a spill, because it keeps rows
        // that repeat once.
        if matrix.cell_count() > SPILL_MAX_CELLS {
            return Err(FormulaError::Num);
        }
        if matrix.columns > SPILL_MAX_COLS {
            return Err(FormulaError::Spill);
        }
        debug_assert!(
            bound.holds(matrix.rows, matrix.columns),
            "a spill has the size its formula tells"
        );
        Ok(matrix)
    }

    /// Records what the new spill of the anchor `key` changes: the anchors its
    /// vacated range may let spill, the cells it cleared, and the spill
    /// change readers of `A1#` and of the spilled cells see.
    fn record_anchor_changes(
        &mut self,
        key: AbsCellKey,
        changed: Vec<CellKey>,
        shows_other: bool,
        spill_pass: &mut SpillPass,
    ) {
        let local = key.local();
        let vacated_range = spill_pass.vacated_spill.range();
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
            self.run_spills_again(key, colliding, spill_pass);
        }

        // The install reported the cells whose value changed; the vacated cells
        // it did not write back were cleared.
        let mut cells = spill_pass.vacated_spill.cleared_outside(installed_range);
        cells.extend(changed);
        let is_resized = installed_range != vacated_range;
        if self.keeps_spill_holders && is_resized {
            self.note_resize(key, vacated_range, spill_pass);
        }
        if !cells.is_empty() {
            self.note_spill_change(key, cells, spill_pass);
            return;
        }
        if shows_other {
            spill_pass
                .changed
                .extend(self.formula_id(key).map(|id| (CellRange::of_cell(key), id)));
        }
    }

    /// Has the spills of `anchors` run after that of `key`, which took or left cells
    /// that they want. One that a filled cell keeps out gets none of them either way.
    pub(super) fn run_spills_again(
        &self,
        key: AbsCellKey,
        anchors: Vec<CellKey>,
        spill_pass: &mut SpillPass,
    ) {
        let SheetData {
            formulas,
            cells,
            spill,
            ..
        } = &self.sheets[key.sheet];
        let Some(cause) = formulas.id(key.local()) else {
            return;
        };
        let can_get_them = |at: &CellKey| {
            let wanted = spill.attempt(*at);
            wanted.is_none_or(|range| SpillState::is_blocked_by_spills_only(range, cells, formulas))
        };
        let waiting = anchors.into_iter().filter(can_get_them);
        let ids = waiting.filter_map(|at| formulas.id(at));
        spill_pass.again.extend(ids.map(|id| (id, cause)));
    }

    /// Has the readers of the spilled `cells`, and of `anchor` with its `A1#`, run
    /// after this change.
    #[inline(never)]
    pub(super) fn note_spill_change(
        &mut self,
        anchor: AbsCellKey,
        cells: Vec<CellKey>,
        spill_pass: &mut SpillPass,
    ) {
        let sheet = anchor.sheet;
        if !cells.is_empty() {
            self.record_recalculated_cells(sheet, &cells);
            let formulas = &mut self.sheets[sheet].formulas;
            formulas.mark_cells_dirty(cells.iter().copied());
            spill_pass.seeded_sheets.insert(sheet);

            let areas = cells
                .iter()
                .map(|&cell| CellRange::of_cell(AbsCellKey::from_local(sheet, cell)));
            spill_pass.written.extend(areas.reduce(range_union));
        }

        let Some(id) = self.formula_id(anchor) else {
            return;
        };
        let keys = cells
            .iter()
            .map(|&cell| AbsCellKey::from_local(sheet, cell));
        spill_pass.changed.extend(
            keys.chain([anchor])
                .map(|key| (CellRange::of_cell(key), id)),
        );
    }

    /// Whether the workbook has room for `cells` more spilled cells once `freed`
    /// of those it holds are gone.
    pub(crate) fn has_room_for_spill(&self, cells: usize, freed: usize) -> bool {
        let held: usize = self
            .sheets
            .iter()
            .map(|sheet| sheet.spill.owner_count())
            .sum();
        self.limits
            .admit_spilled(held.saturating_sub(freed) + cells)
    }

    /// Fills the cells of `matrix`, when nothing is in their way. Returns what
    /// the anchor itself shows, and the other cells whose value changed.
    fn install_spill(
        &mut self,
        anchor: PendingAnchor,
        matrix: EvalMatrix,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> (EvalResult, Vec<CellKey>) {
        let key = anchor.key;
        let refused = |error| (Value::Error(error), Vec::new());
        let Some(range) = SpillRange::new(key.local(), matrix.rows, matrix.columns) else {
            let data = &mut self.sheets[key.sheet];
            data.spill.forget(key.local(), &mut data.cells);
            return refused(FormulaError::Num);
        };

        // A spill over cells it reads is a circular reference, unless something other
        // than a spill keeps it out of them. A written reference has it show 0, as Excel
        // does for `=SEQUENCE(SUM(A1:E1))` in A1. If OFFSET or INDIRECT chose the cells,
        // it runs without its own and fills them, and is only listed. Excel does that
        // for a written range too if the formula's own cell isn't in it, `=F6:F8` in F4.
        let data = &self.sheets[key.sheet];
        let others = SpillState::collision(range, &data.cells, &data.formulas);
        let wanted = spill_cells(key.sheet, range);
        let spill_pass = results.spill_pass();
        if others.is_ok() && spill_pass.waits.group_of(anchor.id).is_some() {
            spill_pass.waits.want(anchor.id, wanted);
        }
        let obstacle = if self.spill_meets_table(key.sheet, range)
            || self.spill_meets_merge(key.sheet, range)
        {
            Some(FormulaError::Spill)
        } else if others.is_ok() && self.reads_own_cells(anchor.id, wanted, affected, results) {
            Some(FormulaError::Circular)
        } else {
            None
        };
        if let Some(error) = obstacle {
            let data = &mut self.sheets[key.sheet];
            data.spill.refuse(range, &mut data.cells);
            return refused(error);
        }

        let reads_itself =
            others.is_ok() && self.chose_own_cells(anchor.id, wanted, affected, results);

        // It removes only other spills, so `others` still holds.
        let spill_pass = results.spill_pass();
        self.make_room(key, range, spill_pass);
        let data = &mut self.sheets[key.sheet];
        if let Err(error) = data.spill.admit(range, &mut data.cells, others) {
            return refused(error);
        }

        let last = (usize_from_u32(range.row_end), usize_from_u32(range.col_end));
        if self.grow_to_hold(key.sheet, last).is_err() {
            let data = &mut self.sheets[key.sheet];
            data.spill.refuse(range, &mut data.cells);
            return refused(FormulaError::Spill);
        }

        let has_room = self.has_room_for_spill(matrix.cell_count(), 0);
        let data = &mut self.sheets[key.sheet];
        if !has_room {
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
        let vacated = &spill_pass.vacated_spill;
        let changed = if vacated.owned_cells() == 0 {
            data.spill.install(range, &mut data.cells, value_at)
        } else {
            data.spill
                .reinstall(range, &mut data.cells, vacated, value_at)
        };
        if reads_itself {
            self.circular.add_spill_loop(SpillLoop {
                formulas: vec![anchor.id],
                wanted: Some(vec![wanted]),
            });
        }
        (cell_value(matrix.into_first()), changed)
    }
}
