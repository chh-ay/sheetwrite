//! The order of a pass that runs spilling formulas: depth first from the
//! pending spills. A formula waits for
//!
//! - every formula it reads ([`Wait::Formula`]);
//! - every pending spill that could reach an empty cell it reads
//!   ([`Wait::Spill`]), because a size is known only after the run;
//! - for OFFSET and INDIRECT, every pending spill whose own reads are known.
//!
//! A wait of the last two kinds can contradict the first. The walk then drops
//! it ([`SpillPass::drop_possible_wait`]): the reader runs without that spill,
//! and again if the spill does change what it read.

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

pub(super) struct SpillPass<'a> {
    pub(super) affected: &'a mut FormulaWork,
    pub(super) results: &'a mut FormulaResults,
    pub(super) pending: PendingSpills,
    pub(super) phases: FormulaPhases,
    /// Whether formulas outside the pass that read spilled cells have a phase.
    pub(super) covered_readers_known: bool,
    /// Whether a loop can close without a changed cell: an edit changed what some
    /// formula reads, or a formula that ended a loop runs.
    may_close_loops: bool,
    /// The formulas in `path`.
    visiting: FormulaBits,
    path: Vec<Frame>,
    settled_ranges: SettledRanges,
    pub(super) open_loops: Vec<OpenLoop>,
    /// Spills that a formula may have read before they ran.
    pub(super) dropped: Vec<SpillNode>,
    /// Reused by every run.
    pub(super) vacated: VacatedSpill,
    pub(super) changed_sheets: Vec<SheetHandle>,
}

/// The ranges several formulas read whose own formulas are all settled, so only
/// the first reader scans them.
#[derive(Default)]
struct SettledRanges {
    /// By range group: the round in which it was settled.
    rounds: Vec<u32>,
    round: u32,
}

impl SettledRanges {
    fn contains(&self, group: usize) -> bool {
        self.rounds.get(group) == Some(&(self.round + 1))
    }

    fn insert(&mut self, group: usize, groups: usize) {
        self.rounds.resize(groups, 0);
        self.rounds[group] = self.round + 1;
    }

    const fn clear(&mut self) {
        self.round += 1;
    }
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
}

impl<'a> SpillPass<'a> {
    pub(super) fn new(
        affected: &'a mut FormulaWork,
        results: &'a mut FormulaResults,
        seeds: &[SheetHandle],
        may_close_loops: bool,
    ) -> Self {
        Self {
            affected,
            results,
            pending: PendingSpills::default(),
            phases: FormulaPhases::default(),
            covered_readers_known: false,
            may_close_loops,
            visiting: FormulaBits::default(),
            path: Vec::new(),
            settled_ranges: SettledRanges::default(),
            open_loops: Vec::new(),
            dropped: Vec::new(),
            vacated: VacatedSpill::default(),
            changed_sheets: seeds.to_vec(),
        }
    }

    pub(super) fn add_spills(&mut self, spills: Vec<SpillNode>) {
        for &spill in &spills {
            self.phases.set(spill.id, Phase::Due);
        }
        self.pending.offer(spills);
    }

    /// Whether the pass selected `id` and has no result of it yet.
    fn awaits_result(&self, id: FormulaId) -> bool {
        self.affected.contains(id) && !self.results.has(id)
    }

    fn is_unsettled(&self, id: FormulaId) -> bool {
        match self.phases.get(id) {
            Some(phase) => phase.is_unsettled(),
            None => self.awaits_result(id),
        }
    }

    fn still_runs(&self, id: FormulaId) -> bool {
        match self.phases.get(id) {
            Some(phase) => phase.runs(),
            None => self.awaits_result(id),
        }
    }

    /// It runs later in any case, or no more.
    pub(super) fn ignores_changes(&self, id: FormulaId) -> bool {
        self.phases.is_finished(id) || self.still_runs(id)
    }

    pub(super) fn make_due(&mut self, id: FormulaId, node: Option<SpillNode>) {
        match node {
            Some(spill) => {
                self.phases.set(id, Phase::Due);
                self.offer(spill);
            }
            None => self.phases.forget(id),
        }
    }

    pub(super) fn may_change(&mut self, id: FormulaId, node: Option<SpillNode>) {
        if !self.phases.get(id).is_some_and(Phase::is_unsettled) {
            self.phases.set(id, Phase::MayChange);
        }
        if let Some(spill) = node {
            self.offer(spill);
        }
    }

    /// A spill on the path runs when the walk gets back to it.
    fn offer(&mut self, spill: SpillNode) {
        if !self.visiting.contains(spill.id) {
            self.pending.offer(vec![spill]);
        }
    }

    pub(super) fn restart_reads(&mut self) {
        self.settled_ranges.clear();
        for frame in &mut self.path {
            frame.cursor = ReadCursor::default();
        }
    }

    pub(super) fn note_changed_sheet(&mut self, sheet: SheetHandle) {
        if !self.changed_sheets.contains(&sheet) {
            self.changed_sheets.push(sheet);
        }
    }

    fn enter(&mut self, formula: FormulaId, node: Option<SpillNode>, is_certain: bool) {
        if let Some(spill) = node {
            self.pending.take(spill);
        }
        if let Some(below) = self.path.last_mut() {
            below.has_waited = true;
        }
        self.visiting.insert(formula);
        self.path.push(Frame {
            formula,
            spill: node,
            is_certain,
            cursor: ReadCursor::default(),
            has_waited: false,
            put_off: Vec::new(),
        });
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
        while self.path.len() > above + dropped {
            let Some(frame) = self.path.pop() else {
                break;
            };
            self.visiting.remove(frame.formula);
            let put_off = &mut self.path[target_at].put_off;
            put_off.extend(frame.spill);
            put_off.extend(frame.put_off);
        }
        true
    }

    fn skip_read(&mut self, cell: AbsCellKey) {
        if let Some(frame) = self.path.last_mut() {
            frame.cursor.from = (cell.row + 1, cell.column);
        }
    }
}

const fn reads_at_runtime(entry: &FormulaEntry) -> bool {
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

    pub(super) fn settle_spills(&mut self, pass: &mut SpillPass<'_>) {
        loop {
            while let Some(spill) = pass.pending.first() {
                pass.enter(spill.id, Some(spill), true);
                self.settle_path(pass);
            }
            if !self.decide_loop(pass) {
                return;
            }
        }
    }

    fn settle_path(&mut self, pass: &mut SpillPass<'_>) {
        while !pass.path.is_empty() {
            let (formula, cell, node, is_certain) = match self.next_wait(pass) {
                Some(Wait::Formula(id, cell)) => (id, cell, self.spill_node(id), true),
                Some(Wait::Spill(spill)) => (spill.id, spill.anchor, Some(spill), false),
                None => {
                    self.settle_top(pass);
                    continue;
                }
            };
            if !pass.visiting.contains(formula) {
                pass.enter(formula, node, is_certain);
            } else if !pass.drop_possible_wait(formula) {
                // The depth walk gave formulas that read each other their result.
                pass.skip_read(cell);
            } else {
                // The new top of the path looks for its next wait.
            }
        }
    }

    fn settle_top(&mut self, pass: &mut SpillPass<'_>) {
        let Some(frame) = pass.path.pop() else {
            return;
        };
        pass.visiting.remove(frame.formula);
        pass.pending.offer(frame.put_off);
        let runs = pass.still_runs(frame.formula);
        match frame.spill {
            Some(spill) if runs => {
                let is_loop_known = self.run_spill(spill, pass);
                if !is_loop_known
                    && pass.may_close_loops
                    && (frame.has_waited || self.reads_own_cells(spill))
                {
                    pass.dropped.push(spill);
                }
            }
            Some(spill) => pass.phases.set(spill.id, Phase::Settled),
            None if runs => self.evaluate_one(frame.formula, pass.affected, pass.results),
            None => pass.phases.forget(frame.formula),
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

    /// What the formula on top of the path waits for next.
    fn next_wait(&self, pass: &mut SpillPass<'_>) -> Option<Wait> {
        let frame = pass.path.last()?;
        let (formula, mut cursor) = (frame.formula, frame.cursor);
        let entry = self.formula_slots.get(formula)?;
        let mut wait = None;
        while let Some(&cell) = entry.reads.cells.get(cursor.read) {
            // After a skipped formula the cursor is past the cell.
            if cursor.from == (0, 0) {
                wait = self.cell_wait(cell, formula, pass);
            }
            if wait.is_some() {
                break;
            }
            cursor.next_read();
        }
        if wait.is_none() {
            wait = self.range_wait(formula, entry, &mut cursor, pass);
        }
        if wait.is_none() && reads_at_runtime(entry) {
            wait = pass.pending.first_known().map(Wait::Spill);
        }
        if let Some(top) = pass.path.last_mut() {
            top.cursor = cursor;
        }
        wait
    }

    fn cell_wait(
        &self,
        cell: AbsCellKey,
        reader: FormulaId,
        pass: &mut SpillPass<'_>,
    ) -> Option<Wait> {
        let sheet = self.sheets.get(cell.sheet.index())?;
        if let Some(id) = sheet.formulas.id(cell.local()) {
            if !pass.affected.contains(id) {
                self.know_covered_readers(pass);
            }
            return (id != reader && pass.is_unsettled(id)).then_some(Wait::Formula(id, cell));
        }
        if !is_free(&sheet.cells, cell) {
            return None;
        }
        if sheet.spill.owner(cell.local()).is_some() {
            self.know_covered_readers(pass);
        }
        pass.pending
            .reaching(CellRange::cell(cell))
            .map(Wait::Spill)
    }

    fn range_wait(
        &self,
        reader: FormulaId,
        entry: &FormulaEntry,
        cursor: &mut ReadCursor,
        pass: &mut SpillPass<'_>,
    ) -> Option<Wait> {
        let cell_count = entry.reads.cells.len();
        while let Some(&range) = entry.reads.ranges.get(cursor.read - cell_count) {
            let shared = self
                .graph
                .index()
                .and_then(|index| index.shared_range_group(range));
            if shared.is_some_and(|(group, _)| pass.settled_ranges.contains(group)) {
                cursor.next_read();
                continue;
            }
            if self.holds_spilled_cell(range) {
                self.know_covered_readers(pass);
            }
            if let Some((cell, id)) = self.unsettled_in(range, reader, cursor.from, pass) {
                cursor.from = cell;
                return Some(Wait::Formula(id, AbsCellKey::from_local(range.sheet, cell)));
            }
            if let Some(spill) = pass.pending.reaching(range) {
                return Some(Wait::Spill(spill));
            }
            if let Some((group, groups)) = shared {
                pass.settled_ranges.insert(group, groups);
            }
            cursor.next_read();
        }
        None
    }

    fn unsettled_in(
        &self,
        range: CellRange,
        reader: FormulaId,
        from: CellKey,
        pass: &mut SpillPass<'_>,
    ) -> Option<(CellKey, FormulaId)> {
        let formulas = &self.sheets.get(range.sheet.index())?.formulas;
        let (cell, id) = formulas.find_in(range, from, &|id| {
            id != reader
                && (pass.is_unsettled(id)
                    || !pass.covered_readers_known && !pass.affected.contains(id))
        })?;
        if pass.is_unsettled(id) {
            return Some((cell, id));
        }
        self.know_covered_readers(pass);
        formulas.find_in(range, cell, &|id| id != reader && pass.is_unsettled(id))
    }

    fn holds_spilled_cell(&self, range: CellRange) -> bool {
        self.sheets
            .get(range.sheet.index())
            .is_some_and(|sheet| sheet.spill.owns_any_of(range))
    }

    /// Gives formulas outside the pass a phase, once the walk meets one.
    fn know_covered_readers(&self, pass: &mut SpillPass<'_>) {
        // Nothing else that the only unsettled spill reads can change.
        let is_alone = pass.phases.unsettled_count() == 1 && !pass.may_close_loops;
        if pass.covered_readers_known || is_alone {
            return;
        }
        pass.covered_readers_known = true;
        let Some(inputs) = self.walk_inputs() else {
            return;
        };
        for reader in collect_covered_readers(inputs, pass.phases.unsettled_ids()) {
            pass.may_change(reader, self.spill_node(reader));
        }
    }
}
