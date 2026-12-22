//! The order of a pass that runs spilling formulas: depth first from the
//! pending spills. A formula waits for
//!
//! - every formula it reads ([`Wait::Formula`]);
//! - every pending spill that could reach an empty cell it reads
//!   ([`Wait::Spill`]), because a size is known only after the run;
//! - for OFFSET and INDIRECT, every pending spill whose own reads are known.
//!
//! A wait of the last two kinds can contradict the first. The walk then drops
//! it ([`SpillOrder::drop_possible_wait`]): the reader runs without that spill,
//! and again if the spill does change what it read.

use rustc_hash::{FxHashMap, FxHashSet};

use super::pending_spills::{PendingSpills, SpillNode};
use super::phases::{FormulaPhases, Phase};
use super::spill_changes::OpenLoop;
use crate::cells::CellStorage;
use crate::convert::usize_from_u32;
use crate::eval::{collect_covered_readers, ranges_intersect, spilled_cells, WalkInputs};
use crate::formula_slots::{FormulaBits, FormulaId, FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::spill::VacatedSpill;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, CellRange, FormulaEntry, KIND_EMPTY};

pub(super) struct PassState<'a> {
    pub(super) affected: &'a mut FormulaWork,
    pub(super) results: &'a mut FormulaResults,
}

#[derive(Default)]
pub(super) struct SpillOrder {
    pub(super) pending: PendingSpills,
    pub(super) phases: FormulaPhases,
    /// Whether formulas outside the pass that read spilled cells have a phase.
    covered_readers_known: bool,
    /// Whether a loop can close without a changed cell: an edit changed what some
    /// formula reads, or a formula that ended a loop runs.
    may_close_loops: bool,
    /// The formulas in `path`.
    visiting: FormulaBits,
    path: Vec<Frame>,
    /// Ranges whose formulas are all settled.
    scanned: FxHashSet<CellRange>,
    pub(super) run_counts: FxHashMap<FormulaId, usize>,
    pub(super) open_loops: Vec<OpenLoop>,
    /// Spills that a formula may have read before they ran.
    pub(super) dropped: Vec<SpillNode>,
    /// Array cells evaluated, against the limit of the pass.
    pub(super) spill_work: usize,
    /// Reused by every run.
    pub(super) vacated: VacatedSpill,
    pub(super) changed_sheets: FxHashSet<SheetHandle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PassScope {
    Everything,
    Affected,
}

struct Frame {
    formula: FormulaId,
    spill: Option<SpillNode>,
    /// Whether the frame below reads this formula, not only perhaps a cell of its
    /// spill.
    is_certain: bool,
    cursor: ReadCursor,
    /// Whether another formula ran for this one, without its spilled cells.
    has_waited: bool,
    /// Spills that wait for this formula.
    put_off: Vec<SpillNode>,
}

/// Position in a formula's cell reads, then its range reads.
#[derive(Clone, Copy, Default)]
struct ReadCursor {
    read: usize,
    /// Where the scan of the current range goes on.
    from: CellKey,
}

impl ReadCursor {
    const fn next_read(&mut self) {
        self.read += 1;
        self.from = (0, 0);
    }
}

enum Wait {
    Formula(FormulaId, AbsCellKey),
    Spill(SpillNode),
    Nothing,
}

impl SpillOrder {
    pub(super) fn new(
        spills: Vec<SpillNode>,
        seeds: &[SheetHandle],
        scope: PassScope,
        may_close_loops: bool,
    ) -> Self {
        let mut order = Self {
            covered_readers_known: scope == PassScope::Everything,
            may_close_loops,
            ..Self::default()
        };
        order.changed_sheets.extend(seeds);
        for &spill in &spills {
            order.phases.set(spill.id, Phase::Due);
        }
        order.pending.offer(spills);
        order
    }

    fn is_unsettled(&self, id: FormulaId, pass: &PassState<'_>) -> bool {
        self.phases
            .get(id)
            .map_or_else(|| awaits_result(id, pass), Phase::is_unsettled)
    }

    fn still_runs(&self, id: FormulaId, pass: &PassState<'_>) -> bool {
        self.phases
            .get(id)
            .map_or_else(|| awaits_result(id, pass), Phase::runs)
    }

    /// It runs later in any case, or no more.
    pub(super) fn ignores_changes(&self, id: FormulaId, pass: &PassState<'_>) -> bool {
        self.phases.is_finished(id) || self.still_runs(id, pass)
    }

    pub(super) fn make_due(&mut self, id: FormulaId, spill: Option<SpillNode>) {
        match spill {
            Some(spill) => {
                self.phases.set(id, Phase::Due);
                self.offer(spill);
            }
            None => self.phases.forget(id),
        }
    }

    pub(super) fn may_change(&mut self, id: FormulaId, spill: Option<SpillNode>) {
        if !self.phases.get(id).is_some_and(Phase::is_unsettled) {
            self.phases.set(id, Phase::MayChange);
        }
        if let Some(spill) = spill {
            self.offer(spill);
        }
    }

    /// A spill on the path runs when the walk gets back to it.
    fn offer(&mut self, spill: SpillNode) {
        if !self.visiting.contains(spill.id) {
            self.pending.offer([spill]);
        }
    }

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

    /// `target` is on the path and waits for the formula on top. Drops the lowest
    /// wait between them that is only possible; its spill and all above it are
    /// offered again after `target`. Returns `false` when every wait is certain.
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

    fn skip_read(&mut self, cell: AbsCellKey) {
        if let Some(frame) = self.path.last_mut() {
            frame.cursor.from = (cell.row + 1, cell.column);
        }
    }
}

fn awaits_result(id: FormulaId, pass: &PassState<'_>) -> bool {
    pass.affected.contains(id) && !pass.results.has(id)
}

fn reads_at_runtime(entry: &FormulaEntry) -> bool {
    entry.volatile() && entry.has_spill_refs()
}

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

    /// `None` unless `id` gives an array, or gave one and still holds its cells.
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
                    spill,
                    is_certain,
                    cursor: ReadCursor::default(),
                    has_waited: false,
                    put_off: Vec::new(),
                });
            } else if !order.drop_possible_wait(formula) {
                // The depth walk gave formulas that read each other their result.
                order.skip_read(cell);
            } else {
                // The new top of the path looks for its next wait.
            }
        }
    }

    fn settle_frame(&mut self, frame: Frame, pass: &mut PassState<'_>, order: &mut SpillOrder) {
        let runs = order.still_runs(frame.formula, pass);
        order.visiting.remove(frame.formula);
        order.pending.offer(frame.put_off);
        if !runs {
            match frame.spill {
                Some(spill) => order.phases.set(spill.id, Phase::Settled),
                None => order.phases.forget(frame.formula),
            }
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
        let own = spilled_cells(anchor.sheet, range);
        entry.reads.cells.iter().any(|&cell| own.contains(cell))
            || entry
                .reads
                .ranges
                .iter()
                .any(|&read| ranges_intersect(read, own))
    }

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
            // After a skipped formula the cursor is past the cell.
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
            if !order.covered_readers_known && !pass.affected.contains(id) {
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
        if !order.covered_readers_known && sheet.spill.owner(cell.local()).is_some() {
            self.know_waiting(order);
        }
        order
            .pending
            .reaching(CellRange::cell(cell))
            .map_or(Wait::Nothing, Wait::Spill)
    }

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
            if !order.covered_readers_known && self.holds_spilled_cell(range) {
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
            |order: &SpillOrder, id| !order.covered_readers_known && !pass.affected.contains(id);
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

    /// Called when the walk first meets a formula outside the pass.
    fn know_waiting(&self, order: &mut SpillOrder) {
        // Nothing else that the only unsettled spill reads can change.
        if order.phases.unsettled_count() == 1 && !order.may_close_loops {
            return;
        }
        order.covered_readers_known = true;
        let Some(inputs) = self.walk_inputs() else {
            return;
        };
        for reader in collect_covered_readers(inputs, order.phases.unsettled_ids()) {
            order.may_change(reader, self.spill_node(reader));
        }
    }
}
