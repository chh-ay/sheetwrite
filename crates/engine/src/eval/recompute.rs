//! Recalculation: the entry points the store calls on an edit or a clock
//! tick, and one pass over the formulas that dirty cells affect: select the
//! affected formulas, evaluate them without dynamic arrays in one pass, or
//! settle the spilling anchors first, round after round, and then evaluate
//! the rest, writing each result back to its cell.
//!
//! The steps of the pass are split for reading, not for the compiled engine:
//! the ones `recompute_formulas` calls are `#[inline(always)]`, so the pass
//! stays one WebAssembly function.

use super::matrix::count_cells_built;
use super::place::FormulaOriginGuard;
use super::stale_readers::{stale_runtime_readers, ChangedOutputs, SpillChange, StaleReader};
use super::*;
use crate::convert::usize_from_u32;
use crate::formula_slots::FormulaBits;
use crate::sorting::{key96, sort_by_key96};
use crate::types::CellKey;

mod spill_holders;

/// The state of one dynamic-array settle: which anchors ran and when, which
/// readers came back, and the work spent on spills. Dropped with the pass.
#[derive(Default)]
struct SpillSettle {
    processed_arrays: FxHashSet<AbsCellKey>,
    seeded_sheets: FxHashSet<SheetHandle>,
    spill_work: usize,
    // Spills are evaluated in cell order, so a spill can read another spill
    // before that one is installed. `evaluated_at` and the change log find
    // readers that ran before a spill they read changed, and the next round
    // evaluates them again. A reader that keeps coming back reads its own
    // output through other spills: that is a cycle.
    sequence: usize,
    evaluated_at: FxHashMap<AbsCellKey, usize>,
    requeued: FxHashMap<AbsCellKey, usize>,
    /// Requeues caused only by merged runtime reads cannot prove a cycle;
    /// they are capped per reader instead.
    approximately_requeued: FxHashMap<AbsCellKey, usize>,
    approximate_requeues: usize,
    cyclic: FxHashSet<AbsCellKey>,
    /// Ranges that OFFSET and INDIRECT resolved to in each anchor's last
    /// evaluation of this pass. The graph does not list them, so a spill
    /// change inside one makes that anchor stale.
    runtime_readers: FxHashMap<AbsCellKey, RuntimeReads>,
    /// The spill each anchor held before it runs again, reused by every anchor.
    vacated_spill: VacatedSpill,
    /// The range each resized spill had before an own edit, `None` for a new one, and
    /// where each anchor's is.
    ranges_before: Vec<Option<SpillRange>>,
    resized: FxHashMap<AbsCellKey, usize>,
    /// The marked spills, read when a spill first wants another's cells.
    marked: Option<FormulaBits>,
    round: RoundChanges,
}

/// What one settle round changed: the sheets whose cells changed and the
/// spill changes, in evaluation order.
#[derive(Default)]
struct RoundChanges {
    changed_sheets: FxHashSet<SheetHandle>,
    spill_changes: Vec<SpillChange>,
}

/// An anchor a settle round evaluates, and whether its formula reads a spill
/// reference (`A1#`).
#[derive(Clone, Copy)]
struct PendingAnchor {
    key: AbsCellKey,
    /// Whether the result can be one value instead of an array: the formula
    /// reads a spill, or it has one from before an edit left it no array.
    can_be_one_value: bool,
}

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

        let _iteration_pass = IterationPassGuard::begin(self.circular.is_iterating());

        let mut memo = self.formula_results.take().unwrap_or_default();
        if !self.circular.formulas().is_empty() {
            self.forget_removed_circular_formulas();
        }
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        self.formula_slots.release_retired();
        let mut affected = collect_affected_formulas(
            &self.sheets,
            &self.formula_slots,
            seeds,
            index,
            memo.take_work(),
        );
        self.select_spills_over_dirty_cells(seeds, &mut affected);

        if affected.is_empty() {
            self.finish_recompute(seeds.iter().copied(), None);
            memo.finish(affected);
            self.formula_results = Some(memo);
            return;
        }

        let found_cycle = self.order_affected(&affected, &mut memo, false);

        if !self.can_have_spills() {
            if self.independent_pass() {
                self.evaluate_independent_pass(&affected, &mut memo);
            } else {
                self.evaluate_selected(&affected, &mut memo, found_cycle);
            }

            self.finish_recompute(seeds.iter().copied(), Some(&affected));
            memo.finish(affected);
            self.formula_results = Some(memo);

            return;
        }

        self.flush_circular(&mut memo);
        if let Some(limits) = self.circular.limits().filter(|_| found_cycle) {
            self.settle_circular_references(&affected, &mut memo, limits, false);
        }

        let mut settle = SpillSettle {
            seeded_sheets: seeds.iter().copied().collect(),
            ..SpillSettle::default()
        };
        if !self.settle_dynamic_arrays(&mut affected, &mut memo, &mut settle) {
            // The dependency index went away during the settle.
            self.flush_pulled(&mut memo);
            if !self.circular.formulas().is_empty() {
                self.show_circular_as_0();
            }
            memo.finish(affected);
            self.formula_results = Some(memo);
            return;
        }

        let found_cycle = self.order_affected(&affected, &mut memo, self.circular.is_iterating());
        self.evaluate_selected(&affected, &mut memo, found_cycle);

        self.finish_recompute(settle.seeded_sheets.iter().copied(), Some(&affected));
        memo.finish(affected);
        self.formula_results = Some(memo);
    }

    /// Selects the anchors whose spilled range holds a dirty cell of the
    /// `seeds` sheets: the cell invalidates that anchor.
    #[inline(always)]
    fn select_spills_over_dirty_cells(&self, seeds: &[SheetHandle], affected: &mut FormulaWork) {
        for &sheet in seeds {
            self.select_sheet_spills_over_dirty_cells(sheet, affected);
        }
    }

    /// [`Self::select_spills_over_dirty_cells`] for one `sheet`.
    #[inline(always)]
    fn select_sheet_spills_over_dirty_cells(&self, sheet: SheetHandle, affected: &mut FormulaWork) {
        let data = &self.sheets[sheet];
        match data.formulas.dirty_seeds() {
            DirtySeeds::All => {
                for anchor in data.spill.anchors() {
                    affected.select(&self.sheets, AbsCellKey::from_local(sheet, anchor));
                }
            }
            DirtySeeds::Cells(cells) => data.spill.for_each_anchor_covering(cells, |anchor| {
                affected.select(&self.sheets, AbsCellKey::from_local(sheet, anchor));
            }),
            DirtySeeds::Ranges(rects) => {
                data.spill.for_each_anchor_intersecting(rects, |anchor| {
                    affected.select(&self.sheets, AbsCellKey::from_local(sheet, anchor));
                });
            }
        }
    }

    /// Orders `affected` for the evaluation. Returns whether a circular
    /// reference was found; with `keeps_results`, its formulas that iteration
    /// settled before the spills keep their values.
    #[inline(always)]
    fn order_affected(
        &self,
        affected: &FormulaWork,
        memo: &mut FormulaResults,
        keeps_results: bool,
    ) -> bool {
        self.graph.index().is_some_and(|index| {
            let inputs = OrderInputs {
                sheets: &self.sheets,
                slots: &self.formula_slots,
                affected,
                index,
                circular: self.circular.formulas(),
            };
            order_formulas(inputs, memo, keeps_results)
        })
    }

    /// Evaluates the spilling anchors of `affected` in cell order, round after
    /// round, until no anchor is pending: each round evaluates the pending
    /// anchors, then selects the formulas their changes affect and requeues
    /// the anchors that read a spill before it changed. Returns `false` when
    /// the dependency index went away, which ends the pass.
    #[inline(always)]
    fn settle_dynamic_arrays(
        &mut self,
        affected: &mut FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) -> bool {
        loop {
            let pending = self.pending_array_anchors(affected, &settle.processed_arrays);
            if pending.is_empty() {
                return true;
            }

            for anchor in pending {
                self.settle_array_anchor(anchor, affected, memo, settle);
            }
            let round = std::mem::take(&mut settle.round);

            let Some(index) = self.graph.index() else {
                return false;
            };

            for changed_sheet in round.changed_sheets {
                affected.extend(collect_affected_formulas(
                    &self.sheets,
                    &self.formula_slots,
                    &[changed_sheet],
                    index,
                    FormulaWork::default(),
                ));
            }
            requeue_stale_readers(
                index,
                &self.formula_slots,
                affected,
                round.spill_changes,
                settle,
            );
            self.order_affected(affected, memo, self.circular.is_iterating());
            self.flush_circular(memo);
        }
    }

    /// The affected anchors not processed yet whose formula produces an array
    /// with a known bound, sorted in cell order, each with whether it reads a
    /// spill reference.
    #[inline(always)]
    fn pending_array_anchors(
        &self,
        affected: &FormulaWork,
        processed_arrays: &FxHashSet<AbsCellKey>,
    ) -> Vec<PendingAnchor> {
        let mut pending: Vec<PendingAnchor> = affected
            .keys(&self.formula_slots)
            .filter(|key| !processed_arrays.contains(key))
            .filter_map(|key| {
                let data = self.sheets.get(key.sheet.index())?;
                let entry = data.formulas.get(key.local(), &self.formula_slots)?;

                let makes_array = entry.produces_array() && {
                    let ast = entry.ast.as_ref()?;

                    self.spill_bound(ast, key.sheet).is_some()
                };

                // An edit of the cells it reads can leave a formula no array;
                // its old spill has to go.
                let has_old_spill =
                    || !data.spill.is_empty() && data.spill.installed(key.local()).is_some();
                if !makes_array && !has_old_spill() {
                    return None;
                }

                Some(PendingAnchor {
                    key,
                    can_be_one_value: entry.has_spill_refs() || !makes_array,
                })
            })
            .collect();
        sort_by_key96(&mut pending, |anchor| {
            key96(anchor.key.sheet.raw(), anchor.key.row, anchor.key.column)
        });
        pending
    }

    /// Evaluates the `anchor`, installs its spill, and records in the
    /// settle's round what changed and in `affected` the anchors that may
    /// spill now.
    #[inline(always)]
    fn settle_array_anchor(
        &mut self,
        anchor: PendingAnchor,
        affected: &mut FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) {
        let PendingAnchor {
            key,
            can_be_one_value,
        } = anchor;
        let Some(id) = self.formula_id(key) else {
            return;
        };
        settle.processed_arrays.insert(key);
        settle.sequence += 1;
        let sequence = settle.sequence;
        settle.evaluated_at.insert(key, sequence);

        let local = key.local();
        let output_sheet = key.sheet;
        let data = &mut self.sheets[output_sheet];
        data.spill
            .vacate(local, &mut data.cells, &mut settle.vacated_spill);

        memo.unsettle(id);
        self.start_formula(id, memo);
        memo.unfinished.forget_host_calls();
        let work_before = settle.spill_work;
        let evaluated = loop {
            // One formula changes nothing that it reads.
            memo.set_final_inputs(!self.circular.is_iterating());
            let result = self.run_anchor(
                id,
                anchor,
                &mut EvalPass {
                    affected,
                    results: memo,
                },
                settle,
            );
            memo.set_final_inputs(false);
            if memo.unfinished.is_run_complete() {
                break result;
            }

            settle.spill_work = work_before;
            self.finish_missing(id, affected, memo);
        };
        memo.visiting.remove(id);

        let changed = match evaluated {
            // A reference that resolved to one cell is a plain value, as in
            // Excel: it owns no spill cell and spends none of the spill-owner
            // budget.
            Ok(matrix) if can_be_one_value && matrix.values.len() == 1 => {
                let data = &mut self.sheets[output_sheet];
                if data.spill.attempt(local).is_some() {
                    data.spill.forget(local, &mut data.cells);
                }
                memo.pull(id, cell_value(matrix.into_first()));
                Vec::new()
            }
            result => {
                if let Ok(matrix) = &result {
                    self.make_room(key, matrix, affected, settle);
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

        self.record_anchor_changes(key, changed, affected, settle);
    }

    /// Runs the anchor's formula once, and keeps what it read through OFFSET and
    /// INDIRECT.
    #[inline(always)]
    fn run_anchor(
        &self,
        id: FormulaId,
        anchor: PendingAnchor,
        pass: &mut EvalPass<'_>,
        settle: &mut SpillSettle,
    ) -> Result<EvalMatrix, FormulaError> {
        let PendingAnchor {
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
        if !can_be_one_value {
            return calculation.settle(self.evaluate_anchor(stored_ast, anchor, pass, settle));
        }

        let enclosing = start_runtime_reads();
        let resolved = self.resolve_spill_refs(stored_ast, key.sheet, pass, 0);
        let result = calculation.settle(self.evaluate_anchor(&resolved, anchor, pass, settle));
        let reads = finish_runtime_reads(enclosing);
        if reads.ranges.is_empty() {
            settle.runtime_readers.remove(&key);
        } else {
            settle.runtime_readers.insert(key, reads);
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
    /// settle's `spill_work` budget, or `Circular` for a cyclic anchor. The
    /// bound is taken first, also for a cyclic anchor.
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
        } = anchor;
        let output_sheet = key.sheet;
        let size_bound = self.spill_bound(ast, output_sheet);
        if settle.cyclic.contains(&key) {
            return Err(FormulaError::Circular);
        }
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
        affected: &mut FormulaWork,
        settle: &mut SpillSettle,
    ) {
        let local = key.local();
        let output_sheet = key.sheet;
        let vacated_range = settle.vacated_spill.range();
        // Formulas that use `A1#` read only the anchor cell. The anchor counts
        // as changed when its spill range or spilled cells changed. A new
        // anchor value alone needs no notice: a reader evaluates the anchor
        // formula on demand when it reads it.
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

            self.run_again(output_sheet, colliding, affected, settle);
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
        if is_resized || !changed.is_empty() {
            self.note_spill_change(output_sheet, changed, Some(local), settle);
        }
    }

    /// Has the spills of `anchors` run in the next round.
    #[inline(never)]
    fn run_again(
        &self,
        sheet: SheetHandle,
        anchors: Vec<CellKey>,
        affected: &mut FormulaWork,
        settle: &mut SpillSettle,
    ) {
        for anchor in anchors {
            let dependent = AbsCellKey::from_local(sheet, anchor);
            affected.select(&self.sheets, dependent);
            settle.processed_arrays.remove(&dependent);
        }
    }

    /// Has the readers of the spilled `cells`, and of `anchor` with its `A1#`, run in
    /// the next round.
    #[inline(never)]
    fn note_spill_change(
        &mut self,
        sheet: SheetHandle,
        cells: Vec<CellKey>,
        anchor: Option<CellKey>,
        settle: &mut SpillSettle,
    ) {
        let mut read_cells = cells.clone();
        read_cells.extend(anchor);
        settle.round.spill_changes.push(SpillChange {
            sheet,
            sequence: settle.sequence,
            cells: read_cells,
            output_cells: cells.len(),
        });

        if !cells.is_empty() {
            self.record_recalculated_cells(sheet, &cells);
            self.sheets[sheet].formulas.mark_cells_dirty(cells);
            settle.round.changed_sheets.insert(sheet);
            settle.seeded_sheets.insert(sheet);
        }
    }
}

/// Requeues the processed anchors that read a spill output before it changed
/// this round, and marks as cyclic a reader that keeps coming back.
#[inline(always)]
fn requeue_stale_readers(
    index: &DepIndex,
    slots: &FormulaStore,
    affected: &FormulaWork,
    spill_changes: Vec<SpillChange>,
    settle: &mut SpillSettle,
) {
    let mut stale_readers = Vec::new();
    if !settle.runtime_readers.is_empty() {
        let outputs = ChangedOutputs::new(&spill_changes);
        stale_readers.extend(stale_runtime_readers(&settle.runtime_readers, &outputs));
    }
    for change in spill_changes {
        stale_readers.extend(
            direct_readers(index, slots, change.sheet, &change.cells)
                .into_iter()
                .map(|reader| StaleReader {
                    reader,
                    changed_at: change.sequence,
                    approximate: false,
                }),
        );
    }

    for stale in stale_readers {
        let reader = stale.reader;
        let is_stale = settle
            .evaluated_at
            .get(&reader)
            .is_some_and(|&evaluated| evaluated < stale.changed_at);

        if !is_stale
            || settle.cyclic.contains(&reader)
            || !settle.processed_arrays.contains(&reader)
        {
            continue;
        }

        if stale.approximate {
            let count = settle.approximately_requeued.entry(reader).or_insert(0);
            if *count >= affected.len() {
                continue;
            }
            *count += 1;
            settle.approximate_requeues += 1;
        } else {
            let count = settle.requeued.entry(reader).or_insert(0);
            *count += 1;

            // Without a cycle, a reader comes back at most once per spill in
            // front of it, plus once per approximate requeue, whose new output
            // it may read.
            if *count > affected.len() + settle.approximate_requeues {
                settle.cyclic.insert(reader);
            }
        }

        settle.processed_arrays.remove(&reader);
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
            .filter(|&sheet| self.tabs.is_live(sheet))
            .collect();

        // One pass for every sheet: a pass per sheet would recalculate the
        // workbook's volatile formulas once per sheet.
        self.recompute_seed_sheets(&live);
    }

    /// Runs `recalculate`, a recalculation that no edit started: circular
    /// formulas keep the values they hold, as in Excel, which recalculates
    /// no circular reference then.
    pub(crate) fn keeping_circular_values(&mut self, recalculate: impl FnOnce(&mut Self)) {
        let outer = self.circular.set_keeps_values(true);
        recalculate(self);
        self.circular.set_keeps_values(outer);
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
            seeds = self.with_custom_volatile_seeds(seeds);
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
        let seeds = self.with_custom_volatile_seeds(volatile_sheets);

        self.keeping_circular_values(|store| store.recompute_at_volatile_serial(&seeds));
    }

    /// Recalculates the formulas that the dirty cells of the `seeds` sheets
    /// affect. A pass with volatile formulas reads the host clock once, as
    /// Excel does, so all NOW and TODAY formulas of the pass see the same
    /// instant.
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
            self.read_clock();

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

    /// Whether a formula has a spill, or can get one when it is calculated.
    pub(crate) fn can_have_spills(&self) -> bool {
        if !self.has_formulas() {
            return false;
        }

        // A formula that was an array can still have to give up its spill, as
        // when the name it reads now stands for one cell.
        let holds_spill = self.sheets.iter().any(|sheet| !sheet.spill.is_empty());
        let index = self.graph.index();
        holds_spill || index.is_none_or(|known| known.has_dynamic_arrays())
    }

    /// A rule can ask for the time although no formula in a cell does, so an edit
    /// reads the clock also when it calculates nothing.
    pub(crate) fn read_clock(&mut self) {
        let serial = host_clock_serial();
        if serial.is_finite() {
            self.volatile_serial = serial;
        }
    }

    /// Recalculates `seeds`, then the pivots whose sources or outputs changed.
    fn recompute_at_volatile_serial(&mut self, seeds: &[SheetHandle]) {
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
        if !self.circular.formulas().is_empty() {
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
        self.circular.clear();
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

    /// Whether no selected formula can read another one during the pass: no
    /// static formula-to-formula reads, no runtime references (`OFFSET` and
    /// `INDIRECT` are volatile) and no iteration. Each formula then reads
    /// only stored values, so its result can go to storage at once.
    fn independent_pass(&self) -> bool {
        !self.circular.is_iterating()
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
        if !self.circular.formulas().is_empty() {
            self.forget_circular_formulas_in(affected);
        }
        for id in affected.ids() {
            let mut pass = EvalPass {
                affected,
                results: memo,
            };
            let result = self.eval_formula_body(id, &mut pass);
            memo.unfinished.forget_host_calls();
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

    /// Writes the results of the circular formulas. In an iterating pass they
    /// wait in the pulled list instead: the component pass replaces them and
    /// starts from the values the cells held before this pass.
    fn flush_circular(&mut self, results: &mut FormulaResults) {
        if !results.circular.is_empty() {
            self.write_circular_results(results);
        }
    }

    #[inline(never)]
    fn write_circular_results(&mut self, results: &mut FormulaResults) {
        let mut circular = std::mem::take(&mut results.circular);
        let iterating = self.circular.is_iterating();
        for &id in &circular {
            let result = Value::Error(FormulaError::Circular);
            if iterating {
                results.pull(id, result);
            } else {
                self.settle_result(id, result, results);
            }
        }
        // Hand the emptied buffer back, so the next pass reuses its capacity.
        circular.clear();
        results.circular = circular;
    }

    /// Evaluates every selected formula once, each after the formulas it
    /// reads, and writes its result before the next one runs.
    fn evaluate_selected(
        &mut self,
        affected: &FormulaWork,
        results: &mut FormulaResults,
        found_cycle: bool,
    ) {
        self.flush_circular(results);
        match self.circular.limits() {
            Some(limits) if found_cycle => {
                self.settle_circular_references(affected, results, limits, true)
            }
            _ => self.flush_pulled(results),
        }
        results.set_final_inputs(!self.circular.is_iterating());

        if results.ordered {
            // Without the circular formulas, whose results are written.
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
    /// and the formulas it had to wait for.
    pub(super) fn evaluate_one(
        &mut self,
        id: FormulaId,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        // Between top-level formulas only iteration's circular formulas wait in
        // the pulled list, so most checks need only the settled bit.
        if results.is_settled(id) || (results.has_pulled() && results.has(id)) {
            return;
        }
        self.start_formula(id, results);
        let result = self.run_formula(id, affected, results);
        self.finish_formula(id, result, affected, results);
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
            (circular || !self.circular.formulas().is_empty()) && self.note_circular(id, circular);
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
            .formulas()
            .ids()
            .filter(|&id| self.formula_slots.get(id).is_none())
            .collect();
        self.circular.remove_all(&removed);
    }

    /// Drops the circular formulas among `affected`, a pass that recalculates
    /// them without a circular reference.
    #[cold]
    #[inline(never)]
    fn forget_circular_formulas_in(&mut self, affected: &FormulaWork) {
        let recalculated: Vec<FormulaId> = self
            .circular
            .formulas()
            .ids()
            .filter(|&id| affected.contains(id))
            .collect();
        self.circular.remove_all(&recalculated);
    }

    /// Writes 0 over each circular formula's mark, the value Excel shows.
    /// The mark kept the pass's later readers circular.
    #[cold]
    #[inline(never)]
    fn show_circular_as_0(&mut self) {
        let mark = (KIND_ERROR, FormulaError::CIRCULAR_PAYLOAD);
        for id in self.circular.formulas().ids() {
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
            self.circular.remove(id);
            return false;
        }
        self.circular.insert(id);
        self.circular.keeps_values()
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
