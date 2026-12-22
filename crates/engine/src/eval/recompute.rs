//! Recalculation: the entry points the store calls on an edit or a clock
//! tick, and one pass over the formulas that dirty cells affect: select them,
//! run the spilling ones and what those read in the order of [`spill_walk`],
//! then the others in the order of the depth walk, writing each result to its
//! cell before the next formula runs.
//!
//! The steps of the pass are split for reading, not for the compiled engine:
//! the ones `recompute_formulas` calls are `#[inline(always)]`, so the pass
//! stays one WebAssembly function.

use super::dependency::DepthWalkInputs;
use super::*;
use crate::convert::usize_from_u32;

mod pending_spills;
mod spill_changes;
mod spill_loops;
mod spill_run;
mod spill_walk;

use pending_spills::SpillNode;
use spill_walk::{PassScope, PassState, SpillOrder};

impl CellStore {
    /// Recalculates the formulas that the dirty cells of the `seeds` sheets
    /// affect. It does not settle pivot tables, which is why the pivot settle
    /// loops call it between their own steps.
    pub(crate) fn recompute_formulas(&mut self, seeds: &[SheetHandle]) {
        if seeds.is_empty() {
            return;
        }

        if !self.has_formulas() {
            self.finish_formula_free_pass(seeds);
            return;
        }

        let _iteration_pass = IterationPassGuard::begin(self.iteration.is_some());

        let mut memo = self.formula_results.take().unwrap_or_default();
        if !self.circular.is_empty() {
            self.forget_removed_circular_formulas();
        }
        let mut may_close_loops = self.graph.take_reads_changed();
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        self.formula_slots.release_retired();
        let inputs = WalkInputs {
            sheets: &self.sheets,
            slots: &self.formula_slots,
            index,
        };
        let loops = KnownLoops {
            circular: &self.circular,
            ends: &self.loop_ends,
            reads_changed: may_close_loops,
        };
        let mut affected = collect_affected_formulas(inputs, seeds, loops, memo.take_work());

        if affected.is_empty() {
            self.finish_recompute(seeds.iter().copied(), None);
            memo.finish(affected);
            self.formula_results = Some(memo);
            return;
        }

        if !self.loop_ends.is_empty() {
            may_close_loops |= self.forget_loop_ends(&affected);
        }
        let found_cycle = self.graph.index().is_some_and(|index| {
            self.seed_depth_errors(index, &affected, &affected, &mut memo, false)
        });
        let spills = self.affected_spills(&affected);
        if spills.is_empty() {
            if self.independent_pass() {
                self.evaluate_independent_pass(&affected, &mut memo);
            } else {
                self.evaluate_selected(&affected, &mut memo, found_cycle);
            }
            self.finish_recompute(seeds.iter().copied(), Some(&affected));
        } else {
            let formulas: usize = self.sheets.iter().map(|sheet| sheet.formulas.len()).sum();
            let scope = if affected.len() == formulas {
                PassScope::Everything
            } else {
                PassScope::Affected
            };
            let order = SpillOrder::new(spills, seeds, scope, may_close_loops);
            let changed_sheets = self.run_spills(order, &mut affected, &mut memo);
            self.finish_recompute(changed_sheets.into_iter(), Some(&affected));
        }
        memo.finish(affected);
        self.formula_results = Some(memo);
    }

    /// The spills of `affected`: formulas that give an array, and those that
    /// gave one before an edit and still hold its cells.
    #[inline(always)]
    fn affected_spills(&self, affected: &FormulaWork) -> Vec<SpillNode> {
        let has_spills = self.graph.index().is_some_and(DepIndex::has_dynamic_arrays)
            || self.sheets.iter().any(|sheet| !sheet.spill.is_empty());
        if !has_spills {
            return Vec::new();
        }
        affected
            .ids()
            .filter_map(|id| self.spill_node(id))
            .collect()
    }

    /// Runs a pass that recalculates spills: first those of `order` with what
    /// they read, then every other formula. Returns the sheets whose dirty
    /// cells the pass used or added.
    #[inline(never)]
    fn run_spills(
        &mut self,
        mut order: SpillOrder,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Vec<SheetHandle> {
        results.runs = Some(Box::default());
        self.refuse_seeded_spills(results, &mut order);
        self.flush_seeded(results);
        // Only an iterating pass leaves circular results to settle here.
        if let Some(limits) = self
            .iteration
            .as_deref()
            .copied()
            .filter(|_| results.has_pulled())
        {
            self.settle_circular_references(affected, results, limits, false);
        }
        self.settle_spills(&mut PassState { affected, results }, &mut order);

        let found_cycle = self.graph.index().is_some_and(|index| {
            let additional = self.iteration.is_some();
            self.seed_depth_errors(index, affected, affected, results, additional)
        });
        self.evaluate_selected(affected, results, found_cycle);
        order.changed_sheets.into_iter().collect()
    }

    /// Seeds the depth errors of the `walked` formulas of a pass over
    /// `affected`: with `additional`, only of those without a result. Returns
    /// whether a cycle was found.
    #[inline(always)]
    fn seed_depth_errors(
        &self,
        index: &DepIndex,
        walked: &FormulaWork,
        affected: &FormulaWork,
        memo: &mut FormulaResults,
        additional: bool,
    ) -> bool {
        let inputs = DepthWalkInputs {
            sheets: &self.sheets,
            slots: &self.formula_slots,
            walked,
            affected,
            index,
            circular: &self.circular,
        };
        if additional {
            seed_additional_depth_errors(inputs, memo)
        } else {
            seed_dependency_depth_errors(inputs, memo)
        }
    }
}

/// The recalculation entry points the store calls, and the write-back every
/// pass shares.
impl CellStore {
    pub(crate) fn recompute_sheet(&mut self, sheet: SheetHandle) {
        self.recompute_seed_sheets(&[sheet]);
    }

    pub(crate) fn recompute_all_sheets(&mut self) {
        let live: Vec<SheetHandle> = SheetHandle::all(&self.sheets)
            .filter(|&sheet| self.sheet_alive[sheet])
            .collect();

        // One pass for every sheet: a pass per sheet would recalculate the
        // workbook's volatile formulas once per sheet.
        self.recompute_seed_sheets(&live);
    }

    /// Runs `recalculate`, a recalculation that no edit started: circular
    /// formulas keep the values they hold, as in Excel, which recalculates
    /// no circular reference then.
    pub(crate) fn keeping_circular_values(&mut self, recalculate: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.keep_circular_values, true);
        recalculate(self);
        self.keep_circular_values = outer;
    }

    /// Recomputes the `seeds` sheets and every sheet with a volatile formula.
    /// Adding, renaming, removing or reordering sheets changes results that
    /// no static read records: INDIRECT text names a sheet, and SHEET and
    /// SHEETS read the tabs.
    pub(crate) fn recompute_with_volatile_sheets(&mut self, mut seeds: Vec<SheetHandle>) {
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            if data.formulas.has_volatile() && !seeds.contains(&sheet) {
                seeds.push(sheet);
            }
        }

        self.recompute_seed_sheets(&seeds);
    }

    /// The edit barrier. Any source change recalculates every volatile formula
    /// in the workbook, host functions registered as volatile included, so
    /// sheets that hold volatile formulas join the seeds even when only
    /// another sheet changed. A barrier without changes does no work,
    /// volatile formulas included.
    pub(crate) fn recompute_changed(&mut self) {
        let mut seeds: Vec<SheetHandle> = SheetHandle::enumerate(self.sheets.iter())
            .filter_map(|(sheet, data)| data.formulas.has_dirty().then_some(sheet))
            .collect();

        if !seeds.is_empty() {
            seeds.extend(
                SheetHandle::enumerate(self.sheets.iter()).filter_map(|(sheet, data)| {
                    (data.formulas.has_volatile() && !data.formulas.has_dirty()).then_some(sheet)
                }),
            );
            #[cfg(feature = "host-functions")]
            {
                seeds = self.with_custom_volatile_seeds(seeds);
            }
        }

        self.recompute_seed_sheets(&seeds);
    }

    /// The host clock barrier: recalculates every volatile formula and its
    /// dependents at the instant the host already stored. Pending source
    /// changes of those sheets join the same pass.
    pub(crate) fn recompute_volatile_formulas(&mut self) {
        let volatile_sheets: Vec<SheetHandle> = SheetHandle::enumerate(self.sheets.iter())
            .filter_map(|(sheet, data)| data.formulas.has_volatile().then_some(sheet))
            .collect();
        #[cfg(feature = "host-functions")]
        let seeds = self.with_custom_volatile_seeds(volatile_sheets);
        #[cfg(not(feature = "host-functions"))]
        let seeds = volatile_sheets;

        self.keeping_circular_values(|store| store.recompute_at_volatile_serial(&seeds));
    }

    /// Recalculates the formulas that the dirty cells of the `seeds` sheets
    /// affect. A pass with volatile formulas reads the host clock once, as
    /// Excel does, so all NOW and TODAY formulas of the pass see the same
    /// instant. A pass without volatile formulas never reads the clock.
    pub(crate) fn recompute_seed_sheets(&mut self, seeds: &[SheetHandle]) {
        // Without formulas or pivot tables an edit can change no calculated
        // value, so the barrier only ends the pass. Doing that here keeps the
        // formula pass, the largest function of the engine, out of plain value
        // edits: a WebAssembly runtime that sees it run on every edit compiles
        // it while the host edits a data grid.
        if self.pivots.is_none() && !self.has_formulas() {
            self.finish_formula_free_pass(seeds);
            return;
        }

        let has_volatile = seeds.iter().any(|&sheet| {
            self.sheets
                .get(sheet.index())
                .is_some_and(|data| data.formulas.has_volatile())
        });
        if has_volatile {
            let serial = host_clock_serial();
            if serial.is_finite() {
                self.volatile_serial = serial;
            }

            // Runtime references can reach another volatile sheet without a
            // static graph edge. Evaluate both in one pass to expose cycles.
            let mut volatile_seeds = seeds.to_vec();
            volatile_seeds.extend(SheetHandle::enumerate(self.sheets.iter()).filter_map(
                |(sheet, data)| {
                    (data.formulas.has_volatile() && !seeds.contains(&sheet)).then_some(sheet)
                },
            ));
            self.recompute_at_volatile_serial(&volatile_seeds);
            return;
        }

        self.recompute_at_volatile_serial(seeds);
    }

    /// Recalculates the formulas of `seeds`, then the pivot tables whose
    /// sources or outputs the pass changed (the default engine places saved
    /// output). A workbook without pivots skips the pivot step entirely.
    fn recompute_at_volatile_serial(&mut self, seeds: &[SheetHandle]) {
        self.random.begin_pass();
        self.recompute_formulas(seeds);

        if self.pivots.is_some() {
            self.settle_pivots();
        }
    }

    /// Ends a pass for `sheets`. The pivot step first records which source
    /// rows and output blockers the pass changed, because finishing clears
    /// the dirty seeds.
    fn finish_recompute<I>(&mut self, sheets: I, affected: Option<&FormulaWork>)
    where
        I: IntoIterator<Item = SheetHandle> + Clone,
    {
        if !self.circular.is_empty() {
            self.show_circular_as_0();
        }
        if let (Some(changes), Some(work)) = (self.recalculation.as_deref_mut(), affected) {
            for key in work.keys(&self.formula_slots) {
                changes.cell(key.sheet, key.row, key.column);
            }
        }
        if self.pivots.is_some() {
            self.capture_pivot_changes(sheets.clone(), affected);
        }

        for sheet in sheets {
            let Some(data) = self.sheets.get_mut(sheet.index()) else {
                continue;
            };
            if let Some(changes) = self.recalculation.as_deref_mut() {
                changes.dirty_seeds(sheet, data);
            }
            data.finish_recompute();
        }
    }

    fn has_formulas(&self) -> bool {
        self.sheets.iter().any(|sheet| !sheet.formulas.is_empty())
    }

    /// Ends a pass of a workbook without formulas. No formula reads the edited
    /// values, so the pass only clears the dirty seeds and drops the formula
    /// state: the dependency index, the formula store and the results of the
    /// last pass, with their cached range sums.
    fn finish_formula_free_pass(&mut self, seeds: &[SheetHandle]) {
        self.finish_recompute(seeds.iter().copied(), None);
        self.graph.invalidate();
        self.formula_slots = FormulaStore::default();
        self.formula_results = None;
        if !self.circular.is_empty() || !self.loop_ends.is_empty() {
            self.circular = crate::formula_slots::FormulaBits::default();
            self.loop_ends = crate::formula_slots::FormulaBits::default();
            self.circular_revision = self.circular_revision.wrapping_add(1);
        }
    }

    /// Whether no selected formula can read another one during the pass: no
    /// static formula-to-formula reads, no runtime references (`OFFSET` and
    /// `INDIRECT` are volatile) and no iteration. Each formula then reads
    /// only stored values, so its result can go to storage at once.
    fn independent_pass(&self) -> bool {
        self.iteration.is_none()
            && !self.formula_slots.has_volatile()
            && self
                .graph
                .index()
                .is_some_and(|index| !index.has_formula_dependencies())
    }

    /// Evaluates each selected formula once and writes its result to storage
    /// at once: no pass result table, active-call bits or second write loop.
    fn evaluate_independent_pass(&mut self, affected: &FormulaWork, memo: &mut FormulaResults) {
        // No formula here reads another, so none shows a circular reference:
        // they leave the circular formulas once, here, and the loop never asks.
        if !self.circular.is_empty() {
            self.forget_circular_formulas_in(affected);
        }
        for id in affected.ids() {
            let mut pass = EvalPass {
                affected,
                results: memo,
            };
            let result = self.eval_formula_body(id, &mut pass, 0);
            debug_assert!(
                !matches!(result, Value::Error(FormulaError::Circular)),
                "a formula that reads no formula shows no circular reference"
            );
            self.store_formula_result(id, result);
        }
    }

    /// Writes the pulled results to storage and marks them settled. Most
    /// formulas pull nothing, so the check stays inline and the loop does not.
    #[inline]
    pub(super) fn flush_pulled(&mut self, results: &mut FormulaResults) {
        if results.has_pulled() {
            self.write_pulled(results);
        }
    }

    #[inline(never)]
    fn write_pulled(&mut self, results: &mut FormulaResults) {
        while let Some((id, result)) = results.pop_pulled() {
            self.settle_result(id, result, results);
        }
    }

    /// Writes the errors the depth walk seeded. With iteration on, circular
    /// results wait in the pulled list: the component pass replaces them and
    /// starts from the values the cells held before this pass.
    fn flush_seeded(&mut self, results: &mut FormulaResults) {
        if !results.seeded.is_empty() {
            self.write_seeded(results);
        }
    }

    #[inline(never)]
    fn write_seeded(&mut self, results: &mut FormulaResults) {
        let mut seeded = std::mem::take(&mut results.seeded);
        let iterating = self.iteration.is_some();
        for &(id, error) in &seeded {
            if iterating && error == FormulaError::Circular {
                results.pull(id, Value::Error(error));
            } else {
                self.settle_result(id, Value::Error(error), results);
            }
        }
        // Hand the emptied buffer back, so the next pass reuses its capacity.
        seeded.clear();
        results.seeded = seeded;
    }

    /// Evaluates every selected formula once, each after the formulas it
    /// reads, and writes its result before the next one runs.
    fn evaluate_selected(
        &mut self,
        affected: &FormulaWork,
        results: &mut FormulaResults,
        found_cycle: bool,
    ) {
        self.flush_seeded(results);
        match self.iteration.as_deref().copied() {
            Some(limits) if found_cycle => {
                self.settle_circular_references(affected, results, limits, true)
            }
            _ => self.flush_pulled(results),
        }
        if results.ordered {
            // The walk lists every selected formula it did not resolve to an
            // error, and those errors are already written.
            let order = std::mem::take(&mut results.order);
            for &id in &order {
                self.evaluate_one(id, affected, results);
            }
            results.order = order;
        } else {
            for id in affected.ids() {
                self.evaluate_one(id, affected, results);
            }
        }
    }

    /// Evaluates `id` unless this pass already has its result, then writes it
    /// and any formula it pulled.
    pub(super) fn evaluate_one(
        &mut self,
        id: FormulaId,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        // Between top-level formulas only iteration's seeded cycles wait in
        // the pulled list, so most checks need only the settled bit.
        if results.is_settled(id) || (results.has_pulled() && results.has(id)) {
            return;
        }
        let mut pass = EvalPass { affected, results };
        if self.iteration.is_some() {
            let _ = self.eval_formula_id(id, &mut pass, 0);
        } else {
            // Without iteration nothing on the evaluation path needs this
            // result before it is written, so it goes straight to the cell.
            pass.results.visiting.insert(id);
            let result = self.eval_formula_body(id, &mut pass, 0);
            pass.results.visiting.remove(id);
            self.settle_result(id, result, results);
        }
        self.flush_pulled(results);
    }

    /// Writes `id`'s result and marks it settled for this pass. One
    /// out-of-line copy serves every writer; the call is small next to the
    /// evaluation it follows.
    #[inline(never)]
    pub(super) fn settle_result(
        &mut self,
        id: FormulaId,
        result: EvalResult,
        results: &mut FormulaResults,
    ) {
        // The check stays out of `store_formula_result`, which the independent
        // pass inlines into its loop: with the check inside it was not inlined,
        // and an edit that 100,000 formulas read took 8% longer.
        let circular = matches!(result, Value::Error(FormulaError::Circular));
        let keeps_value =
            (circular || !self.circular.is_empty()) && self.note_circular(id, circular);
        if !keeps_value {
            self.store_formula_result(id, result);
        }
        results.settle(id);
    }

    fn store_formula_result(&mut self, id: FormulaId, result: EvalResult) {
        // A pass already owns the id; only liveness needs checking at write-back.
        if self.formula_slots.get(id).is_none() {
            return;
        }

        let Some(key) = self.formula_slots.location(id) else {
            return;
        };

        let interned = match &result {
            Value::Text(text) => Some(self.intern(text)),
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => None,
        };
        let sheet = key.sheet;
        let Some(data) = self.sheets.get_mut(sheet.index()) else {
            return;
        };

        let (row, column) = key.local();
        if !data.cells.contains_cell(row as usize, column as usize) {
            return;
        }

        let index = data.cells.index(row as usize, column as usize);

        let (kind, payload) = match result {
            Value::Number(value) => (KIND_NUMBER, encode_num(value)),
            Value::Text(_) => (KIND_STRING, interned.map_or(0, encode_str_id)),
            Value::Bool(value) => (KIND_BOOL, encode_num(f64::from(value))),
            Value::Blank => (KIND_EMPTY, 0),
            // Marked until the pass ends; see `show_circular_as_0`.
            Value::Error(error) => (KIND_ERROR, error.slot() as u64),
        };

        assert!(
            data.cells.set_derived(index, kind, payload),
            "calculated overlay allocation failed"
        );
    }

    /// Drops the circular formulas an edit removed, before their ids can
    /// name new formulas.
    #[cold]
    #[inline(never)]
    fn forget_removed_circular_formulas(&mut self) {
        let removed: Vec<FormulaId> = self
            .circular
            .ids()
            .filter(|&id| self.formula_slots.get(id).is_none())
            .collect();
        self.forget_circular_formulas(removed);
    }

    /// Drops the circular formulas among `affected`, a pass that recalculates
    /// them without a circular reference.
    #[cold]
    #[inline(never)]
    fn forget_circular_formulas_in(&mut self, affected: &FormulaWork) {
        let recalculated: Vec<FormulaId> = self
            .circular
            .ids()
            .filter(|&id| affected.contains(id))
            .collect();
        self.forget_circular_formulas(recalculated);
    }

    fn forget_circular_formulas(&mut self, ids: Vec<FormulaId>) {
        if ids.is_empty() {
            return;
        }
        for id in ids {
            self.circular.remove(id);
        }
        self.circular_revision = self.circular_revision.wrapping_add(1);
    }

    /// Writes 0 over each circular formula's mark, the value Excel shows.
    /// The mark kept the pass's later readers circular.
    #[cold]
    #[inline(never)]
    fn show_circular_as_0(&mut self) {
        let mark = (KIND_ERROR, FormulaError::CIRCULAR_PAYLOAD);
        for id in self.circular.ids() {
            let Some(key) = self.formula_slots.location(id) else {
                continue;
            };
            let Some(data) = self.sheets.get_mut(key.sheet.index()) else {
                continue;
            };
            let (row, column) = (usize_from_u32(key.row), usize_from_u32(key.column));
            if !data.cells.contains_cell(row, column) {
                continue;
            }
            let index = data.cells.index(row, column);
            if data.cells.calculated_cell_at(index) == Some(mark) {
                data.cells.set_derived(index, KIND_NUMBER, encode_num(0.0));
            }
        }
    }

    /// Records whether formula `id` shows a circular reference after its
    /// result, `circular` when it does. Returns `true` when its cell keeps the
    /// value it holds: a pass that keeps circular values leaves a calculated
    /// value in place.
    #[cold]
    #[inline(never)]
    fn note_circular(&mut self, id: FormulaId, circular: bool) -> bool {
        if self.formula_slots.get(id).is_none() {
            return false;
        }
        if !circular {
            if self.circular.remove(id) {
                self.circular_revision = self.circular_revision.wrapping_add(1);
            }
            return false;
        }
        if self.circular.insert(id) {
            self.circular_revision = self.circular_revision.wrapping_add(1);
        }
        self.keep_circular_values
            && self.formula_slots.location(id).is_some_and(|key| {
                self.sheets.get(key.sheet.index()).is_some_and(|data| {
                    let (row, column) = (usize_from_u32(key.row), usize_from_u32(key.column));
                    data.cells.contains_cell(row, column)
                        && data
                            .cells
                            .calculated_cell_at(data.cells.index(row, column))
                            .is_some()
                })
            })
    }
}
