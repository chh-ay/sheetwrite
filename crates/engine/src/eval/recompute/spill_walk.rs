//! The order of a pass that runs spilling formulas. A spill's cells are
//! results of its formula, so a formula that reads one waits for that spill,
//! as it waits for every formula it reads.
//!
//! The walk goes depth first from the pending spills in row order. A formula
//! runs once everything it waits for is settled:
//!
//! - every formula it reads, which the dependency index lists ([`Wait::Formula`]);
//! - every pending spill that could reach an empty cell it reads
//!   ([`Wait::Spill`]). A spill's size is known only after it ran, so such a
//!   wait can turn out to be needless;
//! - for OFFSET and INDIRECT, whose reads are known only while they run, every
//!   pending spill whose own reads are known.
//!
//! Waits of the second and third kind can contradict one of the first. The
//! walk then drops them ([`SpillOrder::drop_possible_wait`]): the reader runs
//! without that spill, and runs again if the spill does change what it read
//! ([`super::spill_changes`]).

use rustc_hash::{FxHashMap, FxHashSet};

use super::pending_spills::{PendingSpills, SpillNode};
use super::spill_changes::OpenLoop;
use crate::cells::CellStorage;
use crate::convert::usize_from_u32;
use crate::eval::{collect_covered_readers, ranges_intersect, WalkInputs};
use crate::formula_slots::{FormulaBits, FormulaId, FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::spill::VacatedSpill;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, CellRange, FormulaEntry, FormulaError, KIND_EMPTY};

/// The formulas a pass recalculates and what it knows of their results.
pub(super) struct PassState<'a> {
    pub(super) affected: &'a mut FormulaWork,
    pub(super) results: &'a mut FormulaResults,
}

/// The order of one pass. Dropped with the pass.
#[derive(Default)]
pub(super) struct SpillOrder {
    pub(super) pending: PendingSpills,
    /// Formulas that keep their value unless a pending spill changes a cell
    /// they read, directly or through other formulas.
    waiting: FormulaBits,
    /// Whether `waiting` holds the readers of what the pending spills cover.
    /// Found when the walk first meets a formula or spill outside the pass.
    waiting_is_known: bool,
    /// Whether a spill can be in a loop although no cell of it changes: an edit
    /// changed what some formula reads, or a formula that ended a loop runs.
    may_close_loops: bool,
    /// The spills that have their result for this pass.
    pub(super) ran: FormulaBits,
    /// The formulas in `path`.
    visiting: FormulaBits,
    path: Vec<Frame>,
    /// Ranges whose formulas are all settled, so their next reader does not
    /// scan them.
    scanned: FxHashSet<CellRange>,
    /// Errors that stand in place of a spill's result: circular references.
    pub(super) refused: FxHashMap<FormulaId, FormulaError>,
    /// Formulas that run no more in this pass, whatever they read: the refused
    /// ones, and those that ended a loop.
    pub(super) finished: FormulaBits,
    pub(super) run_counts: FxHashMap<FormulaId, usize>,
    pub(super) open_loops: Vec<OpenLoop>,
    /// The spills that a formula ran without, although it may read their cells.
    /// Each can be in a loop.
    pub(super) dropped: Vec<SpillNode>,
    /// Cells of the arrays this pass has evaluated, against its limit.
    pub(super) spill_work: usize,
    /// What the spill that runs now held before, reused by every spill.
    pub(super) vacated: VacatedSpill,
    pub(super) changed_sheets: FxHashSet<SheetHandle>,
}

/// Which formulas of the workbook a pass recalculates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PassScope {
    Everything,
    Affected,
}

/// A formula on the walk's path.
struct Frame {
    formula: FormulaId,
    /// The formula as a spill, when it is one.
    spill: Option<SpillNode>,
    /// Whether the frame below reads this formula, or only might read a cell
    /// that it spills into.
    is_certain: bool,
    cursor: ReadCursor,
    /// Whether another formula ran for this one, and so without its cells when
    /// it spills.
    has_waited: bool,
    /// Spills that need this formula; offered again once it is settled.
    put_off: Vec<SpillNode>,
}

/// How far the walk has looked through a formula's reads: the cells, then the
/// ranges.
#[derive(Clone, Copy, Default)]
struct ReadCursor {
    read: usize,
    /// Where the scan of the current range goes on, column by column.
    from: CellKey,
}

impl ReadCursor {
    const fn next_read(&mut self) {
        self.read += 1;
        self.from = (0, 0);
    }
}

/// What a formula waits for next.
enum Wait {
    Formula(FormulaId, AbsCellKey),
    Spill(SpillNode),
    /// Everything it reads is settled.
    Nothing,
}

impl SpillOrder {
    /// The order of a pass that recalculates `spills`; `scope` says whether
    /// formulas outside the pass exist.
    pub(super) fn new(
        spills: Vec<SpillNode>,
        seeds: &[SheetHandle],
        scope: PassScope,
        may_close_loops: bool,
    ) -> Self {
        let mut order = Self {
            waiting_is_known: scope == PassScope::Everything,
            may_close_loops,
            ..Self::default()
        };
        order.changed_sheets.extend(seeds);
        order.pending.offer(spills);
        order
    }

    /// Whether `id` can still get another value in this pass.
    fn is_unsettled(&self, id: FormulaId, pass: &PassState<'_>) -> bool {
        self.pending.contains(id) || self.waiting.contains(id) || self.still_runs(id, pass)
    }

    /// Whether the pass has yet to run `id`.
    pub(super) fn still_runs(&self, id: FormulaId, pass: &PassState<'_>) -> bool {
        if !pass.affected.contains(id) {
            return false;
        }
        if self.pending.contains(id) {
            !self.ran.contains(id)
        } else {
            !pass.results.has(id)
        }
    }

    /// Puts `error` in place of the result of `spill` for the rest of the pass.
    pub(super) fn refuse(&mut self, spill: FormulaId, error: FormulaError) {
        self.refused.insert(spill, error);
        self.finished.insert(spill);
    }

    /// Lets `formula` wait: it runs only when a cell it reads changes.
    pub(super) fn wait_for_change(&mut self, formula: FormulaId) {
        self.waiting.insert(formula);
    }

    /// Lets formulas wait for `spill` again. One on the path runs, or keeps its
    /// value, when the walk gets back to it.
    pub(super) fn offer(&mut self, spill: SpillNode) {
        if !self.visiting.contains(spill.id) {
            self.pending.offer([spill]);
        }
    }

    /// Looks at every read on the path again, after settled formulas became
    /// unsettled.
    pub(super) fn restart_reads(&mut self) {
        self.scanned.clear();
        for frame in &mut self.path {
            frame.cursor = ReadCursor::default();
        }
    }

    fn enter(&mut self, frame: Frame) {
        if let Some(spill) = frame.spill {
            self.pending.take(spill);
        }
        if let Some(below) = self.path.last_mut() {
            below.has_waited = true;
        }
        self.visiting.insert(frame.formula);
        self.path.push(frame);
    }

    /// The formula on top of the path needs `target`, which waits for it.
    /// The depth walk has resolved the loops of formulas that read each other,
    /// so a possible wait lies between the two. The lowest one is dropped: its
    /// spill and all above it wait for `target`, and are offered again after
    /// it. Returns `false` when every wait between them is certain.
    fn drop_possible_wait(&mut self, target: FormulaId) -> bool {
        let Some(target_at) = self.path.iter().rposition(|frame| frame.formula == target) else {
            return false;
        };
        let above = target_at + 1;
        let Some(dropped) = self.path[above..]
            .iter()
            .position(|frame| !frame.is_certain)
        else {
            return false;
        };
        self.dropped.extend(self.path[above + dropped].spill);
        for frame in self.path.split_off(above + dropped) {
            self.visiting.remove(frame.formula);
            let spills = frame.spill.into_iter().chain(frame.put_off);
            self.path[target_at].put_off.extend(spills);
        }
        true
    }

    /// Moves the read cursor of the top frame past the formula at `cell`.
    fn skip_read(&mut self, cell: AbsCellKey) {
        if let Some(frame) = self.path.last_mut() {
            frame.cursor.from = (cell.row + 1, cell.column);
        }
    }
}

/// Whether a run of `entry` decides which cells it reads.
fn reads_at_runtime(entry: &FormulaEntry) -> bool {
    entry.volatile() && entry.has_spill_refs()
}

/// Whether nothing is entered in a loaded cell, so a spill can fill it.
fn is_free(cells: &CellStorage, cell: AbsCellKey) -> bool {
    let (row, column) = (usize_from_u32(cell.row), usize_from_u32(cell.column));
    cells.contains_cell(row, column)
        && cells
            .loaded_source_at(row, column)
            .is_none_or(|(kind, _)| kind == KIND_EMPTY)
}

impl CellStore {
    pub(super) fn walk_inputs(&self) -> Option<WalkInputs<'_>> {
        Some(WalkInputs {
            sheets: &self.sheets,
            slots: &self.formula_slots,
            index: self.graph.index()?,
        })
    }

    /// `id` as a spill: a formula that gives an array, or one that gave one
    /// before and still holds its cells.
    pub(super) fn spill_node(&self, id: FormulaId) -> Option<SpillNode> {
        let entry = self.formula_slots.get(id)?;
        let anchor = self.formula_slots.location(id)?;
        let holds_spill = || {
            self.sheets
                .get(anchor.sheet.index())
                .is_some_and(|sheet| sheet.spill.attempt(anchor.local()).is_some())
        };
        (entry.produces_array() || holds_spill()).then(|| SpillNode {
            id,
            anchor,
            reads_at_runtime: reads_at_runtime(entry),
        })
    }

    /// Runs every pending spill and the formulas it waits for, each after what
    /// it reads.
    pub(super) fn settle_spills(&mut self, pass: &mut PassState<'_>, order: &mut SpillOrder) {
        loop {
            while let Some(spill) = order.pending.first() {
                order.enter(Frame {
                    formula: spill.id,
                    spill: Some(spill),
                    is_certain: true,
                    cursor: ReadCursor::default(),
                    has_waited: false,
                    put_off: Vec::new(),
                });
                self.settle_path(pass, order);
            }
            if !self.decide_loop(pass, order) {
                return;
            }
        }
    }

    fn settle_path(&mut self, pass: &mut PassState<'_>, order: &mut SpillOrder) {
        loop {
            let (formula, cell, spill, is_certain) = match self.next_wait(pass, order) {
                Wait::Formula(id, cell) => (id, cell, self.spill_node(id), true),
                Wait::Spill(spill) => (spill.id, spill.anchor, Some(spill), false),
                Wait::Nothing => {
                    let Some(frame) = order.path.pop() else {
                        return;
                    };
                    self.settle_frame(frame, pass, order);
                    if order.path.is_empty() {
                        return;
                    }
                    continue;
                }
            };
            if !order.visiting.contains(formula) {
                order.enter(Frame {
                    formula,
                    spill: spill.filter(|_| order.pending.contains(formula)),
                    is_certain,
                    cursor: ReadCursor::default(),
                    has_waited: false,
                    put_off: Vec::new(),
                });
            } else if !order.drop_possible_wait(formula) {
                // Formulas that read each other have their circular result.
                order.skip_read(cell);
            } else {
                // The path is shorter now; its top looks for its next wait.
            }
        }
    }

    /// Runs the formula of `frame`, whose reads are settled, unless its value
    /// holds.
    fn settle_frame(&mut self, frame: Frame, pass: &mut PassState<'_>, order: &mut SpillOrder) {
        let runs = order.still_runs(frame.formula, pass);
        order.visiting.remove(frame.formula);
        order.waiting.remove(frame.formula);
        order.pending.settle(frame.formula);
        order.pending.offer(frame.put_off);
        if !runs {
            return;
        }
        match frame.spill {
            Some(spill) => {
                let is_loop_known = self.run_spill(spill, pass, order);
                if !is_loop_known
                    && order.may_close_loops
                    && (frame.has_waited || self.reads_own_cells(spill))
                {
                    order.dropped.push(spill);
                }
            }
            None => self.evaluate_one(frame.formula, pass.affected, pass.results),
        }
    }

    fn reads_own_cells(&self, spill: SpillNode) -> bool {
        let anchor = spill.anchor;
        let installed = self.sheets[anchor.sheet].spill.installed(anchor.local());
        let (Some(range), Some(entry)) = (installed, self.formula_slots.get(spill.id)) else {
            return false;
        };
        let own = range.on_sheet(anchor.sheet);
        entry.reads.cells.iter().any(|&cell| own.contains(cell))
            || entry
                .reads
                .ranges
                .iter()
                .any(|&read| ranges_intersect(read, own))
    }

    /// The first wait of the formula on top of the path.
    fn next_wait(&self, pass: &PassState<'_>, order: &mut SpillOrder) -> Wait {
        let Some(frame) = order.path.last() else {
            return Wait::Nothing;
        };
        let (formula, mut cursor) = (frame.formula, frame.cursor);
        let Some(entry) = self.formula_slots.get(formula) else {
            return Wait::Nothing;
        };
        let reads = &entry.reads;
        let wait = loop {
            let Some(&cell) = reads.cells.get(cursor.read) else {
                break Wait::Nothing;
            };
            // A skipped formula leaves the cursor past the cell.
            let found = if cursor.from == (0, 0) {
                self.cell_wait(cell, formula, pass, order)
            } else {
                Wait::Nothing
            };
            if !matches!(found, Wait::Nothing) {
                break found;
            }
            cursor.next_read();
        };
        let wait = match wait {
            Wait::Nothing => self.range_wait(formula, &mut cursor, pass, order),
            found @ (Wait::Formula(..) | Wait::Spill(_)) => found,
        };
        let wait = match wait {
            Wait::Nothing if reads_at_runtime(entry) => order
                .pending
                .first_known()
                .map_or(Wait::Nothing, Wait::Spill),
            found @ (Wait::Nothing | Wait::Formula(..) | Wait::Spill(_)) => found,
        };
        if let Some(top) = order.path.last_mut() {
            top.cursor = cursor;
        }
        wait
    }

    fn cell_wait(
        &self,
        cell: AbsCellKey,
        reader: FormulaId,
        pass: &PassState<'_>,
        order: &mut SpillOrder,
    ) -> Wait {
        let Some(sheet) = self.sheets.get(cell.sheet.index()) else {
            return Wait::Nothing;
        };
        if let Some(id) = sheet.formulas.id(cell.local()) {
            if !order.waiting_is_known && !pass.affected.contains(id) {
                self.know_waiting(order);
            }
            return if id != reader && order.is_unsettled(id, pass) {
                Wait::Formula(id, cell)
            } else {
                Wait::Nothing
            };
        }
        if !is_free(&sheet.cells, cell) {
            return Wait::Nothing;
        }
        if !order.waiting_is_known && sheet.spill.owner(cell.local()).is_some() {
            self.know_waiting(order);
        }
        order
            .pending
            .reaching(CellRange::cell(cell))
            .map_or(Wait::Nothing, Wait::Spill)
    }

    /// The first wait in the ranges `reader` reads from `cursor` on.
    fn range_wait(
        &self,
        reader: FormulaId,
        cursor: &mut ReadCursor,
        pass: &PassState<'_>,
        order: &mut SpillOrder,
    ) -> Wait {
        let Some(entry) = self.formula_slots.get(reader) else {
            return Wait::Nothing;
        };
        let cell_count = entry.reads.cells.len();
        while let Some(&range) = entry.reads.ranges.get(cursor.read - cell_count) {
            if order.scanned.contains(&range) {
                cursor.next_read();
                continue;
            }
            if !order.waiting_is_known && self.holds_spilled_cell(range) {
                self.know_waiting(order);
            }
            if let Some((cell, id)) = self.unsettled_in(range, reader, cursor, pass, order) {
                cursor.from = cell;
                return Wait::Formula(id, AbsCellKey::from_local(range.sheet, cell));
            }
            if let Some(spill) = order.pending.reaching(range) {
                return Wait::Spill(spill);
            }
            order.scanned.insert(range);
            cursor.next_read();
        }
        Wait::Nothing
    }

    /// The first unsettled formula in `range` from the cursor on, `reader`
    /// itself aside.
    fn unsettled_in(
        &self,
        range: CellRange,
        reader: FormulaId,
        cursor: &ReadCursor,
        pass: &PassState<'_>,
        order: &mut SpillOrder,
    ) -> Option<(CellKey, FormulaId)> {
        let formulas = &self.sheets.get(range.sheet.index())?.formulas;
        let may_wait =
            |order: &SpillOrder, id| !order.waiting_is_known && !pass.affected.contains(id);
        let found = formulas.find_in(range, cursor.from, |_, id| {
            id != reader && (order.is_unsettled(id, pass) || may_wait(order, id))
        })?;
        if !may_wait(order, found.1) {
            return Some(found);
        }
        self.know_waiting(order);
        formulas.find_in(range, found.0, |_, id| {
            id != reader && order.is_unsettled(id, pass)
        })
    }

    fn holds_spilled_cell(&self, range: CellRange) -> bool {
        self.sheets
            .get(range.sheet.index())
            .is_some_and(|sheet| sheet.spill.owns_any_of(range))
    }

    /// Finds which formulas outside the pass read cells of the pending spills,
    /// when the walk first meets one outside it.
    fn know_waiting(&self, order: &mut SpillOrder) {
        // The walk serves the only pending spill now: nothing else it reads
        // can change, and without a changed read it closes no loop.
        if order.pending.has_one() && !order.may_close_loops {
            return;
        }
        order.waiting_is_known = true;
        let Some(inputs) = self.walk_inputs() else {
            return;
        };
        for reader in collect_covered_readers(inputs, order.pending.ids()) {
            if order.pending.contains(reader) {
                continue;
            }
            match self.spill_node(reader) {
                Some(spill) => {
                    order.ran.insert(reader);
                    order.offer(spill);
                }
                None => order.wait_for_change(reader),
            }
        }
    }
}
