//! Which formulas an edit affects: the walk from dirty cells, rows and
//! rectangles through the exact and range readers, the formulas Excel
//! calculates always, and the direct readers of a set of cells.

use super::*;
use crate::eval::info::reads_own_value;
use crate::eval::run_records::{RunRecords, RuntimeRead};
use crate::eval::{cells_bounds, range_union};
use crate::types::CellKey;

/// The workbook state a reader walk looks at.
#[derive(Clone, Copy)]
pub(in crate::eval) struct WalkInputs<'a> {
    pub(in crate::eval) sheets: &'a [SheetData],
    pub(in crate::eval) slots: &'a FormulaStore,
    pub(in crate::eval) index: &'a DepIndex,
}

/// The formulas an edit affects, added to `affected`: those that the dirty
/// cells of the `seeds` sheets reach, directly or through other formulas,
/// the spills whose range holds a dirty cell, and the spills in `circular`,
/// whose loop an edit can break without reaching them. Every seed feeds one
/// id worklist, so a reader that several seeds reach enters it once, and the
/// walk visits each selected formula's readers once.
pub(in crate::eval) fn collect_affected_formulas(
    inputs: WalkInputs<'_>,
    seeds: &[SheetHandle],
    loops: KnownLoops<'_>,
    affected: FormulaWork,
) -> FormulaWork {
    with_group_marks(inputs.index, |fired| {
        let mut walk = ReaderWalk::new(inputs, None, affected, fired);
        for &seed in seeds {
            walk.seed_sheet(seed);
            walk.seed_spills_over_dirty_cells(seed);
        }
        walk.seed_loops(loops);
        walk.follow_readers();
        walk.reached
    })
}

/// What the last pass left of circular references.
#[derive(Clone, Copy)]
pub(in crate::eval) struct KnownLoops<'a> {
    /// The formulas that show a circular reference.
    pub(in crate::eval) circular: &'a FormulaBits,
    /// The ordinary formulas that end a loop through a spill.
    pub(in crate::eval) ends: &'a FormulaBits,
    /// Whether an edit since then changed what some formula reads.
    pub(in crate::eval) reads_changed: bool,
}

/// The formulas that a settled spill's changed cells reach.
#[derive(Default)]
pub(in crate::eval) struct SpillReaders {
    /// Each reads a changed cell, directly or through other formulas.
    pub(in crate::eval) changed: Vec<FormulaId>,
    /// Each reads a cell of a spill in `changed`, or a formula that does: it
    /// changes only if that spill's cells do.
    pub(in crate::eval) waiting: Vec<FormulaId>,
    /// Whether the walk came back to the spill itself.
    pub(in crate::eval) closes_loop: bool,
}

/// What [`collect_spill_readers`] follows, and where it stops.
pub(in crate::eval) struct SpillChange<'a> {
    pub(in crate::eval) spill: FormulaId,
    pub(in crate::eval) anchor: AbsCellKey,
    pub(in crate::eval) cells: &'a [CellKey],
    /// Runtime reads and host calls of the formulas that ran.
    pub(in crate::eval) runs: &'a RunRecords,
}

/// The formulas that the changed cells of `change` reach. The walk stops at
/// formulas for which `still_runs` holds: they run after the spill in any
/// case, and so do the formulas behind them.
pub(in crate::eval) fn collect_spill_readers(
    inputs: WalkInputs<'_>,
    change: &SpillChange<'_>,
    still_runs: impl Fn(FormulaId) -> bool,
) -> SpillReaders {
    let mut readers = with_group_marks(inputs.index, |fired| {
        let mut walk = ReaderWalk::new(inputs, Some(change.runs), FormulaWork::default(), fired);
        walk.read_changed_cells(change);
        walk.drop_position_read(change);
        walk.finish_spill_readers(change.spill, &still_runs)
    });

    // Only a bounding range says that these read a changed cell, which proves
    // no loop: one that leads back to the spill keeps its value.
    for possible in std::mem::take(&mut readers.possible) {
        let behind = with_group_marks(inputs.index, |fired| {
            let reached = std::iter::once(possible).collect();
            ReaderWalk::new(inputs, Some(change.runs), reached, fired)
                .finish_spill_readers(change.spill, &still_runs)
        });
        if !behind.readers.closes_loop {
            readers.readers.changed.extend(behind.readers.changed);
            readers.readers.waiting.extend(behind.readers.waiting);
        }
    }
    readers.readers
}

/// The formulas that read a cell one of `spills` covers now, directly or
/// through other formulas and spills. `spills` come first.
pub(in crate::eval) fn collect_covered_readers(
    inputs: WalkInputs<'_>,
    spills: impl IntoIterator<Item = FormulaId>,
) -> Vec<FormulaId> {
    with_group_marks(inputs.index, |fired| {
        let reached = spills.into_iter().collect();
        let mut walk = ReaderWalk::new(inputs, None, reached, fired);
        walk.follow_covered_cells(0, 0, &|_| false);
        walk.reached.into_iter().collect()
    })
}

/// The formulas that Excel calculates whenever it calculates, which a file
/// marks `ca="1"`: every volatile formula, every member of a circular
/// reference, every formula whose spill something blocks, and every formula
/// that reads one of them, directly or through other formulas.
pub(crate) fn always_calculated_formulas(
    sheets: &[SheetData],
    slots: &FormulaStore,
    index: &DepIndex,
) -> FormulaWork {
    let formulas: Vec<AbsCellKey> = SheetHandle::enumerate(sheets.iter())
        .flat_map(|(sheet, data)| {
            data.formulas
                .keys()
                .map(move |cell| AbsCellKey::from_local(sheet, cell))
        })
        .collect();
    let components = circular_components(sheets, slots, index, &formulas);
    let mut seeds: Vec<AbsCellKey> = Vec::new();
    for (sheet, data) in SheetHandle::enumerate(sheets.iter()) {
        if data.formulas.has_volatile() {
            let volatile = data.formulas.volatile_keys(slots);
            seeds.extend(volatile.map(|cell| AbsCellKey::from_local(sheet, cell)));
        }
        // Excel 16.0 saves a `#SPILL!` anchor with `ca="1"` and `aca="1"`.
        let blocked = data.spill.blocked_ranges();
        seeds.extend(blocked.map(|range| AbsCellKey::from_local(sheet, range.anchor)));
    }
    for (members, circular) in components.iter() {
        if circular {
            seeds.extend_from_slice(members);
        }
    }
    with_group_marks(index, |fired| {
        let inputs = WalkInputs {
            sheets,
            slots,
            index,
        };
        let mut walk = ReaderWalk::new(inputs, None, FormulaWork::default(), fired);
        for &seed in &seeds {
            walk.select_cell(seed);
        }
        walk.follow_readers();
        walk.reached
    })
}

struct ReaderWalk<'a> {
    sheets: &'a [SheetData],
    slots: &'a FormulaStore,
    index: &'a DepIndex,
    /// The runtime reads of the formulas that ran, in a pass that keeps them.
    runs: Option<&'a RunRecords>,
    reached: FormulaWork,
    /// Formulas that a changed cell reaches only through a bounding range.
    possible: Vec<FormulaId>,
    range_matches: Vec<usize>,
    row_matches: Vec<usize>,
    /// Range groups whose readers are already reached.
    fired: &'a mut GroupMarks,
}

/// [`SpillReaders`] with the runtime readers that need a walk of their own.
struct SpillReaderWalk {
    readers: SpillReaders,
    possible: Vec<FormulaId>,
}

impl<'a> ReaderWalk<'a> {
    fn new(
        inputs: WalkInputs<'a>,
        runs: Option<&'a RunRecords>,
        reached: FormulaWork,
        fired: &'a mut GroupMarks,
    ) -> Self {
        let WalkInputs {
            sheets,
            slots,
            index,
        } = inputs;
        Self {
            sheets,
            slots,
            index,
            runs,
            reached,
            possible: Vec::new(),
            range_matches: Vec::new(),
            row_matches: Vec::new(),
            fired,
        }
    }

    /// Reaches every formula that reads a reached one, directly or through
    /// other formulas; the reached ids are the worklist.
    fn follow_readers(&mut self) {
        self.follow_readers_until(&|_| false);
    }

    /// [`Self::follow_readers`], not past the formulas `stops` holds for.
    fn follow_readers_until(&mut self, stops: &impl Fn(FormulaId) -> bool) {
        let mut cursor = 0;
        while let Some(id) = self.reached.id_at(cursor) {
            cursor += 1;
            if stops(id) {
                continue;
            }
            if let Some(key) = self.slots.location(id) {
                self.readers(key);
            }
        }
    }

    /// Reaches the readers of the cells that the reached spills cover, and
    /// what reads those in turn. `first` is the first reached formula whose
    /// covered cells count, `first_unread` the first whose own readers are not
    /// reached yet.
    fn follow_covered_cells(
        &mut self,
        first: usize,
        first_unread: usize,
        stops: &impl Fn(FormulaId) -> bool,
    ) {
        let mut cursor = first;
        while let Some(id) = self.reached.id_at(cursor) {
            let is_unread = cursor >= first_unread;
            cursor += 1;
            if stops(id) {
                continue;
            }
            let Some(key) = self.slots.location(id) else {
                continue;
            };
            if is_unread {
                self.readers(key);
            }
            let covered = self
                .sheets
                .get(key.sheet.index())
                .and_then(|sheet| sheet.spill.installed(key.local()));
            if let Some(range) = covered.filter(|range| !range.is_anchor_only()) {
                self.readers_in(range.on_sheet(key.sheet));
            }
        }
    }

    /// Reaches the readers of the changed cells and of the anchor, which
    /// stands for the whole spill in `A1#`.
    fn read_changed_cells(&mut self, change: &SpillChange<'_>) {
        let &SpillChange { anchor, cells, .. } = change;
        self.readers(anchor);
        let Some(bounds) = cells_bounds(anchor.sheet, cells) else {
            return;
        };
        let rows = usize_from_u32(bounds.row_end - bounds.row_start) + 1;
        let columns = usize_from_u32(bounds.col_end - bounds.col_start) + 1;
        // A spill that appears changes all its cells but the anchor.
        if cells.len() + 1 >= rows * columns {
            self.readers_in(bounds);
            return;
        }
        for &cell in cells {
            self.readers(AbsCellKey::from_local(anchor.sheet, cell));
        }
    }

    /// Forgets the spill among the readers of its own cells when it reads only
    /// their positions, as `=ROWS(A1:A9)*SEQUENCE(3)` in A1 does.
    fn drop_position_read(&mut self, change: &SpillChange<'_>) {
        let &SpillChange {
            spill,
            anchor,
            cells,
            ..
        } = change;
        if !self.reached.contains(spill) {
            return;
        }
        let own_cells = cells_bounds(anchor.sheet, cells)
            .map_or(CellRange::cell(anchor), |bounds| {
                range_union(bounds, CellRange::cell(anchor))
            });
        let reads_value = self
            .slots
            .get(spill)
            .and_then(|entry| entry.ast.as_ref())
            .is_none_or(|ast| reads_own_value(ast, own_cells));
        if !reads_value {
            let reached = std::mem::take(&mut self.reached);
            self.reached = reached.into_iter().filter(|&id| id != spill).collect();
        }
    }

    /// Follows the readers reached so far, then the cells of the spills among
    /// them. `spill` is where the walk began.
    fn finish_spill_readers(
        mut self,
        spill: FormulaId,
        still_runs: &impl Fn(FormulaId) -> bool,
    ) -> SpillReaderWalk {
        let stops = |id| id == spill || still_runs(id);
        self.follow_readers_until(&stops);
        let changed_count = self.reached.len();
        self.follow_covered_cells(0, changed_count, &stops);

        let closes_loop = self.reached.contains(spill);
        let reached: Vec<FormulaId> = self.reached.into_iter().collect();
        let unsettled = |ids: &[FormulaId]| {
            ids.iter()
                .copied()
                .filter(|&id| !stops(id))
                .collect::<Vec<_>>()
        };
        let (changed, waiting) = reached.split_at(changed_count);
        SpillReaderWalk {
            readers: SpillReaders {
                changed: unsettled(changed),
                waiting: unsettled(waiting),
                closes_loop,
            },
            possible: self.possible,
        }
    }

    /// Reaches the spills whose range, installed or wanted, holds a dirty
    /// cell of `sheet`.
    fn seed_spills_over_dirty_cells(&mut self, sheet: SheetHandle) {
        let Some(data) = self.sheets.get(sheet.index()) else {
            return;
        };
        match data.formulas.dirty_seeds() {
            DirtySeeds::All => {
                for anchor in data.spill.anchors() {
                    self.select_cell(AbsCellKey::from_local(sheet, anchor));
                }
            }
            DirtySeeds::Cells(cells) => data.spill.for_each_anchor_covering(cells, |anchor| {
                self.select_cell(AbsCellKey::from_local(sheet, anchor));
            }),
            DirtySeeds::Ranges(rects) => {
                data.spill.for_each_anchor_intersecting(rects, |anchor| {
                    self.select_cell(AbsCellKey::from_local(sheet, anchor));
                });
            }
        }
    }

    /// Seeds the formulas whose loop this pass can break without a changed
    /// cell that they read. A circular spill registers no range, so an edit
    /// inside the one it wants does not reach it either.
    fn seed_loops(&mut self, loops: KnownLoops<'_>) {
        if loops.reads_changed {
            self.reached.extend(loops.ends.ids());
        }
        let slots = self.slots;
        let spills = loops
            .circular
            .ids()
            .filter(|&id| slots.get(id).is_some_and(FormulaEntry::produces_array));
        self.reached.extend(spills);
    }

    /// Reaches the readers of every cell of `range`, by the sources and range
    /// groups that meet it rather than cell by cell.
    fn readers_in(&mut self, range: CellRange) {
        let index = self.index;
        for column in range.col_start..=range.col_end {
            for band_readers in index.exact_readers_in(range, column) {
                self.select_readers(band_readers);
            }
        }
        for group in index.groups_meeting(range) {
            self.fire_group(group);
        }
        self.select_runtime_readers(range);
    }

    /// Reaches the formulas whose last run read a cell of `cells` through
    /// OFFSET or INDIRECT.
    fn select_runtime_readers(&mut self, cells: CellRange) {
        let Some(runs) = self.runs else {
            return;
        };
        runs.for_each_reader(cells, |reader, certainty| match certainty {
            RuntimeRead::Exact => _ = self.reached.insert(reader),
            RuntimeRead::Possible => self.possible.push(reader),
        });
    }

    fn select_cell(&mut self, cell: AbsCellKey) {
        if let Some(id) = self
            .sheets
            .get(cell.sheet.index())
            .and_then(|sheet| sheet.formulas.id(cell.local()))
        {
            self.reached.insert(id);
        }
    }

    fn select_readers(&mut self, readers: &[FormulaId]) {
        for &reader in readers {
            self.reached.insert(reader);
        }
    }

    fn fire_group(&mut self, group: usize) {
        if self.fired.insert(group).is_some() {
            let index = self.index;
            self.select_readers(index.group_readers(group));
        }
    }

    fn readers(&mut self, cell: AbsCellKey) {
        let index = self.index;
        self.select_readers(index.exact_readers(cell));
        index.collect_matching_range_groups(cell, &mut self.range_matches, &mut self.row_matches);
        let mut offset = 0;
        while let Some(&group) = self.range_matches.get(offset) {
            offset += 1;
            debug_assert!(
                index
                    .range_groups
                    .get(group)
                    .is_some_and(|stored| stored.range.contains(cell)),
                "each range match is a stored range group that contains the cell"
            );
            self.fire_group(group);
        }
        if self.runs.is_some() {
            self.select_runtime_readers(CellRange::cell(cell));
        }
    }

    fn seed_cell(&mut self, cell: AbsCellKey) {
        if let Some(id) = self
            .sheets
            .get(cell.sheet.index())
            .and_then(|sheet| sheet.formulas.id(cell.local()))
        {
            self.reached.insert(id);
        } else {
            // A literal has no formula id but still seeds its address's readers.
            self.readers(cell);
        }
    }

    fn seed_sheet(&mut self, seed: SheetHandle) {
        let Some(sheet) = self.sheets.get(seed.index()) else {
            return;
        };
        let index = self.index;
        match sheet.formulas.dirty_seeds() {
            DirtySeeds::Cells(cells) => {
                for &cell in cells {
                    self.seed_cell(AbsCellKey::from_local(seed, cell));
                }
            }
            DirtySeeds::Ranges(rects) => self.seed_rectangles(seed, rects),
            DirtySeeds::All => {
                for id in sheet.formulas.ids() {
                    self.reached.insert(id);
                }
                for (_, readers) in index.exact_sources_of(seed) {
                    self.select_readers(readers);
                }
                let groups = index.range_groups.iter().enumerate();
                for (group, _) in groups.filter(|(_, entry)| entry.range.sheet == seed) {
                    self.fire_group(group);
                }
            }
        }
        if sheet.formulas.has_volatile() {
            for cell in sheet.formulas.volatile_keys(self.slots) {
                self.select_cell(AbsCellKey::from_local(seed, cell));
            }
        }
    }

    fn seed_rectangles(&mut self, seed: SheetHandle, rects: &[DirtyRect]) {
        const ENUMERATED_RECT_CELLS: u64 = 4096;
        let Some(sheet) = self.sheets.get(seed.index()) else {
            return;
        };
        let index = self.index;
        let area = |rect: &DirtyRect| {
            (u64::from(rect.row_end - rect.row_start) + 1)
                .saturating_mul(u64::from(rect.col_end - rect.col_start) + 1)
        };
        let registered_sources = (sheet.formulas.len() as u64)
            .saturating_add(index.exact_sources as u64)
            .saturating_add(index.range_groups.len() as u64);
        let walked_cells = rects
            .iter()
            .map(area)
            .filter(|&cells| cells <= ENUMERATED_RECT_CELLS)
            .fold(0u64, u64::saturating_add);
        let walks_cells = walked_cells <= registered_sources;
        let is_small = |rect: &DirtyRect| walks_cells && area(rect) <= ENUMERATED_RECT_CELLS;
        let small_cells = rects.iter().filter(|rect| is_small(rect)).flat_map(|rect| {
            (rect.row_start..=rect.row_end).flat_map(move |row| {
                (rect.col_start..=rect.col_end).map(move |column| (row, column))
            })
        });
        for cell in small_cells {
            self.seed_cell(AbsCellKey::from_local(seed, cell));
        }
        if !rects.iter().any(|rect| !is_small(rect)) {
            return;
        }

        // Large edits scan registered sources, never the logical rectangle area.
        let contains = |cell| {
            rects
                .iter()
                .filter(|rect| !is_small(rect))
                .any(|rect| rect.contains(cell))
        };
        for cell in sheet.formulas.keys().filter(|&cell| contains(cell)) {
            self.select_cell(AbsCellKey::from_local(seed, cell));
        }
        for (cell, readers) in index.exact_sources_of(seed) {
            if contains(cell.local()) {
                self.select_readers(readers);
            }
        }
        for (group, entry) in index.range_groups.iter().enumerate() {
            let range = entry.range;
            if range.sheet == seed
                && rects.iter().filter(|rect| !is_small(rect)).any(|rect| {
                    rect.intersects(DirtyRect {
                        row_start: range.row_start,
                        col_start: range.col_start,
                        row_end: range.row_end,
                        col_end: range.col_end,
                    })
                })
            {
                self.fire_group(group);
            }
        }
    }
}
