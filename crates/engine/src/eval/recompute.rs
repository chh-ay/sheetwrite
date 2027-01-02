//! Recalculation: the entry points the store calls on an edit or a clock
//! tick, and one pass over the formulas that dirty cells affect: select the
//! affected formulas, run the spills and what they need first, and then
//! evaluate the rest, writing each result back to its cell.
//!
//! The steps of the pass are split for reading, not for the compiled engine:
//! the ones `recompute_formulas` calls are `#[inline(always)]`, so the pass
//! stays one WebAssembly function.

use super::*;
use crate::convert::usize_from_u32;
pub use spill_holders::SpillHolderChange;

mod fresh_start;
mod run_spill;
mod spill_holders;
mod spill_loops;
mod spill_order;
mod spill_pass;
mod waits;

pub(super) use run_spill::SpillResult;
pub(super) use spill_loops::{OpenLoop, SpilledValues};
pub(super) use spill_order::{spill_cells, PendingAnchor};
pub(crate) use spill_pass::SpillPass;

/// What the cell of a circular formula holds during a pass, and after it.
const CIRCULAR_MARK: (u8, u64) = (KIND_ERROR, FormulaError::CIRCULAR_PAYLOAD);
const CIRCULAR_SHOWN: (u8, u64) = (KIND_NUMBER, 0);

impl CellStore {
    /// Recalculates the formulas that the dirty cells of the `edited` sheets
    /// affect. It does not settle pivot tables, which is why the pivot settle
    /// loops call it between their own steps.
    pub(crate) fn recompute_formulas(&mut self, edited: &[SheetHandle]) {
        if edited.is_empty() {
            return;
        }

        if !self.has_formulas() {
            self.finish_formula_free_pass(edited);
            return;
        }

        let seeds = edited;

        let mut memo = self.formula_results.take().unwrap_or_default();
        if !self.circular.formulas().is_empty() {
            self.forget_removed_circular_formulas();
            // With iteration, a loop goes on from the values it holds.
            if !self.circular.is_iterating() {
                self.mark_circular();
            }
        }
        // Before the readers, so that theirs come along: a spill's first result in a
        // pass tells nobody.
        let mut spills = memo.take_work();
        self.select_spills_over_dirty_cells(seeds, &mut spills);
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        self.formula_slots.release_retired();
        let mut affected =
            collect_affected_formulas(&self.sheets, &self.formula_slots, seeds, index, spills);
        self.select_known_loops(seeds, &mut affected);

        if affected.is_empty() {
            self.finish_recompute(seeds.iter().copied(), None);
            memo.finish(affected);
            self.formula_results = Some(memo);
            return;
        }

        if !self.can_have_spills() {
            if self.independent_pass() {
                self.evaluate_independent_pass(&affected, &mut memo);
            } else {
                self.evaluate_selected(&mut affected, &mut memo);
            }

            self.finish_recompute(seeds.iter().copied(), Some(&affected));
            memo.finish(affected);
            self.formula_results = Some(memo);

            return;
        }

        memo.spill_pass().seeded_sheets.extend(seeds);
        self.calculate_spills(&mut affected, &mut memo);
        let settled = memo.end_spills();
        self.evaluate_selected(&mut affected, &mut memo);

        self.finish_recompute(settled.seeded_sheets.iter().copied(), Some(&affected));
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
        self.recheck_moved_merges();
        let mut seeds: Vec<SheetHandle> = SheetHandle::enumerate(self.sheets.iter())
            .filter_map(|(sheet, data)| data.formulas.has_dirty().then_some(sheet))
            .collect();
        if seeds.is_empty() && !self.has_waiting_pivots() {
            return;
        }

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
            self.time.forget();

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
            let slots = &self.formula_slots;
            let (Some(key), Some(entry)) = (slots.location(id), slots.get(id)) else {
                continue;
            };
            let mut pass = EvalPass {
                affected,
                results: memo,
            };
            let result = self.eval_entry(id, key, entry, &mut pass);
            memo.unfinished.forget_host_calls();
            debug_assert!(
                !matches!(result, Value::Error(FormulaError::Circular)),
                "a formula that reads no formula shows no circular reference"
            );
            self.store_result_at(key, result);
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

    /// Evaluates every selected formula, each after the formulas it reads, and
    /// writes its result before the next one runs.
    fn evaluate_selected(&mut self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        results.set_final_inputs(!self.circular.is_iterating());

        // Each RAND draws the next number, and `affected` holds them as they were
        // found, which depends on earlier edits.
        if self.formula_slots.has_volatile() {
            let mut volatile = FormulaWork::default();
            volatile.extend(affected.ids().filter(|&id| {
                let formula = self.formula_slots.get(id);
                formula.is_some_and(|entry| entry.volatile())
            }));
            for id in self.in_rows(&volatile) {
                self.evaluate_one(id, affected, results);
            }
        }

        let mut place = 0;
        while let Some(id) = affected.id_at(place) {
            place += 1;
            self.evaluate_one(id, affected, results);
        }
    }

    /// Evaluates `id` unless this pass already has its result, then writes it
    /// and the formulas it had to wait for.
    pub(super) fn evaluate_one(
        &mut self,
        id: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        // Between top-level formulas only iteration's circular formulas wait in
        // the pulled list, so most checks need only the settled bit.
        if results.is_settled(id) || (results.has_pulled() && results.has(id)) {
            return;
        }
        if self.circular.is_iterating() {
            self.run_on_stack(id, affected, results);
            return;
        }
        results.visiting.insert(id);
        let result = self.run_formula(id, affected, results);
        results.visiting.remove(id);
        self.settle_result(id, result, results);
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
        // A value from this pass isn't one that was there to keep.
        let has_run = |spill_pass: &SpillPass| spill_pass.has_run(id);
        if !keeps_value || results.spill_pass.as_deref().is_some_and(has_run) {
            self.store_formula_result(id, result);
        }
        results.settle(id);
        if let Some(record) = results.spill_pass.as_deref_mut() {
            record.note_run(id);
        }
    }

    fn store_formula_result(&mut self, id: FormulaId, result: EvalResult) {
        // A pass already owns the id; only liveness needs checking at write-back.
        if self.formula_slots.get(id).is_none() {
            return;
        }

        if let Some(key) = self.formula_slots.location(id) {
            self.store_result_at(key, result);
        }
    }

    /// Inlined for the same reason as `eval_entry`.
    #[inline(always)]
    fn store_result_at(&mut self, key: AbsCellKey, result: EvalResult) {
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
    fn show_circular_as_0(&mut self) {
        self.replace_in_circular(CIRCULAR_MARK, CIRCULAR_SHOWN);
    }

    /// Marks the circular formulas again, so that whatever reads one in this pass
    /// becomes circular too, also through OFFSET, INDIRECT or a range.
    fn mark_circular(&mut self) {
        self.replace_in_circular(CIRCULAR_SHOWN, CIRCULAR_MARK);
    }

    #[cold]
    #[inline(never)]
    fn replace_in_circular(&mut self, from: (u8, u64), to: (u8, u64)) {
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
            if data.cells.calculated_cell_at(index) == Some(from) {
                data.cells.set_derived(index, to.0, to.1);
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
                            .is_some_and(|(kind, _)| kind != KIND_EMPTY)
                })
            })
    }
}
