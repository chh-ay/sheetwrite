//! Which formulas an edit affects: the walk from dirty cells, rows and
//! rectangles through the exact and range readers, the formulas Excel
//! calculates always, and the direct readers of a set of cells.

use super::*;
use crate::convert::usize_from_u32;
use crate::eval::info::reads_own_value;
use crate::eval::run_records::RunRecords;
use crate::eval::{cells_bounds, range_union, spilled_cells};
use crate::types::CellKey;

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

#[derive(Clone, Copy)]
pub(in crate::eval) struct KnownLoops<'a> {
    pub(in crate::eval) circular: &'a FormulaBits,
    /// Ordinary formulas that end a loop through a spill.
    pub(in crate::eval) ends: &'a FormulaBits,
    pub(in crate::eval) reads_changed: bool,
}

#[derive(Default)]
pub(in crate::eval) struct SpillReaders {
    /// Read a changed cell, directly or through other formulas.
    pub(in crate::eval) changed: Vec<FormulaId>,
    /// Change only if a spill in `changed` changes its cells.
    pub(in crate::eval) waiting: Vec<FormulaId>,
    pub(in crate::eval) closes_loop: bool,
}

/// The formulas that `formula` and `cells`, which it filled or cleared, reach,
/// not past those for which `stops` holds.
pub(in crate::eval) fn collect_spill_readers(
    inputs: WalkInputs<'_>,
    runs: &RunRecords,
    formula: FormulaCell,
    cells: &[CellKey],
    stops: &dyn Fn(FormulaId) -> bool,
) -> SpillReaders {
    let stops_here = |id| id == formula.id || stops(id);
    let (mut readers, possible) = with_group_marks(inputs.index, |fired| {
        let mut walk = ReaderWalk::new(inputs, Some(runs), FormulaWork::default(), fired);
        walk.read_changed_cells(formula.cell, cells);
        walk.drop_position_read(formula, cells);
        walk.finish_spill_readers(formula.id, &stops_here)
    });

    // Only a bounding range says that these read a changed cell, which proves
    // no loop: one that leads back to the spill keeps its value.
    for id in possible {
        let (mut behind, _) = with_group_marks(inputs.index, |fired| {
            let mut reached = FormulaWork::default();
            reached.insert(id);
            ReaderWalk::new(inputs, Some(runs), reached, fired)
                .finish_spill_readers(formula.id, &stops_here)
        });
        if !behind.closes_loop {
            readers.changed.append(&mut behind.changed);
            readers.waiting.append(&mut behind.waiting);
        }
    }
    readers
}

/// `spills` and the formulas that read a cell one of them covers now,
/// directly or through other formulas and spills.
pub(in crate::eval) fn collect_covered_readers(
    inputs: WalkInputs<'_>,
    spills: FormulaWork,
) -> Vec<FormulaId> {
    with_group_marks(inputs.index, |fired| {
        let mut walk = ReaderWalk::new(inputs, None, spills, fired);
        walk.follow_covered_cells(0, &|_| false);
        walk.reached.ids().collect()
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
    runs: Option<&'a RunRecords>,
    reached: FormulaWork,
    /// Reached only through a bounding range.
    possible: Vec<FormulaId>,
    range_matches: Vec<usize>,
    row_matches: Vec<usize>,
    fired: &'a mut GroupMarks,
}

impl<'a> ReaderWalk<'a> {
    const fn new(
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

    fn follow_readers(&mut self) {
        self.follow_readers_until(&|_| false);
    }

    fn follow_readers_until(&mut self, stops: &dyn Fn(FormulaId) -> bool) {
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

    /// `first_unread` is the first reached formula whose own readers are not
    /// reached yet.
    fn follow_covered_cells(&mut self, first_unread: usize, stops: &dyn Fn(FormulaId) -> bool) {
        let mut cursor = 0;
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
                self.readers_in(spilled_cells(key.sheet, range));
            }
        }
    }

    /// The anchor stands for the whole spill in `A1#`.
    fn read_changed_cells(&mut self, anchor: AbsCellKey, cells: &[CellKey]) {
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

    /// `=ROWS(A1:A9)*SEQUENCE(3)` in A1 reads only the positions of its own
    /// cells, so it is no loop.
    fn drop_position_read(&mut self, formula: FormulaCell, cells: &[CellKey]) {
        if !self.reached.contains(formula.id) {
            return;
        }
        let anchor = CellRange::cell(formula.cell);
        let own_cells = cells_bounds(formula.cell.sheet, cells)
            .map_or(anchor, |bounds| range_union(bounds, anchor));
        let reads_value = self
            .slots
            .get(formula.id)
            .and_then(|entry| entry.ast.as_ref())
            .is_none_or(|ast| reads_own_value(ast, own_cells));
        if !reads_value {
            let reached = std::mem::take(&mut self.reached);
            for id in reached.ids().filter(|&id| id != formula.id) {
                self.reached.insert(id);
            }
        }
    }

    /// Returns the readers, and those reached only through a bounding range.
    fn finish_spill_readers(
        mut self,
        spill: FormulaId,
        stops: &dyn Fn(FormulaId) -> bool,
    ) -> (SpillReaders, Vec<FormulaId>) {
        self.follow_readers_until(stops);
        let changed_count = self.reached.len();
        self.follow_covered_cells(changed_count, stops);

        let mut readers = SpillReaders {
            closes_loop: self.reached.contains(spill),
            ..SpillReaders::default()
        };
        for (position, id) in self.reached.ids().enumerate() {
            if stops(id) {
                continue;
            }
            if position < changed_count {
                readers.changed.push(id);
            } else {
                readers.waiting.push(id);
            }
        }
        (readers, self.possible)
    }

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

    /// Seeds the formulas whose loop an edit can break without changing a cell
    /// that they read.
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

    fn select_runtime_readers(&mut self, cells: CellRange) {
        let Some(runs) = self.runs else {
            return;
        };
        let (reached, possible) = (&mut self.reached, &mut self.possible);
        runs.for_each_reader(cells, &mut |reader, is_certain| {
            if is_certain {
                reached.insert(reader);
            } else {
                possible.push(reader);
            }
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
