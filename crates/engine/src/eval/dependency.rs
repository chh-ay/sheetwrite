//! Formula dependency indexes, affected-set growth, and the order of a pass.

use std::cell::RefCell;
use std::cmp::Ordering;

use crate::formula_slots::{FormulaBits, FormulaId, FormulaResults, FormulaStore, FormulaWork};
use crate::sheet_handle::SheetHandle;
use rustc_hash::FxHashSet;

use crate::graph::{offset_or_search, DirtyRect, DirtySeeds, FORMULA_INDEX_PAGE_ROWS};
use crate::memory::MemoryOwnerStats;
use crate::sheet::SheetData;
use crate::sorting::{key96, sort_by_key96, sort_cell_formulas_column_major, sort_cells_row_major};
use crate::types::{AbsCellKey, CellRange, FormulaEntry, ReadSet};

mod circular;
mod direct_reads;
mod dirty_walk;
mod node_states;
mod order;
mod passed;
mod spill_edges;

pub(super) use circular::circular_components;
pub(crate) use dirty_walk::always_calculated_formulas;
pub(super) use dirty_walk::collect_affected_formulas;
pub(crate) use dirty_walk::direct_readers;
pub(crate) use dirty_walk::visit_direct_readers;
use node_states::NodeStates;
pub(super) use order::order_formulas;
pub(super) use order::OrderInputs;
use passed::Passed;
pub(super) use spill_edges::ChosenReads;
pub(super) use spill_edges::Counts;
pub(super) use spill_edges::SpillEdges;

/// Queued formula changes always patch the index below this count. Above it, a
/// batch changing more than `1 / PATCH_FORMULA_DIVISOR` of the workbook's
/// formulas rebuilds instead: its removals and additions then cost about what
/// one rebuild pass does, and the queue would retain that many old read sets.
const PATCH_FORMULA_FLOOR: usize = 256;
const PATCH_FORMULA_DIVISOR: usize = 4;

/// Which formulas read each cell exactly and each range, workbook-wide.
///
/// Readers are formula ids. Exact readers are stored per source column in
/// row bands, so a topology patch rewrites only the bands it touches. Range
/// readers are one flat array, cut by an end offset per group.
///
/// Source replacements patch it through [`Self::queue_replacement`] and
/// [`Self::apply_pending`]; [`build_dep_index`] runs only for a missing index.
pub(crate) struct DepIndex {
    /// Sorted by sheet, then column.
    exact: Vec<ExactColumn>,
    /// Distinct exact source cells, for the walk-or-scan choice of large edits.
    exact_sources: usize,
    /// Sorted by range, so a group's position is its id and a patch finds a
    /// group by binary search instead of through a second range-keyed map.
    range_groups: Vec<RangeGroup>,
    /// The readers of every group, in group order.
    range_readers: Vec<FormulaId>,
    range_sheets: Vec<RangeSheetIndex>,
    /// Formulas changed since the last [`Self::apply_pending`], each with the
    /// reads the index still records for it. Those reads move out of the
    /// replaced entry, so queueing a change copies no read set.
    pending: Vec<(FormulaId, ReadSet)>,
    /// The ids in `pending`, so only the first change of a formula is kept.
    /// Its cleared words stay allocated, so each small edit does not allocate
    /// and zero one bit per formula again.
    pending_ids: FormulaBits,
    /// Per-group scratch reused by every walk over range groups.
    group_marks: RefCell<GroupMarks>,
    formulas: usize,
    dynamic_array_formulas: usize,
    /// A patch never clears this: a stale `true` only runs the depth check,
    /// while a wrong `false` would skip cycle detection.
    has_formula_dependencies: bool,
}

/// An exact edge to add or remove: a formula `reader` reads cell `source`.
#[derive(Clone, Copy)]
struct EdgeChange {
    source: AbsCellKey,
    reader: FormulaId,
    added: bool,
}

/// The exact readers of one source column.
struct ExactColumn {
    sheet: SheetHandle,
    column: u32,
    /// Sorted by band; empty bands are removed.
    bands: Vec<ExactBand>,
}

/// The exact readers of the source cells in one row band of a column.
struct ExactBand {
    band: u32,
    /// Sorted source rows, each with the end of its readers in `readers`.
    sources: Vec<(u32, u32)>,
    readers: Vec<FormulaId>,
}

impl ExactBand {
    /// Stores sorted `(row, reader)` edges with no spare capacity.
    fn from_edges(band: u32, edges: &[(u32, FormulaId)]) -> Self {
        let mut sources =
            Vec::with_capacity(edges.chunk_by(|left, right| left.0 == right.0).count());
        let mut readers = Vec::with_capacity(edges.len());
        for &(row, reader) in edges {
            readers.push(reader);
            let end = readers.len() as u32;
            match sources.last_mut() {
                Some((last, last_end)) if *last == row => *last_end = end,
                _ => sources.push((row, end)),
            }
        }
        Self {
            band,
            sources,
            readers,
        }
    }

    fn readers_at(&self, source: usize) -> &[FormulaId] {
        let start = source
            .checked_sub(1)
            .and_then(|previous| self.sources.get(previous))
            .map_or(0, |&(_, end)| end as usize);
        let end = self
            .sources
            .get(source)
            .map_or(start, |&(_, end)| end as usize);
        self.readers.get(start..end).unwrap_or_default()
    }

    fn edges(&self) -> impl Iterator<Item = (u32, &[FormulaId])> + '_ {
        (0..self.sources.len()).map(|source| (self.sources[source].0, self.readers_at(source)))
    }

    /// Drops every `reader` edge of source `row` in place.
    fn remove_edge(&mut self, row: u32, reader: FormulaId) {
        let Ok(source) = self
            .sources
            .binary_search_by_key(&row, |&(source_row, _)| source_row)
        else {
            return;
        };
        let start = source
            .checked_sub(1)
            .map_or(0, |previous| self.sources[previous].1);
        let removed = remove_reader(&mut self.readers, start, self.sources[source].1, reader);
        if removed == 0 {
            return;
        }

        for (_, end) in &mut self.sources[source..] {
            *end -= removed;
        }
        if self.sources[source].1 == start {
            self.sources.remove(source);
        }
        trim_spare(&mut self.sources);
        trim_spare(&mut self.readers);
    }

    /// Adds one `reader` edge to source `row` in place.
    fn add_edge(&mut self, row: u32, reader: FormulaId) {
        let source = match self
            .sources
            .binary_search_by_key(&row, |&(source_row, _)| source_row)
        {
            Ok(source) => source,
            Err(source) => {
                let start = source
                    .checked_sub(1)
                    .map_or(0, |previous| self.sources[previous].1);
                reserve_one(&mut self.sources);
                self.sources.insert(source, (row, start));
                source
            }
        };
        reserve_one(&mut self.readers);
        self.readers.insert(self.sources[source].1 as usize, reader);
        for (_, end) in &mut self.sources[source..] {
            *end += 1;
        }
    }
}

/// Patches of at most this many edges per band or per range batch edit the
/// flat arrays in place; larger ones rebuild what they touch once.
const IN_PLACE_EDGES: usize = 16;

/// In-place edits keep at most `len / SPARE_DIVISOR + SPARE_FLOOR` unused
/// capacity, so a band or group array never doubles for one edit.
const SPARE_DIVISOR: usize = 64;
const SPARE_FLOOR: usize = 8;

fn reserve_one<T>(items: &mut Vec<T>) {
    if items.len() == items.capacity() {
        items.reserve_exact(items.len().div_euclid(SPARE_DIVISOR) + 1);
    }
}

fn trim_spare<T>(items: &mut Vec<T>) {
    let keep = items.len() + items.len().div_euclid(SPARE_DIVISOR);
    if items.capacity() > keep + SPARE_FLOOR {
        items.shrink_to(keep);
    }
}

/// The row and the column interval list of each sheet.
fn interval_lists(sheets: &mut [RangeSheetIndex]) -> impl Iterator<Item = &mut Vec<RangeInterval>> {
    sheets
        .iter_mut()
        .flat_map(|sheet| [&mut sheet.row_intervals, &mut sheet.col_intervals])
}

/// Applies a run's edge changes to `band` in place; the removals of a run
/// sort before its additions.
fn apply_edge_changes(band: &mut ExactBand, run: &[EdgeChange]) {
    for &EdgeChange {
        source: cell,
        reader,
        added,
    } in run
    {
        if added {
            band.add_edge(cell.row, reader);
        } else {
            band.remove_edge(cell.row, reader);
        }
    }
}

/// Each exact source cell of `column` with its readers.
fn exact_column_sources(
    column: &ExactColumn,
) -> impl Iterator<Item = (AbsCellKey, &[FormulaId])> + '_ {
    column.bands.iter().flat_map(move |band| {
        band.edges()
            .map(move |(row, readers)| (AbsCellKey::new(column.sheet, row, column.column), readers))
    })
}

/// Removes every `reader` in `readers[start..end]` and returns how many.
fn remove_reader(readers: &mut Vec<FormulaId>, start: u32, end: u32, reader: FormulaId) -> u32 {
    let (from, to) = (start as usize, end as usize);
    let mut write = from;
    for read in from..to {
        if readers[read] != reader {
            readers[write] = readers[read];
            write += 1;
        }
    }
    readers.drain(write..to);
    (to - write) as u32
}

struct RangeGroup {
    range: CellRange,
    /// The end of this group's readers in [`DepIndex::range_readers`].
    end: u32,
}

#[cfg(test)]
thread_local! {
    /// The edges of the order walk and the intervals of the dirty walk that were
    /// looked at, so tests can limit them.
    static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What [`DepIndex::collect_matching_range_groups`] finds, and what it keeps
/// from cell to cell.
#[derive(Default)]
struct RangeMatches {
    groups: Vec<usize>,
    row_matches: Vec<usize>,
    /// For each sheet, the column and row intervals of fired groups, counted
    /// from the last interval down, as the scans run.
    passed: Vec<(Passed, Passed)>,
}

/// How a rebuild of the range groups moved them: each old group's new id,
/// or `None` when it lost every reader, and the ids of the new groups.
struct RangeRegroup {
    remap: Vec<Option<usize>>,
    added_ids: Vec<usize>,
}

impl DepIndex {
    /// The groups whose ranges contain `cell`, in `matches`, in column index
    /// order (start, end and group, descending). Both axes are stabbed a step
    /// at a time and the scan that ends first gives the candidates: ranges
    /// that share their columns, as a SUM across each row does, would make a
    /// column scan visit every range for every cell. Groups in `fired` are left
    /// out.
    fn collect_matching_range_groups(
        &self,
        cell: AbsCellKey,
        fired: &GroupMarks,
        found: &mut RangeMatches,
    ) {
        let RangeMatches {
            groups: matches,
            row_matches,
            passed,
        } = found;
        matches.clear();
        row_matches.clear();

        let Some(sheet) = self.range_sheets.get(cell.sheet.index()) else {
            return;
        };

        if passed.is_empty() {
            passed.resize_with(self.range_sheets.len(), Default::default);
        }
        let (passed_columns, passed_rows) = &mut passed[cell.sheet.index()];
        let mut columns = IntervalStab::new(&sheet.col_intervals, cell.column);
        let mut rows = IntervalStab::new(&sheet.row_intervals, cell.row);
        let row_scan_ended = loop {
            match columns.step(fired, passed_columns) {
                Stab::Done => break false,
                Stab::Match(group) => matches.push(group),
                Stab::Miss => {}
            }
            match rows.step(fired, passed_rows) {
                Stab::Done => break true,
                Stab::Match(group) => row_matches.push(group),
                Stab::Miss => {}
            }
        };
        let contains = |group: &usize| {
            self.range_groups
                .get(*group)
                .is_some_and(|stored| stored.range.contains(cell))
        };
        if !row_scan_ended {
            matches.retain(contains);
            return;
        }

        matches.clear();
        // Back into column index order: each match's position among the
        // column intervals, sorted, then read back as groups.
        for &group in row_matches.iter().filter(|group| contains(group)) {
            let Some(stored) = self.range_groups.get(group) else {
                continue;
            };
            let key = RangeInterval::new(stored.range.col_start, stored.range.col_end, group);
            if let Ok(position) = sheet
                .col_intervals
                .binary_search_by(|interval| interval_order(interval, &key))
            {
                matches.push(position);
            }
        }
        matches.sort_unstable();
        matches.reverse();
        for slot in matches.iter_mut() {
            if let Some(interval) = sheet.col_intervals.get(*slot) {
                *slot = interval.group;
            }
        }
    }

    /// The id of the group for `range` and the number of groups, when more
    /// than one formula reads the range.
    pub(crate) fn shared_range_group(&self, range: CellRange) -> Option<(usize, usize)> {
        let group = self.find_range_group(range).ok()?;
        (self.group_readers(group).len() > 1).then_some((group, self.range_groups.len()))
    }

    fn find_range_group(&self, range: CellRange) -> Result<usize, usize> {
        self.range_groups
            .binary_search_by(|group| group.range.cmp(&range))
    }

    fn exact_readers(&self, cell: AbsCellKey) -> &[FormulaId] {
        let Ok(column) = self
            .exact
            .binary_search_by_key(&(cell.sheet, cell.column), |column| {
                (column.sheet, column.column)
            })
        else {
            return &[];
        };
        let bands = &self.exact[column].bands;
        let band_index = cell.row.div_euclid(FORMULA_INDEX_PAGE_ROWS);
        let Some(first) = bands.first() else {
            return &[];
        };
        let Some(band) = offset_or_search(
            bands,
            band_index,
            band_index.wrapping_sub(first.band),
            |stored| stored.band,
        )
        .and_then(|position| bands.get(position)) else {
            return &[];
        };
        offset_or_search(
            &band.sources,
            cell.row,
            cell.row % FORMULA_INDEX_PAGE_ROWS,
            |&(row, _)| row,
        )
        .map_or(&[], |source| band.readers_at(source))
    }

    fn exact_sources_of(
        &self,
        sheet: SheetHandle,
    ) -> impl Iterator<Item = (AbsCellKey, &[FormulaId])> + '_ {
        let first = self.exact.partition_point(|column| column.sheet < sheet);
        self.exact[first..]
            .iter()
            .take_while(move |column| column.sheet == sheet)
            .flat_map(exact_column_sources)
    }

    fn group_readers(&self, group: usize) -> &[FormulaId] {
        let start = group
            .checked_sub(1)
            .and_then(|previous| self.range_groups.get(previous))
            .map_or(0, |previous_group| previous_group.end as usize);
        let end = self
            .range_groups
            .get(group)
            .map_or(start, |stored| stored.end as usize);
        self.range_readers.get(start..end).unwrap_or_default()
    }

    pub(crate) fn memory_stats(&self) -> (MemoryOwnerStats, MemoryOwnerStats) {
        let mut nodes = MemoryOwnerStats::default();
        let mut edges = MemoryOwnerStats::default();
        nodes.add_vec::<ExactColumn>(self.exact.len(), self.exact.capacity());
        for column in &self.exact {
            nodes.add_vec::<ExactBand>(column.bands.len(), column.bands.capacity());
            for band in &column.bands {
                nodes.add_vec::<(u32, u32)>(band.sources.len(), band.sources.capacity());
                edges.add_vec::<FormulaId>(band.readers.len(), band.readers.capacity());
            }
        }

        nodes.add_vec::<RangeGroup>(self.range_groups.len(), self.range_groups.capacity());
        edges.add_vec::<FormulaId>(self.range_readers.len(), self.range_readers.capacity());
        nodes.add_vec::<RangeSheetIndex>(self.range_sheets.len(), self.range_sheets.capacity());
        for sheet in &self.range_sheets {
            nodes.add_vec::<RangeInterval>(
                sheet.row_intervals.len(),
                sheet.row_intervals.capacity(),
            );
            nodes.add_vec::<RangeInterval>(
                sheet.col_intervals.len(),
                sheet.col_intervals.capacity(),
            );
        }
        nodes.add_vec::<(FormulaId, ReadSet)>(self.pending.len(), self.pending.capacity());
        self.pending_ids.add_memory_stats(&mut nodes);
        if let Ok(marks) = self.group_marks.try_borrow() {
            marks.add_memory_stats(&mut nodes);
        }
        for (_, reads) in &self.pending {
            edges.add_vec::<AbsCellKey>(reads.cells.len(), reads.cells.capacity());
            edges.add_vec::<CellRange>(reads.ranges.len(), reads.ranges.capacity());
        }
        (nodes, edges)
    }

    /// Whether any formula reads another formula through its static reads.
    pub(super) const fn has_formula_dependencies(&self) -> bool {
        self.has_formula_dependencies
    }

    pub(super) const fn has_dynamic_arrays(&self) -> bool {
        self.dynamic_array_formulas > 0
    }

    /// Queues the replacement of `formula`'s `previous` entry by `next`, the
    /// entry now stored. Only the first change since the last
    /// [`Self::apply_pending`] keeps `previous`'s reads, because only those are
    /// in the index; the formula and array counts move with every change.
    pub(crate) fn queue_replacement(
        &mut self,
        formula: FormulaId,
        previous: Option<FormulaEntry>,
        next: Option<&FormulaEntry>,
    ) {
        if let Some(removed) = &previous {
            self.formulas -= 1;
            self.dynamic_array_formulas -= usize::from(removed.produces_array());
        }
        if let Some(added) = next {
            self.formulas += 1;
            self.dynamic_array_formulas += usize::from(added.produces_array());
        }

        if self.pending_ids.insert(formula) {
            self.pending.push((
                formula,
                previous.map(|entry| entry.reads).unwrap_or_default(),
            ));
        }
    }

    /// Whether the queue covers enough formulas that a rebuild beats a patch.
    pub(crate) fn needs_rebuild(&self) -> bool {
        self.pending.len()
            > PATCH_FORMULA_FLOOR.max(self.formulas.div_euclid(PATCH_FORMULA_DIVISOR))
    }

    /// Moves the queued formulas' edges from their old reads to the reads of
    /// their current entries.
    ///
    /// Each touched band and the range readers are rewritten once per batch,
    /// however many of their readers changed. All removals of a band apply
    /// before its additions, so a read kept across the change is removed and
    /// re-added without diffing old reads against new ones.
    pub(crate) fn apply_pending(&mut self, sheets: &[SheetData], slots: &FormulaStore) {
        if self.pending.is_empty() {
            return;
        }

        let pending = std::mem::take(&mut self.pending);
        if self.range_sheets.len() < sheets.len() {
            self.range_sheets
                .resize_with(sheets.len(), RangeSheetIndex::default);
        }

        let mut exact_changes = Vec::new();
        let mut range_removals = Vec::new();
        let mut range_additions = Vec::new();
        for (formula, reads) in &pending {
            self.pending_ids.remove(*formula);
            exact_changes.extend(reads.cells.iter().map(|&cell| EdgeChange {
                source: cell,
                reader: *formula,
                added: false,
            }));
            range_removals.extend(reads.ranges.iter().map(|&range| (range, *formula)));

            let Some(entry) = slots.get(*formula) else {
                continue;
            };
            self.has_formula_dependencies = self.has_formula_dependencies
                || !entry.reads.ranges.is_empty()
                || slots
                    .location(*formula)
                    .is_some_and(|key| !self.exact_readers(key).is_empty())
                || entry
                    .reads
                    .cells
                    .iter()
                    .any(|&cell| formula_exists(sheets, cell));
            exact_changes.extend(entry.reads.cells.iter().map(|&cell| EdgeChange {
                source: cell,
                reader: *formula,
                added: true,
            }));
            range_additions.extend(entry.reads.ranges.iter().map(|&range| (range, *formula)));
        }

        self.patch_exact(&mut exact_changes);
        self.patch_ranges(&mut range_removals, &mut range_additions);
    }

    /// Rewrites each band touched by `changes` once.
    fn patch_exact(&mut self, changes: &mut [EdgeChange]) {
        // (sheet, col, row, added, reader) order: by the last two, then
        // stably by the cell.
        sort_by_key96(changes, |change| {
            u128::from(change.added) << 32 | u128::from(change.reader.raw())
        });
        sort_by_key96(changes, |change| {
            let (sheet, column, row) = column_major(change.source);
            key96(sheet.raw(), column, row)
        });
        let mut edges = Vec::new();
        for run in changes.chunk_by(|left, right| {
            (
                left.source.sheet,
                left.source.column,
                left.source.row.div_euclid(FORMULA_INDEX_PAGE_ROWS),
            ) == (
                right.source.sheet,
                right.source.column,
                right.source.row.div_euclid(FORMULA_INDEX_PAGE_ROWS),
            )
        }) {
            self.patch_exact_band(run, &mut edges);
        }
    }

    /// Rewrites the band of one run of `changes`, all in one sheet column and
    /// band, through `edges`, the caller's scratch buffer.
    fn patch_exact_band(&mut self, run: &[EdgeChange], edges: &mut Vec<(u32, FormulaId)>) {
        let first = run[0].source;
        let band = first.row.div_euclid(FORMULA_INDEX_PAGE_ROWS);
        let column = match self
            .exact
            .binary_search_by_key(&(first.sheet, first.column), |column| {
                (column.sheet, column.column)
            }) {
            Ok(column) => column,
            Err(column) => {
                self.exact.insert(
                    column,
                    ExactColumn {
                        sheet: first.sheet,
                        column: first.column,
                        bands: Vec::new(),
                    },
                );
                column
            }
        };
        let bands = &mut self.exact[column].bands;
        let search = bands.binary_search_by_key(&band, |stored| stored.band);
        if let (Ok(position), true) = (search, run.len() <= IN_PLACE_EDGES) {
            let stored = &mut bands[position];
            self.exact_sources -= stored.sources.len();
            apply_edge_changes(stored, run);
            self.exact_sources += stored.sources.len();
            if stored.readers.is_empty() {
                bands.remove(position);
            }
            if bands.is_empty() {
                self.exact.remove(column);
            }
            return;
        }

        // The run is sorted by row, then removals before additions, then
        // reader: search in that order.
        let removed = |row: u32, reader: FormulaId| {
            run.binary_search_by(|change| {
                (change.source.row, change.added, change.reader).cmp(&(row, false, reader))
            })
            .is_ok()
        };
        edges.clear();
        if let Ok(position) = search {
            for (row, readers) in bands[position].edges() {
                edges.extend(
                    readers
                        .iter()
                        .filter(|&&reader| !removed(row, reader))
                        .map(|&reader| (row, reader)),
                );
            }
            self.exact_sources -= bands[position].sources.len();
        }
        edges.extend(
            run.iter()
                .filter(|change| change.added)
                .map(|change| (change.source.row, change.reader)),
        );
        edges.sort_unstable();

        match (search, edges.is_empty()) {
            (Ok(position), true) => {
                bands.remove(position);
            }
            (Ok(position), false) => bands[position] = ExactBand::from_edges(band, edges),
            (Err(_), true) => {}
            (Err(position), false) => {
                bands.insert(position, ExactBand::from_edges(band, edges));
            }
        }
        let (Ok(position) | Err(position)) = search;
        if let Some(stored) = bands.get(position).filter(|stored| stored.band == band) {
            self.exact_sources += stored.sources.len();
        }
        if bands.is_empty() {
            self.exact.remove(column);
        }
    }

    /// Rewrites the range readers once for a batch: drops removed edges, adds
    /// new ones, adds groups for new ranges and drops groups left without
    /// readers. Group ids are positions, so the interval lists are renumbered
    /// in the same pass: O(range edges + groups + intervals + k log k) for k
    /// new groups.
    fn patch_ranges(
        &mut self,
        removals: &mut [(CellRange, FormulaId)],
        additions: &mut [(CellRange, FormulaId)],
    ) {
        if removals.is_empty() && additions.is_empty() {
            return;
        }
        removals.sort_unstable();
        additions.sort_unstable();
        if removals.len() + additions.len() <= IN_PLACE_EDGES {
            self.patch_ranges_in_place(removals, additions);
            return;
        }
        let regroup = self.rebuild_range_groups(removals, additions);
        if regroup.added_ids.is_empty() && regroup.remap.iter().all(Option::is_some) {
            return;
        }
        self.renumber_intervals(&regroup.remap);
        self.insert_intervals(&regroup.added_ids);
        for sheet in &mut self.range_sheets {
            accumulate_max_end(&mut sheet.row_intervals);
            accumulate_max_end(&mut sheet.col_intervals);
        }
    }

    /// Applies a short batch of range edges one by one.
    fn patch_ranges_in_place(
        &mut self,
        removals: &[(CellRange, FormulaId)],
        additions: &[(CellRange, FormulaId)],
    ) {
        let mut regrouped = false;
        for &(range, reader) in removals {
            regrouped |= self.remove_range_reader(range, reader);
        }
        for &(range, reader) in additions {
            regrouped |= self.add_range_reader(range, reader);
        }
        if regrouped {
            for sheet in &mut self.range_sheets {
                accumulate_max_end(&mut sheet.row_intervals);
                accumulate_max_end(&mut sheet.col_intervals);
            }
        }
        trim_spare(&mut self.range_groups);
        trim_spare(&mut self.range_readers);
    }

    /// Rebuilds the range groups and their readers with the sorted batch
    /// applied, in one merge of the old groups with the batch's runs.
    fn rebuild_range_groups(
        &mut self,
        removals: &[(CellRange, FormulaId)],
        additions: &[(CellRange, FormulaId)],
    ) -> RangeRegroup {
        let previous = std::mem::take(&mut self.range_groups);
        let previous_readers = std::mem::take(&mut self.range_readers);
        let mut groups = Vec::with_capacity(previous.len() + additions.len());
        let mut readers = Vec::with_capacity(previous_readers.len() + additions.len());
        let mut remap = Vec::with_capacity(previous.len());
        let mut added_ids = Vec::new();
        let mut removed = removals
            .chunk_by(|left, right| left.0 == right.0)
            .peekable();
        let mut added = additions
            .chunk_by(|left, right| left.0 == right.0)
            .peekable();
        let mut push_added = |run: &[(CellRange, FormulaId)],
                              groups: &mut Vec<RangeGroup>,
                              readers: &mut Vec<FormulaId>| {
            added_ids.push(groups.len());
            readers.extend(run.iter().map(|&(_, reader)| reader));
            groups.push(RangeGroup {
                range: run[0].0,
                end: readers.len() as u32,
            });
        };
        let mut start = 0;
        for group in &previous {
            while let Some(run) = added.next_if(|run| run[0].0 < group.range) {
                push_added(run, &mut groups, &mut readers);
            }
            while removed.next_if(|run| run[0].0 < group.range).is_some() {}
            let removed_run = removed
                .next_if(|run| run[0].0 == group.range)
                .unwrap_or_default();
            let added_run = added
                .next_if(|run| run[0].0 == group.range)
                .unwrap_or_default();

            let end = group.end as usize;
            let kept = readers.len();
            readers.extend(
                previous_readers[start..end]
                    .iter()
                    .filter(|reader| !run_removes(removed_run, reader)),
            );
            readers.extend(added_run.iter().map(|&(_, reader)| reader));
            start = end;
            if readers.len() == kept {
                remap.push(None);
            } else {
                remap.push(Some(groups.len()));
                groups.push(RangeGroup {
                    range: group.range,
                    end: readers.len() as u32,
                });
            }
        }
        for run in added {
            push_added(run, &mut groups, &mut readers);
        }
        groups.shrink_to_fit();
        readers.shrink_to_fit();
        self.range_groups = groups;
        self.range_readers = readers;
        RangeRegroup { remap, added_ids }
    }

    /// Moves each interval to its group's new id, dropping those of removed
    /// groups. Remapping is monotonic, so retained intervals stay sorted.
    fn renumber_intervals(&mut self, remap: &[Option<usize>]) {
        for intervals in interval_lists(&mut self.range_sheets) {
            intervals.retain_mut(|interval| match remap[interval.group] {
                Some(group) => {
                    interval.group = group;
                    true
                }
                None => false,
            });
        }
    }

    /// Merges the row and column intervals of the new groups `added_ids`,
    /// which are in sheet order, into each sheet's interval lists.
    fn insert_intervals(&mut self, added_ids: &[usize]) {
        let groups = &self.range_groups;
        for ids in added_ids
            .chunk_by(|&left, &right| groups[left].range.sheet == groups[right].range.sheet)
        {
            let Some(sheet) = self
                .range_sheets
                .get_mut(groups[ids[0]].range.sheet.index())
            else {
                continue;
            };

            let (rows, columns) = ids
                .iter()
                .map(|&group| {
                    let range = groups[group].range;
                    (
                        RangeInterval::new(range.row_start, range.row_end, group),
                        RangeInterval::new(range.col_start, range.col_end, group),
                    )
                })
                .unzip();
            merge_intervals(&mut sheet.row_intervals, rows);
            merge_intervals(&mut sheet.col_intervals, columns);
        }
    }

    /// Drops every `reader` edge of `range` in place, and the group when it
    /// loses its last reader. Returns whether a group was dropped.
    fn remove_range_reader(&mut self, range: CellRange, reader: FormulaId) -> bool {
        let Ok(group) = self.find_range_group(range) else {
            return false;
        };
        let start = group
            .checked_sub(1)
            .map_or(0, |previous| self.range_groups[previous].end);
        let removed = remove_reader(
            &mut self.range_readers,
            start,
            self.range_groups[group].end,
            reader,
        );
        if removed == 0 {
            return false;
        }

        for later in &mut self.range_groups[group..] {
            later.end -= removed;
        }
        if self.range_groups[group].end != start {
            return false;
        }

        // Group ids are positions: drop this group's intervals and renumber
        // the later ones, which keeps every interval list sorted.
        self.range_groups.remove(group);
        for intervals in interval_lists(&mut self.range_sheets) {
            intervals.retain_mut(|interval| {
                let kept = interval.group != group;
                interval.group -= usize::from(interval.group > group);
                kept
            });
        }
        true
    }

    /// Adds one `reader` edge to `range` in place, with a new group when no
    /// group covers the range. Returns whether a group was added.
    fn add_range_reader(&mut self, range: CellRange, reader: FormulaId) -> bool {
        let group = match self.find_range_group(range) {
            Ok(group) => {
                reserve_one(&mut self.range_readers);
                self.range_readers
                    .insert(self.range_groups[group].end as usize, reader);
                for later in &mut self.range_groups[group..] {
                    later.end += 1;
                }
                return false;
            }
            Err(group) => group,
        };

        let start = group
            .checked_sub(1)
            .map_or(0, |previous| self.range_groups[previous].end);
        reserve_one(&mut self.range_readers);
        self.range_readers.insert(start as usize, reader);
        reserve_one(&mut self.range_groups);
        self.range_groups.insert(
            group,
            RangeGroup {
                range,
                end: start + 1,
            },
        );
        for later in &mut self.range_groups[group + 1..] {
            later.end += 1;
        }

        let later = interval_lists(&mut self.range_sheets)
            .flat_map(|intervals| intervals.iter_mut())
            .filter(|interval| interval.group >= group);
        for interval in later {
            interval.group += 1;
        }
        if let Some(sheet) = self.range_sheets.get_mut(range.sheet.index()) {
            reserve_one(&mut sheet.row_intervals);
            reserve_one(&mut sheet.col_intervals);
            merge_intervals(
                &mut sheet.row_intervals,
                vec![RangeInterval::new(range.row_start, range.row_end, group)],
            );
            merge_intervals(
                &mut sheet.col_intervals,
                vec![RangeInterval::new(range.col_start, range.col_end, group)],
            );
        }
        true
    }

    /// Whether rewriting one formula entry leaves every field
    /// [`build_dep_index`] reads unchanged.
    ///
    /// When this holds, the index still describes the rewritten formula, so
    /// source replacement queues no patch for it. The formula cell itself is
    /// still marked dirty, so it is always re-evaluated.
    ///
    /// An entry with a parse error carries no reads and no AST,
    /// so both sides must be error-free for the comparison to be meaningful; a
    /// cell that gains its first formula changes the formula-cell set, so the
    /// caller only compares entries when one already existed.
    pub(crate) fn dependency_graph_unchanged(previous: &FormulaEntry, next: &FormulaEntry) -> bool {
        previous.source_error().is_none()
            && next.source_error().is_none()
            && previous.reads.cells == next.reads.cells
            && previous.reads.ranges == next.reads.ranges
            && previous.produces_array() == next.produces_array()
    }
}

#[derive(Default)]
struct RangeSheetIndex {
    row_intervals: Vec<RangeInterval>,
    col_intervals: Vec<RangeInterval>,
}

impl RangeSheetIndex {
    fn finish(&mut self) {
        prepare_interval_index(&mut self.row_intervals);
        prepare_interval_index(&mut self.col_intervals);
    }
}

#[derive(Clone, Copy)]
struct RangeInterval {
    start: u32,
    end: u32,
    group: usize,
    max_end: u32,
}

impl RangeInterval {
    const fn new(start: u32, end: u32, group: usize) -> Self {
        Self {
            start,
            end,
            group,
            max_end: end,
        }
    }
}

/// Builds the whole-workbook dependency index.
///
/// The fields this function reads from each formula entry -- the read cells,
/// the read ranges and whether the AST produces an array -- are also compared
/// by [`DepIndex::dependency_graph_unchanged`], which lets a formula rewrite
/// skip the patch when none of them changed, and are what
/// [`DepIndex::apply_pending`] and [`DepIndex::queue_replacement`] patch. A new
/// dependency-relevant field must be added to all three, or a replacement that
/// changes it will leave the index stale.
pub(crate) fn build_dep_index(sheets: &[SheetData], slots: &FormulaStore) -> DepIndex {
    let mut exact_edges: Vec<(AbsCellKey, FormulaId)> = Vec::new();
    let mut range_edges: Vec<(CellRange, FormulaId)> = Vec::new();
    let mut formulas = 0;
    let mut dynamic_array_formulas = 0;
    let mut has_formula_dependencies = false;

    for sheet in sheets {
        for id in sheet.formulas.ids() {
            let Some(entry) = slots.get(id) else {
                continue;
            };
            formulas += 1;
            dynamic_array_formulas += usize::from(entry.produces_array());
            exact_edges.extend(entry.reads.cells.iter().map(|&cell| (cell, id)));
            range_edges.extend(entry.reads.ranges.iter().map(|&range| (range, id)));
            has_formula_dependencies = has_formula_dependencies
                || !entry.reads.ranges.is_empty()
                || entry
                    .reads
                    .cells
                    .iter()
                    .any(|&cell| formula_exists(sheets, cell));
        }
    }

    sort_cell_formulas_column_major(&mut exact_edges);
    let exact = exact_columns(&exact_edges);
    let exact_sources = exact
        .iter()
        .flat_map(|column| &column.bands)
        .map(|band| band.sources.len())
        .sum();
    // The bands hold what they need; free the edges before the range index grows.
    _ = std::mem::take(&mut exact_edges);

    range_edges.sort_unstable();
    let range_groups = range_groups(&range_edges);
    let range_readers: Vec<FormulaId> = range_edges.iter().map(|&(_, reader)| reader).collect();
    _ = std::mem::take(&mut range_edges);
    let range_sheets = range_sheet_indexes(&range_groups, sheets.len());

    DepIndex {
        exact,
        exact_sources,
        range_groups,
        range_readers,
        range_sheets,
        pending: Vec::new(),
        pending_ids: FormulaBits::default(),
        group_marks: RefCell::default(),
        formulas,
        dynamic_array_formulas,
        has_formula_dependencies,
    }
}

/// The exact index of `edges`, sorted column-major: one column per source
/// column, one band per run of `FORMULA_INDEX_PAGE_ROWS` rows.
fn exact_columns(edges: &[(AbsCellKey, FormulaId)]) -> Vec<ExactColumn> {
    let mut exact = Vec::new();
    let mut band_edges = Vec::new();
    for column in edges
        .chunk_by(|left, right| (left.0.sheet, left.0.column) == (right.0.sheet, right.0.column))
    {
        let bands = column
            .chunk_by(|left, right| {
                left.0.row.div_euclid(FORMULA_INDEX_PAGE_ROWS)
                    == right.0.row.div_euclid(FORMULA_INDEX_PAGE_ROWS)
            })
            .map(|run| {
                band_edges.clear();
                band_edges.extend(run.iter().map(|&(cell, reader)| (cell.row, reader)));
                ExactBand::from_edges(
                    run[0].0.row.div_euclid(FORMULA_INDEX_PAGE_ROWS),
                    &band_edges,
                )
            })
            .collect();
        exact.push(ExactColumn {
            sheet: column[0].0.sheet,
            column: column[0].0.column,
            bands,
        });
    }
    exact
}

/// One group per distinct range of the sorted `edges`, each ending where its
/// readers end in the reader list.
fn range_groups(edges: &[(CellRange, FormulaId)]) -> Vec<RangeGroup> {
    let mut groups = Vec::with_capacity(edges.chunk_by(|left, right| left.0 == right.0).count());
    let mut end = 0;
    for run in edges.chunk_by(|left, right| left.0 == right.0) {
        end += run.len() as u32;
        groups.push(RangeGroup {
            range: run[0].0,
            end,
        });
    }
    groups
}

/// Each sheet's row and column interval lists over `groups`.
fn range_sheet_indexes(groups: &[RangeGroup], sheet_count: usize) -> Vec<RangeSheetIndex> {
    let mut sheets: Vec<RangeSheetIndex> = (0..sheet_count)
        .map(|_| RangeSheetIndex::default())
        .collect();
    for (group, RangeGroup { range, .. }) in groups.iter().enumerate() {
        if let Some(sheet) = sheets.get_mut(range.sheet.index()) {
            sheet
                .row_intervals
                .push(RangeInterval::new(range.row_start, range.row_end, group));
            sheet
                .col_intervals
                .push(RangeInterval::new(range.col_start, range.col_end, group));
        }
    }
    for sheet in &mut sheets {
        sheet.finish();
    }
    sheets
}

fn prepare_interval_index(intervals: &mut [RangeInterval]) {
    intervals.sort_unstable_by(interval_order);
    accumulate_max_end(intervals);
}

fn interval_order(left: &RangeInterval, right: &RangeInterval) -> Ordering {
    (left.start, left.end, left.group).cmp(&(right.start, right.end, right.group))
}

fn accumulate_max_end(intervals: &mut [RangeInterval]) {
    let mut max_end = 0;
    for interval in intervals {
        max_end = max_end.max(interval.end);
        interval.max_end = max_end;
    }
}

/// Inserts `added` into the sorted `intervals` by merging from the back, so
/// the vector grows in place and the existing intervals are never copied to
/// scratch space. `max_end` is left for [`accumulate_max_end`].
fn merge_intervals(intervals: &mut Vec<RangeInterval>, mut added: Vec<RangeInterval>) {
    let Some(&filler) = added.first() else {
        return;
    };

    added.sort_unstable_by(interval_order);
    let mut kept = intervals.len();
    intervals.resize(kept + added.len(), filler);
    for write in (0..intervals.len()).rev() {
        let Some(&next) = added.last() else {
            break;
        };

        if kept > 0 && interval_order(&intervals[kept - 1], &next).is_gt() {
            kept -= 1;
            intervals[write] = intervals[kept];
        } else {
            intervals[write] = next;
            added.pop();
        }
    }
}

/// Whether the sorted `(target, reader)` run lists `reader`.
fn run_removes<T>(run: &[(T, FormulaId)], reader: &FormulaId) -> bool {
    run.binary_search_by(|(_, removed)| removed.cmp(reader))
        .is_ok()
}

/// One stabbing query of a sorted interval index, run a step at a time.
struct IntervalStab<'a> {
    intervals: &'a [RangeInterval],
    point: u32,
    cursor: usize,
}

/// So many fired groups are looked at again for each cell before a walk keeps
/// jumps over them, so a small edit sets up none.
const FIRED_WITHOUT_JUMPS: usize = 64;

/// What one step of an [`IntervalStab`] found.
enum Stab {
    Match(usize),
    Miss,
    Done,
}

impl<'a> IntervalStab<'a> {
    fn new(intervals: &'a [RangeInterval], point: u32) -> Self {
        let cursor = intervals.partition_point(|interval| interval.start <= point);
        Self {
            intervals,
            point,
            cursor,
        }
    }

    /// Looks at the next interval, by descending start, that starts at or
    /// before the point and whose group isn't in `fired`. The scan is done once
    /// no earlier interval reaches it.
    fn step(&mut self, fired: &GroupMarks, passed: &mut Passed) -> Stab {
        loop {
            #[cfg(test)]
            STEPS.with(|count| count.set(count.get() + 1));
            // `passed` counts from the last interval down.
            let from_last = passed.first_from(self.intervals.len() - self.cursor);
            let Some(next) = self.intervals.len().checked_sub(from_last + 1) else {
                return Stab::Done;
            };
            let interval = &self.intervals[next];
            if interval.max_end < self.point {
                return Stab::Done;
            }

            self.cursor = next;
            let is_fired = fired.position(interval.group).is_some();
            if !is_fired && interval.end >= self.point {
                return Stab::Match(interval.group);
            }
            if !is_fired {
                return Stab::Miss;
            }
            if fired.members.len() >= FIRED_WITHOUT_JUMPS {
                passed.pass(from_last, self.intervals.len());
            }
        }
    }
}

/// A set of range-group ids that never needs clearing: `slots` maps a group
/// to its position in `members`, and that entry is valid only while `members`
/// holds the group there. A walk keeps per-group state in a vector parallel to
/// `members`, so it touches only the groups it reaches. Kept in the index, it
/// retains one `u32` per group instead of allocating group-sized arrays for
/// every pass.
#[derive(Default)]
struct GroupMarks {
    slots: Vec<u32>,
    members: Vec<u32>,
}

impl GroupMarks {
    fn reset(&mut self, groups: usize) {
        self.members.clear();
        self.slots.resize(groups, 0);
        if self.slots.capacity() > groups.saturating_mul(2) {
            self.slots.shrink_to_fit();
        }
    }

    fn position(&self, group: usize) -> Option<usize> {
        let slot = *self.slots.get(group)? as usize;
        (self.members.get(slot) == Some(&(group as u32))).then_some(slot)
    }

    /// Adds `group` and returns its position, or `None` when it is present.
    fn insert(&mut self, group: usize) -> Option<usize> {
        if self.position(group).is_some() {
            return None;
        }
        let slot = self.members.len();
        *self.slots.get_mut(group)? = slot as u32;
        self.members.push(group as u32);
        Some(slot)
    }

    const fn add_memory_stats(&self, stats: &mut MemoryOwnerStats) {
        stats.add_vec::<u32>(self.slots.len(), self.slots.capacity());
        stats.add_vec::<u32>(self.members.len(), self.members.capacity());
    }
}

/// A walk that reached at most this many groups keeps its cleared member list.
const RETAINED_GROUP_MEMBERS: usize = 64;

/// Runs `walk` with the index's group marks, reset for its groups. A nested
/// use gets its own marks instead of failing.
fn with_group_marks<R>(index: &DepIndex, walk: impl FnOnce(&mut GroupMarks) -> R) -> R {
    let mut retained = index.group_marks.try_borrow_mut().ok();
    let mut nested = GroupMarks::default();
    let marks = match retained.as_deref_mut() {
        Some(marks) => marks,
        None => &mut nested,
    };
    marks.reset(index.range_groups.len());
    let result = walk(marks);

    // Group state belongs to one walk; a wide walk must not pin its members.
    marks.members.clear();
    if marks.members.capacity() > RETAINED_GROUP_MEMBERS {
        marks.members = Vec::new();
    }
    result
}

fn formula_exists(sheets: &[SheetData], key: AbsCellKey) -> bool {
    sheets
        .get(key.sheet.index())
        .is_some_and(|sheet| sheet.formulas.contains(key.local()))
}

/// A node of the dependency graph. A range read is one node shared by all of
/// its readers instead of an edge from every reader to every formula inside it,
/// so the graph grows with formulas plus distinct ranges, not with readers times
/// range members.
///
/// A formula node is its position in the walk's column-major formula list; a
/// range node is its group id. Both index plain state vectors.
#[derive(Clone, Copy, Eq, PartialEq)]
enum DependencyNode {
    Formula(usize),
    Range(usize),
}

/// The walked formulas in column-major order with their ids, so a range finds
/// its members by binary search and a formula address finds its node.
struct WalkFormulas(Vec<(AbsCellKey, FormulaId)>);

impl WalkFormulas {
    fn new(mut formulas: Vec<(AbsCellKey, FormulaId)>) -> Self {
        sort_cell_formulas_column_major(&mut formulas);
        Self(formulas)
    }

    const fn len(&self) -> usize {
        self.0.len()
    }

    fn node(&self, key: AbsCellKey) -> Option<usize> {
        self.0
            .binary_search_by_key(&column_major(key), |&(node_key, _)| column_major(node_key))
            .ok()
    }

    /// Where the formulas of `range` start.
    fn start_of(&self, range: CellRange) -> usize {
        let first = (range.sheet, range.col_start, range.row_start);
        self.0
            .partition_point(|&(key, _)| column_major(key) < first)
    }

    /// The first formula of `range` at `next` or later.
    fn next_in(&self, range: CellRange, next: usize) -> Option<usize> {
        self.next_member(range, next.max(self.start_of(range)))
    }

    /// [`Self::next_in`] for a `next` at the start of `range` or later.
    ///
    /// Members are contiguous per column, so rows outside the range and the
    /// rest of a column are skipped by binary search rather than scanned.
    fn next_member(&self, range: CellRange, next: usize) -> Option<usize> {
        self.next_member_from(range, next, |position| position)
    }

    /// [`Self::next_member`] without the members that `jump` leads past.
    #[inline]
    fn next_member_from(
        &self,
        range: CellRange,
        first: usize,
        mut jump: impl FnMut(usize) -> usize,
    ) -> Option<usize> {
        let members = &self.0;
        let mut next = jump(first);

        while let Some(&(key, _)) = members.get(next) {
            let past_range = key.column > range.col_end;
            if key.sheet != range.sheet || past_range {
                return None;
            }
            if key.row < range.row_start {
                let range_start = (key.sheet, key.column, range.row_start);
                next +=
                    members[next..].partition_point(|&(cell, _)| column_major(cell) < range_start);
                next = jump(next);
            } else if key.row > range.row_end {
                let key_column = (key.sheet, key.column);
                next += members[next..]
                    .partition_point(|&(cell, _)| (cell.sheet, cell.column) <= key_column);
                next = jump(next);
            } else {
                return Some(next);
            }
        }
        None
    }
}

impl std::ops::Index<usize> for WalkFormulas {
    type Output = (AbsCellKey, FormulaId);

    fn index(&self, node: usize) -> &Self::Output {
        &self.0[node]
    }
}

/// The outgoing edges of one graph node, read from the formula entry in place.
struct EdgeCursor<'a> {
    node: DependencyNode,
    /// The formula's direct reads; empty for a range node.
    cells: &'a [AbsCellKey],
    /// The formula's range reads; empty for a range node.
    ranges: &'a [CellRange],
    /// For a range node, the range it covers.
    range: Option<CellRange>,
    /// For a formula, the index into `cells` then `ranges`; for a range, the
    /// index into the walk's column-major formula list.
    next: usize,
}

impl<'a> EdgeCursor<'a> {
    fn new(
        slots: &'a FormulaStore,
        index: &DepIndex,
        formulas: &WalkFormulas,
        node: DependencyNode,
    ) -> Self {
        let mut cursor = Self::at(slots, index, formulas, node, 0);
        if let Some(range) = cursor.range {
            cursor.next = formulas.start_of(range);
        }
        cursor
    }

    /// The cursor of a node whose edges before `next` are walked.
    fn at(
        slots: &'a FormulaStore,
        index: &DepIndex,
        formulas: &WalkFormulas,
        node: DependencyNode,
        next: usize,
    ) -> Self {
        let (reads, range) = match node {
            DependencyNode::Formula(position) => (
                slots.get(formulas[position].1).map(|entry| &entry.reads),
                None,
            ),
            DependencyNode::Range(group) => (
                None,
                index.range_groups.get(group).map(|stored| stored.range),
            ),
        };
        Self {
            node,
            cells: reads.map_or(&[], |found| &*found.cells),
            ranges: reads.map_or(&[], |found| &*found.ranges),
            range,
            next,
        }
    }

    /// The next dependency inside the walked graph: direct reads of walked
    /// formulas, every indexed range read, and the members of a range that
    /// aren't `passed`.
    fn next_dependency(
        &mut self,
        slots: &FormulaStore,
        index: &DepIndex,
        formulas: &WalkFormulas,
        passed: &mut Passed,
    ) -> Option<DependencyNode> {
        #[cfg(test)]
        STEPS.with(|count| count.set(count.get() + 1));
        let Some(range) = self.range else {
            return self.next_direct_read(slots, index, formulas);
        };

        let jump = |position| passed.first_from(position);
        let node = formulas.next_member_from(range, self.next, jump)?;
        self.next = node + 1;
        Some(DependencyNode::Formula(node))
    }

    /// Has later ranges jump over `dependency`, when this node is a range: it
    /// changes nothing for them.
    #[inline]
    fn pass(&self, dependency: DependencyNode, formulas: &WalkFormulas, passed: &mut Passed) {
        if let (Some(_), DependencyNode::Formula(position)) = (self.range, dependency) {
            passed.pass(position, formulas.len());
        }
    }
}

const fn column_major(key: AbsCellKey) -> (SheetHandle, u32, u32) {
    (key.sheet, key.column, key.row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::CellStore;
    use crate::tests::support::evaluations;
    use std::cmp::Reverse;

    type IntervalRow = (u32, u32, usize, u32);

    /// The sorted readers of one source cell.
    #[derive(Debug, PartialEq)]
    struct SourceReaders {
        source: AbsCellKey,
        readers: Vec<FormulaId>,
    }

    /// The sorted readers of one range group.
    #[derive(Debug, PartialEq)]
    struct RangeReaders {
        range: CellRange,
        readers: Vec<FormulaId>,
    }

    /// Everything a rebuild derives from the entries. Reader order carries no
    /// meaning, so reader lists are compared sorted.
    #[derive(Debug, PartialEq)]
    struct IndexContents {
        exact: Vec<SourceReaders>,
        exact_sources: usize,
        ranges: Vec<RangeReaders>,
        intervals: Vec<[Vec<IntervalRow>; 2]>,
        formulas: usize,
        dynamic_array_formulas: usize,
    }

    fn sorted_readers(readers: &[FormulaId]) -> Vec<FormulaId> {
        let mut sorted = readers.to_vec();
        sorted.sort_unstable();
        sorted
    }

    fn interval_rows(intervals: &[RangeInterval]) -> Vec<IntervalRow> {
        intervals
            .iter()
            .map(|interval| {
                (
                    interval.start,
                    interval.end,
                    interval.group,
                    interval.max_end,
                )
            })
            .collect()
    }

    fn index_contents(index: &DepIndex) -> IndexContents {
        let exact: Vec<_> = index
            .exact
            .iter()
            .flat_map(|column| {
                column.bands.iter().flat_map(move |band| {
                    band.edges().map(move |(row, readers)| SourceReaders {
                        source: AbsCellKey::new(column.sheet, row, column.column),
                        readers: sorted_readers(readers),
                    })
                })
            })
            .collect();

        IndexContents {
            exact,
            exact_sources: index.exact_sources,
            ranges: (0..index.range_groups.len())
                .map(|group| RangeReaders {
                    range: index.range_groups[group].range,
                    readers: sorted_readers(index.group_readers(group)),
                })
                .collect(),
            intervals: index
                .range_sheets
                .iter()
                .map(|sheet| {
                    [
                        interval_rows(&sheet.row_intervals),
                        interval_rows(&sheet.col_intervals),
                    ]
                })
                .collect(),
            formulas: index.formulas,
            dynamic_array_formulas: index.dynamic_array_formulas,
        }
    }

    /// Applies the queued patch and checks it against a rebuild of the same
    /// entries. The dependency flag may stay set after a delete, never unset.
    fn assert_patch_matches_rebuild(store: &mut CellStore) {
        let rebuilt = build_dep_index(&store.sheets, &store.formula_slots);
        let patched = store
            .graph
            .ensure_index(&store.sheets, &store.formula_slots);

        assert!(patched.pending.is_empty());
        assert_eq!(index_contents(patched), index_contents(&rebuilt));
        assert!(patched.has_formula_dependencies || !rebuilt.has_formula_dependencies);
    }

    /// Sets B1 to read A10, then in one batch makes B1 read nothing and
    /// twenty formulas in C read A1: more changes in A's first band than an
    /// in-place patch takes, with the removal at a later row than the
    /// additions.
    fn store_with_rebuilt_band() -> (CellStore, u32) {
        const ADDED_READERS: usize = 20;

        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, 64);
        store.set_number(sheet, 9, 0, 5.0, 0);
        store.set_formula(sheet, 0, 1, "=A10", 0);
        store.recompute(sheet);

        store.set_formula(sheet, 0, 1, "=1", 0);
        for row in 0..ADDED_READERS {
            store.set_formula(sheet, row, 2, "=A1", 0);
        }
        store.recompute(sheet);
        (store, sheet)
    }

    /// Ranges that overlap from row to row: a walk looks at each formula and each
    /// range a few times, not once for each range that holds it.
    #[test]
    fn overlapping_ranges_take_steps_with_the_rows() {
        const ROWS: usize = 1_000;
        type Range = fn(usize) -> String;
        const SHAPES: [(&str, Range); 4] = [
            ("the same first row", |row| format!("A$1:A{row}")),
            ("the same last row", |row| format!("A{row}:A${ROWS}")),
            ("a sliding window", |row| {
                format!("A{row}:A{}", (row + 99).min(ROWS))
            }),
            ("two columns", |row| format!("A$1:B{row}")),
        ];

        for (shape, range) in SHAPES {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(5, ROWS);
            store.set_number(sheet, 0, 4, 1.0, 0);
            for row in 1..=ROWS {
                store.set_formula(sheet, row - 1, 0, &format!("={row}*E$1"), 0);
                store.set_formula(sheet, row - 1, 1, &format!("=A{row}+1"), 0);
                let sum = format!("=SUM({})", range(row));
                store.set_formula(sheet, row - 1, 2, &sum, 0);
            }
            store.recompute(sheet);

            STEPS.with(|count| count.set(0));
            store.set_number(sheet, 0, 4, 2.0, 0);
            store.recompute(sheet);
            let steps = STEPS.with(std::cell::Cell::get);
            assert!(steps <= 20 * ROWS, "{shape}: {steps} steps for {ROWS} rows");
        }
    }

    #[test]
    fn range_matches_come_from_the_shorter_axis_in_column_index_order() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(12, 40);
        // Row sums share their columns, column sums share their rows, and
        // two blocks overlap both.
        for row in 1..=40 {
            store.set_formula(sheet, row - 1, 10, &format!("=SUM(A{row}:H{row})"), 0);
        }
        for column in b'A'..=b'H' {
            let name = char::from(column);
            let source = format!("=SUM({name}1:{name}30)");
            store.set_formula(sheet, usize::from(column - b'A'), 11, &source, 0);
        }
        store.set_formula(sheet, 20, 11, "=SUM(B2:D9)", 0);
        store.set_formula(sheet, 21, 11, "=SUM(C5:C40)", 0);
        let index = build_dep_index(&store.sheets, &store.formula_slots);

        let (unfired, mut found) = (GroupMarks::default(), RangeMatches::default());
        let cells = (0..40).flat_map(|row| (0..9).map(move |column| (row, column)));
        for (row, column) in cells {
            let cell = AbsCellKey::new(SheetHandle::from_raw(sheet), row, column);
            index.collect_matching_range_groups(cell, &unfired, &mut found);
            let mut expected: Vec<usize> = (0..index.range_groups.len())
                .filter(|&group| index.range_groups[group].range.contains(cell))
                .collect();
            expected.sort_unstable_by_key(|&group| {
                let range = index.range_groups[group].range;
                Reverse(((range.col_start, range.col_end), group))
            });
            assert_eq!(found.groups, expected, "cell {row}:{column}");
        }
    }

    #[test]
    fn a_rebuilt_band_drops_a_removal_below_its_additions() {
        let (mut store, sheet) = store_with_rebuilt_band();
        assert_patch_matches_rebuild(&mut store);

        // B1 no longer reads A10, so an edit of A10 recalculates nothing.
        store.set_number(sheet, 9, 0, 6.0, 0);
        assert_eq!(evaluations(|| store.recompute(sheet)), 0);
    }

    #[test]
    fn a_reused_formula_id_moves_its_edges_before_the_next_pass() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, 4);
        store.set_number(sheet, 0, 0, 1.0, 0);
        store.set_number(sheet, 1, 0, 10.0, 0);
        store.set_formula(sheet, 0, 1, "=A1*2", 0);
        store.set_formula(sheet, 1, 1, "=SUM(A1:A2)", 0);
        store.recompute(sheet);
        let removed = store
            .formula_id(AbsCellKey::new(SheetHandle::from_raw(sheet), 0, 1))
            .expect("formula");

        // The removed slot is free for the next formula, at another address
        // and with other reads, before any pass applies the removal.
        store.clear_cell(sheet, 0, 1, 0);
        store.set_formula(sheet, 2, 2, "=A2+B2", 0);
        assert_eq!(
            store.formula_id(AbsCellKey::new(SheetHandle::from_raw(sheet), 2, 2)),
            Some(removed)
        );
        store.recompute(sheet);
        assert_patch_matches_rebuild(&mut store);
        assert_eq!(store.get_cell(sheet, 2, 2).num(), 21.0);

        store.set_number(sheet, 0, 0, 5.0, 0);
        store.recompute(sheet);
        assert_eq!(store.get_cell(sheet, 0, 1).num(), 0.0);
        assert_eq!(store.get_cell(sheet, 2, 2).num(), 25.0);
    }

    #[test]
    fn batch_clears_patch_a_shared_group_until_a_rebuild_is_cheaper() {
        const READERS: usize = 1_200;
        // Within both the floor and a quarter of the formulas left after it.
        const PATCHED_CLEAR: usize = 200;

        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, READERS);
        store.set_number(sheet, 0, 0, 1.0, 0);
        for row in 0..READERS {
            store.set_formula(sheet, row, 1, "=SUM($A$1:$A$1200)", 0);
        }
        store.recompute(sheet);
        let epoch = store.graph.epoch();

        assert!(store.clear_range(sheet, 0, 1, PATCHED_CLEAR - 1, 1, true, false));
        store.recompute(sheet);
        assert_eq!(store.graph.epoch(), epoch, "a small clear must patch");
        assert_patch_matches_rebuild(&mut store);

        assert!(store.clear_range(sheet, PATCHED_CLEAR, 1, READERS - 2, 1, true, false));
        assert!(
            store.graph.index().is_none(),
            "clearing most formulas must drop the index for one rebuild"
        );
        store.set_number(sheet, 0, 0, 5.0, 0);
        store.recompute(sheet);
        assert_eq!(store.get_cell(sheet, READERS - 1, 1).num(), 5.0);
        assert_patch_matches_rebuild(&mut store);
    }

    #[test]
    fn moving_reader_groups_release_historical_edge_capacity() {
        const TARGETS: usize = 32;
        const MOVING_READERS: usize = 64;
        const RETAINED_SLACK_PER_TARGET: usize = 16;
        for range_reads in [false, true] {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(3, MOVING_READERS);
            let source = |row: usize| read_of_row(range_reads, row);
            for row in 0..TARGETS {
                store.set_formula(sheet, row, 1, &source(row + 1), 0);
            }
            for row in 0..MOVING_READERS {
                store.set_formula(sheet, row, 2, &source(1), 0);
            }
            store.recompute(sheet);

            for target in 1..TARGETS {
                set_readers(&mut store, sheet, MOVING_READERS, &source(target + 1));
                store.recompute(sheet);
            }
            let (_, edges) = store.graph.index().expect("built index").memory_stats();
            let live_edges = TARGETS + MOVING_READERS;
            let maximum_slots = live_edges * 2 + TARGETS * RETAINED_SLACK_PER_TARGET;
            assert!(
                edges.allocated_bytes <= maximum_slots * size_of::<AbsCellKey>(),
                "historical reader locations retained {} bytes for {live_edges} live edges",
                edges.allocated_bytes
            );
            assert_eq!(store.get_cell(sheet, MOVING_READERS - 1, 2).num(), 0.0);
        }
    }

    #[test]
    fn a_long_chain_is_ordered_or_circular_without_the_native_stack() {
        const CHAIN_ROWS: usize = 16_384;
        // Far below what a native recursion over CHAIN_ROWS formulas needs.
        const NATIVE_STACK_BYTES: usize = 512 * 1024;
        std::thread::Builder::new()
            .stack_size(NATIVE_STACK_BYTES)
            .spawn(|| {
                for reads_range in [false, true] {
                    check_long_chain::<CHAIN_ROWS>(reads_range);
                }
            })
            .expect("create bounded-stack dependency test thread")
            .join()
            .expect("bounded-stack dependency walk must finish");
    }

    /// Sets `formula` in the first `rows` rows of column C.
    fn set_readers(store: &mut CellStore, sheet: u32, rows: usize, formula: &str) {
        for row in 0..rows {
            store.set_formula(sheet, row, 2, formula, 0);
        }
    }

    /// The formula that reads row `row` of column A: a one-cell range or a
    /// direct reference.
    fn read_of_row(range_read: bool, row: usize) -> String {
        if range_read {
            format!("=SUM(A{row}:A{row})")
        } else {
            format!("=A{row}")
        }
    }

    /// A chain of `ROWS` formulas, each reading the one below, which the walk
    /// has to follow to its end, and then closed into a cycle.
    fn check_long_chain<const ROWS: usize>(reads_range: bool) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, ROWS);
        let mut affected = FormulaWork::default();
        store.set_formula(sheet, ROWS - 1, 0, "=1", 0);
        for row in 0..ROWS {
            if row < ROWS - 1 {
                store.set_formula(sheet, row, 0, &read_of_row(reads_range, row + 2), 0);
            }
            affected.select(
                &store.sheets,
                AbsCellKey::new(SheetHandle::from_raw(sheet), row as u32, 0),
            );
        }

        let ordered = order_of(&store, &affected);
        assert!(ordered.circular.is_empty());
        let rows: Vec<u32> = ordered
            .order
            .iter()
            .filter_map(|&id| Some(store.formula_slots.location(id)?.row))
            .collect();
        assert!(rows.iter().copied().eq((0..ROWS as u32).rev()));

        store.set_formula(sheet, ROWS - 1, 0, "=A1", 0);
        assert_eq!(order_of(&store, &affected).circular.len(), ROWS);
    }

    fn order_of(store: &CellStore, affected: &FormulaWork) -> FormulaResults {
        let index = build_dep_index(&store.sheets, &store.formula_slots);
        let mut results = FormulaResults::default();
        let inputs = OrderInputs {
            sheets: &store.sheets,
            slots: &store.formula_slots,
            affected,
            index: &index,
            circular: &FormulaBits::default(),
        };
        order_formulas(inputs, &mut results);
        results
    }
}
