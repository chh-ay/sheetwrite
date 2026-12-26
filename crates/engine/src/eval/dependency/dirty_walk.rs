//! Which formulas an edit affects: the walk from dirty cells, rows and
//! rectangles through the exact and range readers, the formulas Excel
//! calculates always, and the direct readers of a set of cells.

use super::*;

/// The formulas that the dirty cells of the `seeds` sheets reach, directly
/// or through other formulas, added to `affected`. Every seed feeds one id
/// worklist, so a reader that several seeds reach enters it once, and the
/// walk visits each selected formula's readers once.
pub(in crate::eval) fn collect_affected_formulas(
    sheets: &[SheetData],
    slots: &FormulaStore,
    seeds: &[SheetHandle],
    index: &DepIndex,
    affected: FormulaWork,
) -> FormulaWork {
    with_group_marks(index, |fired| {
        let mut walk = DirtyWalk {
            sheets,
            slots,
            index,
            affected,
            range_matches: Vec::new(),
            row_matches: Vec::new(),
            fired,
        };
        for &seed in seeds {
            walk.seed_sheet(seed);
        }
        walk.follow_readers(FilledCells::Ignored);
        walk.affected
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
    let formulas: Vec<FormulaId> = sheets.iter().flat_map(|data| data.formulas.ids()).collect();
    let components = circular_components(slots, index, &formulas, &formulas, None);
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
        let mut walk = DirtyWalk {
            sheets,
            slots,
            index,
            affected: FormulaWork::default(),
            range_matches: Vec::new(),
            row_matches: Vec::new(),
            fired,
        };
        for &seed in &seeds {
            walk.select_cell(seed);
        }
        walk.follow_readers(FilledCells::Ignored);
        walk.affected
    })
}

/// Every formula that reads one of `cells`, directly or through other formulas and the cells that
/// their spills fill.
pub(crate) fn all_readers(
    sheets: &[SheetData],
    slots: &FormulaStore,
    index: &DepIndex,
    cells: impl IntoIterator<Item = AbsCellKey>,
) -> FormulaWork {
    with_group_marks(index, |fired| {
        let mut walk = DirtyWalk {
            sheets,
            slots,
            index,
            affected: FormulaWork::default(),
            range_matches: Vec::new(),
            row_matches: Vec::new(),
            fired,
        };
        for cell in cells {
            walk.readers(cell);
        }
        walk.follow_readers(FilledCells::Followed);
        walk.affected
    })
}

/// Whether a walk goes on from the cells that a formula's spill fills.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FilledCells {
    Followed,
    /// Only from the formula's own cell.
    Ignored,
}

struct DirtyWalk<'a> {
    sheets: &'a [SheetData],
    slots: &'a FormulaStore,
    index: &'a DepIndex,
    affected: FormulaWork,
    range_matches: Vec<usize>,
    row_matches: Vec<usize>,
    /// Range groups whose readers are already selected.
    fired: &'a mut GroupMarks,
}

impl DirtyWalk<'_> {
    /// Selects every formula that reads a selected one, directly or through
    /// other formulas; the selected ids are the worklist.
    fn follow_readers(&mut self, filled: FilledCells) {
        let mut cursor = 0;
        while let Some(id) = self.affected.id_at(cursor) {
            cursor += 1;
            let Some(formula) = self.slots.location(id) else {
                continue;
            };
            self.readers(formula);
            if filled == FilledCells::Followed {
                self.readers_of_filled_cells(formula);
            }
        }
    }

    fn readers_of_filled_cells(&mut self, formula: AbsCellKey) {
        let sheet = self.sheets.get(formula.sheet.index());
        let Some(spill) = sheet.and_then(|data| data.spill.installed(formula.local())) else {
            return;
        };

        let columns = spill.anchor.1..=spill.col_end;
        let cells = (spill.anchor.0..=spill.row_end)
            .flat_map(|row| columns.clone().map(move |column| (row, column)));
        for cell in cells {
            self.readers(AbsCellKey::from_local(formula.sheet, cell));
        }
    }

    fn select_cell(&mut self, cell: AbsCellKey) {
        if let Some(id) = self
            .sheets
            .get(cell.sheet.index())
            .and_then(|sheet| sheet.formulas.id(cell.local()))
        {
            self.affected.insert(id);
        }
    }

    fn select_readers(&mut self, readers: &[FormulaId]) {
        for &reader in readers {
            self.affected.insert(reader);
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
    }

    fn seed_cell(&mut self, cell: AbsCellKey) {
        if let Some(id) = self
            .sheets
            .get(cell.sheet.index())
            .and_then(|sheet| sheet.formulas.id(cell.local()))
        {
            self.affected.insert(id);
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
                    self.affected.insert(id);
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

/// Formulas that read any of `cells` directly, by cell or by range. Unlike
/// [`collect_affected_formulas`], this does not follow dependents further.
pub(crate) fn direct_readers(
    index: &DepIndex,
    sheet: SheetHandle,
    cells: &[(u32, u32)],
) -> FxHashSet<FormulaId> {
    let key = |&cell: &(u32, u32)| (AbsCellKey::from_local(sheet, cell), 0);
    let keys: Vec<_> = cells.iter().map(key).collect();
    let mut readers = FxHashSet::default();
    visit_direct_readers(index, &keys, &mut |id, _| {
        readers.insert(id);
    });
    readers
}

/// Calls `visit` for each formula that reads one of `cells` directly, with the
/// number beside that cell. The readers of a range come once, for the first
/// cell in it.
pub(crate) fn visit_direct_readers(
    index: &DepIndex,
    cells: &[(AbsCellKey, u32)],
    visit: &mut dyn FnMut(FormulaId, u32),
) {
    with_group_marks(index, |fired| {
        let mut range_matches: Vec<usize> = Vec::new();
        let mut row_matches: Vec<usize> = Vec::new();
        for &(cell, number) in cells {
            let mut visit_all = |ids: &[FormulaId]| ids.iter().for_each(|&id| visit(id, number));
            visit_all(index.exact_readers(cell));
            index.collect_matching_range_groups(cell, &mut range_matches, &mut row_matches);
            // A group visits its readers the first time it fires.
            let first_fired = range_matches
                .iter()
                .filter(|&&group| fired.insert(group).is_some());
            for &group in first_fired {
                visit_all(index.group_readers(group));
            }
        }
    });
}
