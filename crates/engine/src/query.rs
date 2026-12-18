//! Whole-column queries: sort, filter, find, distinct values, data edges and
//! aggregates, as cache-local scans of the column-major cell storage.

use std::borrow::Cow;
use std::cell::{Cell, OnceCell};
use std::cmp::Ordering;
use std::ops::Range;

use rustc_hash::{FxHashMap, FxHashSet};

use wasm_bindgen::prelude::*;

use crate::cells::{
    dense_resolved, payload_is_str, payload_num, payload_str_id, source_kind, CellRun, RawCells,
};
use crate::convert::usize_from_u32;
use crate::eval::{boolean_text, excel_date_parts, Criterion, Wildcard};
use crate::float_text::NumberText;
use crate::formula_slots::FormulaStore;
use crate::sheet::{formula_error_at, SheetData};
use crate::sheet_handle::SheetHandle;
use crate::sort_text::push_collation_key;
use crate::sorting::{key_index, sort_indices_by, sort_u128, sort_u64};
use crate::store::CellStore;
use crate::types::{
    cell_key, string_from_pool_ref, CellKey, FormulaError, FormulaValueKind, StringStorage, Value,
    KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING, NO_STRING,
};

mod aggregate;
mod cell_reads;
pub(crate) mod distinct;
mod edge;
mod filter;
pub(crate) mod find;
mod sort_keys;

use cell_reads::{
    boolean_cell_value, cell_error, resolve_formula_cell, resolved_kind, resolved_text,
    FormulaShows, CLASS_BOOL, CLASS_EMPTY, CLASS_NUMBER, CLASS_TEXT,
};
use distinct::PoolIdStamps;
use filter::{filter_column, keep_all_rows, FilterCell, FilterInput, FILTER_CONTAINS};
use find::{cell_matches_text, literal_matches_text, MatchCache, TextNeedle};
use sort_keys::{ComparableCell, CustomList, SortKeyBuilder, SortKeys};

thread_local! {
    static QUERY_STATS: Cell<[u64; 2]> = const { Cell::new([0, 0]) };
}

/// `filterRows` matches text in any letter case, anywhere in the cell.
const FILTER_CASE_INSENSITIVE: bool = true;
const FILTER_WHOLE_CELL: bool = false;

#[wasm_bindgen]
impl CellStore {
    /// `[contains cache constructions, owned distinct strings]`.
    /// @enginePublic Benchmarks check contains-cache construction and owned distinct strings.
    #[wasm_bindgen(js_name = queryResourceStats)]
    pub fn query_resource_stats(&self) -> Vec<f64> {
        QUERY_STATS.with(|stats| stats.get().into_iter().map(|value| value as f64).collect())
    }

    /// Zeroes the counters that `queryResourceStats` reports.
    ///
    /// @enginePublic Reset the resource counters before each benchmark probe.
    #[wasm_bindgen(js_name = resetQueryResourceStats)]
    pub fn reset_query_resource_stats(&self) {
        QUERY_STATS.with(|stats| stats.set([0, 0]));
    }

    /// Data-row indices whose column text contains `needle` (case-insensitive).
    #[wasm_bindgen(js_name = filterRows)]
    pub fn filter_rows(&self, sheet: u32, column: usize, needle: &str) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        if column >= data.cells.n_cols() {
            return Vec::new();
        }

        let base = column * data.cells.row_count();
        let lower_needle = needle.to_lowercase();
        let needle = TextNeedle {
            text: &lower_needle,
            case_insensitive: FILTER_CASE_INSENSITIVE,
            whole_cell: FILTER_WHOLE_CELL,
        };

        // Dense columns read their slices directly; see `aggregate`.
        if let Some(rows) = self.filter_dense_rows(data, column, needle) {
            return rows;
        }

        let cell = |index| FilterCell {
            data,
            store: self,
            index,
        };
        let mut cache = MatchCache::new();
        let mut out: Vec<u32> = Vec::with_capacity(data.cells.row_count().min(1024));

        let mut start = base;
        let end = base + data.cells.row_count();
        while start < end {
            let run = data.cells.run(start, end);
            for index in run.start..run.end {
                let (kind, payload) = run.source(index);
                let matched = match kind {
                    KIND_STRING => cache.matches(&self.strings, payload_str_id(payload), needle),
                    KIND_EMPTY if run.resolved(index).0 == KIND_EMPTY => false,
                    _ => cell_matches_text(cell(index), needle, &mut cache),
                };
                out.extend(matched.then_some((index - base) as u32));
            }
            start = run.end;
        }
        out
    }
}

impl CellStore {
    /// [`Self::filter_rows`] of a dense column, from its slices; `None` for
    /// a column that is not dense.
    fn filter_dense_rows(
        &self,
        data: &SheetData,
        column: usize,
        needle: TextNeedle<'_>,
    ) -> Option<Vec<u32>> {
        let dense = data.cells.dense_column(column)?;
        let base = column * data.cells.row_count();
        let cell = |index| FilterCell {
            data,
            store: self,
            index,
        };
        let mut cache = MatchCache::new();
        let RawCells { kinds, payloads } = dense.raw_slices();
        Some(keep_all_rows(kinds.len(), |row| {
            let (Some(&raw), Some(&payload)) = (kinds.get(row), payloads.get(row)) else {
                return false;
            };
            // Only formula and calculated slots need the general cell match.
            match literal_matches_text(&self.strings, raw, payload, needle, &mut cache) {
                Some(matched) => matched,
                None => cell_matches_text(cell(base + row), needle, &mut cache),
            }
        }))
    }
}

/// Single-key sort is a crate helper: JS sorts through `sortRowsMulti`,
/// which calls it for one key and no candidate rows.
impl CellStore {
    /// Stable row order sorted by a column. Returns a data-row permutation.
    pub(crate) fn sort_rows(&self, sheet: SheetHandle, column: usize, ascending: bool) -> Vec<u32> {
        let Some(data) = self.sheets.get(sheet.index()) else {
            return Vec::new();
        };
        if column >= data.cells.n_cols() {
            return Vec::new();
        }

        let base = column * data.cells.row_count();

        if let Some(order) = if data.cells.row_count() >= MIN_RADIX_SORT_ROWS {
            sort_finite_number_column_radix(data, column, ascending)
        } else {
            sort_finite_number_column_comparison(data, base, ascending)
        } {
            return order;
        }

        // Decorate-sort-undecorate: build each row's sort key once (one pool
        // read per row), rank the keys, then radix-sort the packed ranks. A
        // comparator that built both operands would rebuild keys about
        // 2·n·log2(n) times, each a scattered heap read for text cells.
        let mut keys = SortKeyBuilder::with_capacity(data.cells.row_count());
        let mut start = base;
        let end = base + data.cells.row_count();
        while start < end {
            let run = data.cells.run(start, end);
            for index in run.start..run.end {
                keys.push(ComparableCell::from_run(
                    data,
                    &self.strings,
                    &run,
                    index,
                    &self.formula_slots,
                ));
            }
            start = run.end;
        }
        let ranked = keys.rank();

        // The row in the low bits breaks ties, so equal rows keep their order.
        let mut packed: Vec<u128> = (0..data.cells.row_count())
            .map(|row| ranked.packed(row, ascending) | row as u128)
            .collect();
        sort_u128(&mut packed);
        packed.into_iter().map(key_index).collect()
    }

    /// The ranked sort keys of `rows` in `columns`, key-major: key `k` of the
    /// row at position `p` is `k * rows.len() + p`. Key `k` orders text by
    /// `lists[k]` when that list is given.
    fn ranked_row_keys(
        &self,
        data: &SheetData,
        columns: &[u32],
        rows: &[u32],
        lists: &mut [Option<CustomList>],
    ) -> SortKeys {
        let row_count = rows.len();
        // Decorate-sort-undecorate per key, for the reason `sort_rows` gives.
        // Keys are stored key-major, so the first key, which orders nearly
        // every row, stays contiguous.
        let mut keys = SortKeyBuilder::with_capacity(row_count * columns.len());
        for (key, &column) in columns.iter().enumerate() {
            let base = column as usize * data.cells.row_count();
            let mut list = lists.get_mut(key).and_then(Option::as_mut);

            let mut cached_run: Option<CellRun<'_>> = None;
            for &row in rows {
                let index = base + row as usize;
                let run = run_covering(&mut cached_run, data, index, base + data.cells.row_count());
                let cell =
                    ComparableCell::from_run(data, &self.strings, run, index, &self.formula_slots);
                match list.as_deref_mut() {
                    Some(custom_list) => keys.push_listed(cell, custom_list),
                    None => keys.push(cell),
                }
            }
        }
        keys.rank()
    }
}

/// Each sort key's custom list: key `k` takes the next `lengths[k]` of
/// `entries`, and a length of 0 gives it none.
fn custom_lists(lengths: &[u32], entries: &[String]) -> Vec<Option<CustomList>> {
    let mut start = 0;
    lengths
        .iter()
        .map(|&length| {
            let end = start + usize_from_u32(length);
            let list = entries.get(start..end).filter(|list| !list.is_empty());
            start = end;
            list.map(CustomList::new)
        })
        .collect()
}

/// Positions `0..rows.len()` sorted by `key_count` keys, then by row.
///
/// Starts in row order and sorts by the first key; then each run of
/// positions that tie on every key so far is sorted by the next key, with
/// the position's place in its run as the tie-break. That is the order of a
/// stable sort by all keys, and most rows never compare a second key.
fn sort_positions_by_keys(
    ranked: &SortKeys,
    rows: &[u32],
    key_count: usize,
    ascending: &[u8],
) -> Vec<u32> {
    let row_count = rows.len();
    let mut positions: Vec<u32> = if rows.is_sorted() {
        (0..row_count as u32).collect()
    } else {
        let mut by_row: Vec<u64> = rows
            .iter()
            .enumerate()
            .map(|(position, &row)| u64::from(row) << 32 | position as u64)
            .collect();
        sort_u64(&mut by_row);
        by_row.into_iter().map(|key| key as u32).collect()
    };

    let mut runs = vec![(0, row_count)];
    let mut next_runs = Vec::new();
    // A key with no number packs into 64 bits while the slot fits the bits
    // below it, and a 64-bit sort compares in one instruction instead of two.
    let fits_narrow = row_count <= 1 << NARROW_SLOT_BITS;
    for key in 0..key_count {
        let key_ascending = ascending.get(key).copied().unwrap_or(1) != 0;
        let first = key * row_count;
        next_runs.clear();
        let ties = (key + 1 < key_count).then_some(&mut next_runs);
        if fits_narrow && ranked.is_narrow(first..first + row_count) {
            sort_runs_by_key(&mut positions, &runs, ties, |position| {
                ranked.packed_narrow(first + position as usize, key_ascending)
            });
        } else {
            sort_runs_by_key(&mut positions, &runs, ties, |position| {
                ranked.packed(first + position as usize, key_ascending)
            });
        }
        std::mem::swap(&mut runs, &mut next_runs);
    }
    positions
}

/// Bits below a 64-bit packed sort key's order for its slot in the run: the
/// class and the 32-bit value of [`SortKeys::packed_narrow`] take the other 35.
const NARROW_SLOT_BITS: u32 = 29;

/// A packed sort key: an order whose unsigned order is the key's, above the
/// slot of its position in the run, which breaks ties.
trait PackedSortKey: Copy + Eq {
    fn sort(keys: &mut [Self]);
    fn with_slot(self, slot: usize) -> Self;
    fn slot(self) -> usize;
    /// The key without its slot.
    fn order(self) -> Self;
}

impl PackedSortKey for u64 {
    fn sort(keys: &mut [Self]) {
        sort_u64(keys);
    }

    fn with_slot(self, slot: usize) -> Self {
        self | slot as Self
    }

    fn slot(self) -> usize {
        (self & ((1 << NARROW_SLOT_BITS) - 1)) as usize
    }

    fn order(self) -> Self {
        self >> NARROW_SLOT_BITS
    }
}

impl PackedSortKey for u128 {
    fn sort(keys: &mut [Self]) {
        sort_u128(keys);
    }

    fn with_slot(self, slot: usize) -> Self {
        self | slot as Self
    }

    fn slot(self) -> usize {
        key_index(self) as usize
    }

    fn order(self) -> Self {
        self >> 32
    }
}

/// The positions `start..end` of a run, as `(start, end)`.
type PositionRun = (usize, usize);

/// Sorts each run of `positions` by one key, `pack` giving a position's
/// key without its slot, and adds to `ties`, when given, the runs of
/// positions that still tie after it.
fn sort_runs_by_key<K: PackedSortKey>(
    positions: &mut [u32],
    runs: &[PositionRun],
    mut ties: Option<&mut Vec<PositionRun>>,
    pack: impl Fn(u32) -> K,
) {
    let mut packed: Vec<K> = Vec::new();
    let mut sorted: Vec<u32> = Vec::new();
    for &(start, end) in runs {
        packed.clear();
        packed.extend(
            positions[start..end]
                .iter()
                .enumerate()
                .map(|(slot, &position)| pack(position).with_slot(slot)),
        );
        K::sort(&mut packed);
        sorted.clear();
        sorted.extend(packed.iter().map(|&key| positions[start + key.slot()]));
        positions[start..end].copy_from_slice(&sorted);

        let Some(next_runs) = ties.as_deref_mut() else {
            continue;
        };
        push_tie_runs(&packed, start, next_runs);
    }
}

/// Appends to `next_runs` each run of two or more equal keys of `packed`,
/// sorted keys of the positions from `start`: they differ only in the slot.
fn push_tie_runs<K: PackedSortKey>(
    packed: &[K],
    start: usize,
    next_runs: &mut Vec<(usize, usize)>,
) {
    let mut run_start = 0;
    for slot in 1..=packed.len() {
        if slot == packed.len() || packed[slot].order() != packed[run_start].order() {
            if slot - run_start > 1 {
                next_runs.push((start + run_start, start + slot));
            }
            run_start = slot;
        }
    }
}

/// `cached`, or the run from `index` to `end` in its place when it does not
/// cover `index`.
fn run_covering<'cache, 'data>(
    cached: &'cache mut Option<CellRun<'data>>,
    data: &'data SheetData,
    index: usize,
    end: usize,
) -> &'cache mut CellRun<'data> {
    let run = cached.get_or_insert_with(|| data.cells.run(index, end));
    if index < run.start || index >= run.end {
        *run = data.cells.run(index, end);
    }
    run
}

#[wasm_bindgen]
impl CellStore {
    /// The rows of `sheet` sorted by the columns `columns`, the first column
    /// deciding first. Key `i` sorts ascending unless `ascending[i]` is 0; a
    /// missing entry sorts ascending. Key `i` orders text by a custom list
    /// when `list_lengths[i]` is above 0: the next that many of
    /// `list_entries`. When `candidates` is not empty, only those rows take
    /// part. Equal rows keep their order. Empty when the sheet or a column
    /// does not exist.
    #[wasm_bindgen(js_name = sortRowsMulti)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn sort_rows_multi(
        &self,
        sheet: u32,
        columns: &[u32],
        ascending: &[u8],
        candidates: &[u32],
        list_lengths: &[u32],
        list_entries: Vec<String>,
    ) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        if columns.is_empty() {
            return candidates.to_vec();
        }
        let mut lists = custom_lists(list_lengths, &list_entries);
        if columns.len() == 1 && candidates.is_empty() && lists.iter().all(Option::is_none) {
            return self.sort_rows(
                handle,
                columns[0] as usize,
                ascending.first().copied().unwrap_or(1) != 0,
            );
        }
        if columns
            .iter()
            .any(|&column| column as usize >= data.cells.n_cols())
        {
            return Vec::new();
        }
        let rows: Vec<u32> = if candidates.is_empty() {
            (0..data.cells.row_count() as u32).collect()
        } else {
            candidates
                .iter()
                .copied()
                .filter(|&row| (row as usize) < data.cells.row_count())
                .collect()
        };
        let ranked = self.ranked_row_keys(data, columns, &rows, &mut lists);

        sort_positions_by_keys(&ranked, &rows, columns.len(), ascending)
            .into_iter()
            .map(|position| rows[position as usize])
            .collect()
    }

    /// The rows of `sheet` that pass every column filter. Filter `i` reads
    /// column `columns[i]`, and `kinds[i]` says what it keeps:
    ///
    /// - 0, a value list: its next `num_counts[i]` numbers in `value_nums` and
    ///   next `text_counts[i]` texts in `value_texts` (booleans as `\0TRUE` and
    ///   `\0FALSE`); the low bit of `flags[i]` also keeps empty cells.
    /// - 1, text that contains its one text in `value_texts`; a nonzero
    ///   `flags[i]` matches case.
    /// - 2, numbers compared with `nums[i]`; `flags[i]` is 0 `>`, 1 `>=`, 2 `<`,
    ///   3 `<=`, 4 `=`, anything else `<>`.
    /// - 3, empty cells; 4, cells that are not empty.
    /// - 5, Excel's custom filter: its next `text_counts[i]` texts in
    ///   `value_texts` are COUNTIF criteria (`">5"`, `"=ab*"`); with the low
    ///   bit of `flags[i]` set, a row that meets any of them passes, else it
    ///   must meet all. A criterion that does not parse gives no rows.
    /// - 6, dates in some months of any year, as Excel's "All Dates in the
    ///   Period": its next `num_counts[i]` numbers in `value_nums` are the
    ///   months it keeps, 1 to 12. Numbers that are not dates and other
    ///   cells do not match.
    ///
    /// Empty when the sheet or a column does not exist.
    #[wasm_bindgen(js_name = filterRowsMulti)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn filter_rows_multi(
        &self,
        sheet: u32,
        columns: &[u32],
        kinds: &[u8],
        flags: &[u8],
        nums: &[f64],
        num_counts: &[u32],
        text_counts: &[u32],
        value_nums: &[f64],
        value_texts: Vec<String>,
    ) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        if columns.len() != kinds.len()
            || columns
                .iter()
                .any(|&column| column as usize >= data.cells.n_cols())
        {
            return Vec::new();
        }
        QUERY_STATS.with(|stats| {
            let mut current = stats.get();
            #[expect(
                clippy::naive_bytecount,
                reason = "one count per query for its statistics; not worth the `bytecount` dependency"
            )]
            let caches = kinds
                .iter()
                .filter(|&&kind| kind == FILTER_CONTAINS)
                .count();
            current[0] = current[0].saturating_add(caches as u64);
            stats.set(current);
        });
        let input = FilterInput {
            kinds,
            flags,
            nums,
            num_counts,
            text_counts,
            value_nums,
            value_texts: &value_texts,
        };
        let Some(mut rules) = input.rules(&self.strings) else {
            return Vec::new();
        };

        // Each filter reads its own column, down the rows that every earlier
        // filter kept: one column at a time, in the store's column-major order.
        let mut kept: Option<Vec<u32>> = None;
        for (rule, &column) in rules.iter_mut().zip(columns) {
            let rows = filter_column(self, data, column as usize, rule, kept.take());
            let is_done = rows.is_empty();
            kept = Some(rows);
            if is_done {
                break;
            }
        }
        kept.unwrap_or_else(|| (0..data.cells.row_count() as u32).collect())
    }
}

/// Whether the cell at `index`, of resolved `kind`, meets a COUNTIF criterion.
/// Error cells meet it as their error value, as in COUNTIF.
fn criterion_matches_cell(
    sheet: &SheetData,
    store: &CellStore,
    index: usize,
    kind: u8,
    criterion: &Criterion,
) -> bool {
    let slots = &store.formula_slots;
    match kind {
        CLASS_NUMBER => numeric_cell_value(sheet, index, slots)
            .is_some_and(|value| criterion.matches_number(value)),
        CLASS_BOOL => boolean_cell_value(sheet, index, slots)
            .is_some_and(|value| criterion.matches(&Value::Bool(value))),
        CLASS_TEXT => {
            let formula_error = cell_error(sheet, index, slots);
            match formula_error {
                Some(error) => criterion.matches(&Value::Error(error)),
                None => resolved_text(sheet, &store.strings, index, slots)
                    .is_some_and(|text| criterion.matches_text(text)),
            }
        }
        _ => criterion.matches(&Value::Blank),
    }
}

pub(crate) fn numeric_cell_value(
    sheet: &SheetData,
    index: usize,
    slots: &FormulaStore,
) -> Option<f64> {
    match sheet.cells.kind_at(index) {
        KIND_NUMBER => Some(sheet.cells.num_at(index)),
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots)? {
            FormulaShows::Number(number) => Some(number),
            FormulaShows::Error(_)
            | FormulaShows::Blank
            | FormulaShows::Text(_)
            | FormulaShows::Bool(_) => None,
        },
        _ => None,
    }
}

pub(crate) fn key_for_index(sheet: &SheetData, index: usize) -> Option<CellKey> {
    if sheet.cells.row_count() == 0 {
        return None;
    }
    let row = index % sheet.cells.row_count();
    let column = index.div_euclid(sheet.cells.row_count());
    cell_key(row, column)
}

const MIN_RADIX_SORT_ROWS: usize = 4096;

type NumericSortPair = (u64, u32);

#[inline]
fn source_number_in_run(run: &CellRun<'_>, index: usize, paged: bool) -> Option<f64> {
    let source = run.source(index);
    let (kind, payload) = if paged && source.0 == KIND_EMPTY {
        run.resolved(index)
    } else {
        source
    };
    (kind == KIND_NUMBER).then(|| f64::from_bits(payload))
}

fn sort_finite_number_column_comparison(
    sheet: &SheetData,
    base: usize,
    ascending: bool,
) -> Option<Vec<u32>> {
    // Each row's key holds its value's order above the row, so the sort reads
    // no cells and equal values keep their row order in both directions.
    let mut packed: Vec<u128> = Vec::with_capacity(sheet.cells.row_count());
    let end = base + sheet.cells.row_count();
    let mut start = base;
    while start < end {
        let run = sheet.cells.run(start, end);
        for index in run.start..run.end {
            let value = source_number_in_run(&run, index, sheet.cells.is_paged())?;
            let key = finite_number_sort_key(value)?;
            let directed = if ascending { key } else { !key };
            packed.push(u128::from(directed) << 32 | (index - base) as u128);
        }
        start = run.end;
    }
    sort_u128(&mut packed);
    Some(packed.into_iter().map(key_index).collect())
}

fn sort_finite_number_column_radix(
    sheet: &SheetData,
    column: usize,
    ascending: bool,
) -> Option<Vec<u32>> {
    let mut pairs = Vec::with_capacity(sheet.cells.row_count());
    let direction = |key: u64| if ascending { key } else { !key };

    // A dense column gathers keys from its slices; only literal numbers sort
    // here, so a formula or any other source ends the numeric path early.
    if let Some(dense) = sheet.cells.dense_column(column) {
        for (row, (kind, payload)) in dense.sources().enumerate() {
            if kind != KIND_NUMBER {
                return None;
            }
            pairs.push((
                direction(finite_number_sort_key(f64::from_bits(payload))?),
                row as u32,
            ));
        }
    } else {
        // Only paged storage has no dense column, and a paged blank source
        // resolves through the run's overlays before it counts as blank.
        let paged = sheet.cells.is_paged();
        let base = column * sheet.cells.row_count();
        let end = base + sheet.cells.row_count();
        let mut start = base;
        while start < end {
            let run = sheet.cells.run(start, end);
            for index in run.start..run.end {
                let value = source_number_in_run(&run, index, paged)?;
                let key = finite_number_sort_key(value)?;
                pairs.push((direction(key), (index - base) as u32));
            }
            start = run.end;
        }
    }

    radix_sort_numeric_pairs(&mut pairs);
    Some(pairs.into_iter().map(|(_, row)| row).collect())
}

fn finite_number_sort_key(value: f64) -> Option<u64> {
    value.is_finite().then(|| number_order_bits(value))
}

/// Bits whose unsigned order is the order of `value`s, with -0 equal to 0.
fn number_order_bits(value: f64) -> u64 {
    const SIGN: u64 = 1 << 63;
    let normalized = if value == 0.0 { 0.0 } else { value };
    let bits = normalized.to_bits();
    if bits & SIGN == 0 {
        bits ^ SIGN
    } else {
        !bits
    }
}

fn radix_sort_numeric_pairs(pairs: &mut [NumericSortPair]) {
    const BUCKETS: usize = 256;
    const PASSES: usize = 8;
    let pair_count = pairs.len();
    if pair_count <= 1 {
        return;
    }

    // One read pass builds all eight histograms, so skippable passes are known
    // up front and keys are scanned once instead of once per pass.
    let mut counts = [[0usize; BUCKETS]; PASSES];
    for &(key, _) in pairs.iter() {
        for (pass, histogram) in counts.iter_mut().enumerate() {
            histogram[((key >> (pass * 8)) & 0xff) as usize] += 1;
        }
    }

    let mut scratch = vec![(0, 0); pair_count];
    let mut source_is_pairs = true;

    for (pass, histogram) in counts.iter().enumerate() {
        // Every key shares this byte (sheet data is rarely full-range f64:
        // money/ids/dates leave most high bytes constant) — nothing to move.
        if histogram.contains(&pair_count) {
            continue;
        }

        let mut offsets = [0usize; BUCKETS];
        let mut running = 0usize;
        for (offset, &count) in offsets.iter_mut().zip(histogram.iter()) {
            *offset = running;
            running += count;
        }

        // Ping-pong between the two buffers instead of copying back per pass.
        let (source, target) = if source_is_pairs {
            (&*pairs, &mut *scratch)
        } else {
            (&*scratch, &mut *pairs)
        };
        let shift = pass * 8;
        for &pair in source {
            let bucket = ((pair.0 >> shift) & 0xff) as usize;
            target[offsets[bucket]] = pair;
            offsets[bucket] += 1;
        }
        source_is_pairs = !source_is_pairs;
    }

    if !source_is_pairs {
        pairs.copy_from_slice(&scratch);
    }
}

#[cfg(test)]
mod packed_order_tests {
    use super::*;

    const ROWS: usize = 600;
    const COLUMNS: usize = 3;
    const CASES: usize = 40;
    const TEXTS: [&str; 9] = ["a", "A", "b", "co-op", "coop", "Co-op", "", "ß", "item-2"];
    const NUMBERS: [f64; 8] = [0.0, -0.0, 1.5, -1.5, 1e300, -1e-300, 2.0, 1.5];
    const FORMULAS: [&str; 4] = ["=1/0", "=NA()", "=-0", "=\"A\""];
    const KINDS: usize = 6;
    const SEED: u64 = 0x5eed;
    const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;

    struct Random(u64);

    impl Random {
        fn below(&mut self, bound: usize) -> usize {
            self.0 = self.0.wrapping_mul(LCG_MULTIPLIER).wrapping_add(1);
            ((self.0 >> 33) as usize) % bound
        }
    }

    /// Numbers, text, logical values, formula results (errors among them)
    /// and blanks, from few distinct values, so many rows tie on a key.
    fn mixed_store(random: &mut Random) -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(COLUMNS, ROWS);
        let cells = (0..COLUMNS).flat_map(|column| (0..ROWS).map(move |row| (row, column)));
        for (row, column) in cells {
            match random.below(KINDS) {
                0 | 1 => {
                    let number = NUMBERS[random.below(NUMBERS.len())];
                    store.set_number(sheet, row, column, number, 0);
                }
                2 => store.set_string(sheet, row, column, TEXTS[random.below(TEXTS.len())], 0),
                3 => store.set_bool(sheet, row, column, random.below(2) == 0, 0),
                4 => {
                    let formula = FORMULAS[random.below(FORMULAS.len())];
                    store.set_formula(sheet, row, column, formula, 0);
                }
                _ => {}
            }
        }
        store.recompute(sheet);
        (store, sheet)
    }

    /// A stable sort by [`SortKeys::compare`], key by key, then by row: the
    /// reference order that the packed-key sorts must give.
    fn compared_order(
        store: &CellStore,
        sheet: u32,
        columns: &[u32],
        ascending: &[u8],
        rows: &[u32],
    ) -> Vec<u32> {
        let data = &store.sheets[SheetHandle::from_raw(sheet)];
        let ranked = store.ranked_row_keys(data, columns, rows, &mut []);
        let mut positions: Vec<usize> = (0..rows.len()).collect();
        positions.sort_by(|&left, &right| {
            (0..columns.len())
                .map(|key| {
                    ranked.compare(
                        key * rows.len() + left,
                        key * rows.len() + right,
                        ascending[key] != 0,
                    )
                })
                .find(|order| order.is_ne())
                .unwrap_or_else(|| rows[left].cmp(&rows[right]))
        });
        positions
            .into_iter()
            .map(|position| rows[position])
            .collect()
    }

    #[test]
    fn packed_keys_sort_rows_in_the_compared_order() {
        let mut random = Random(SEED);
        for _ in 0..CASES {
            let (store, sheet) = mixed_store(&mut random);
            let key_count = 1 + random.below(COLUMNS);
            let columns: Vec<u32> = (0..key_count)
                .map(|_| random.below(COLUMNS) as u32)
                .collect();
            let ascending: Vec<u8> = (0..key_count).map(|_| random.below(2) as u8).collect();
            let all_rows: Vec<u32> = (0..ROWS as u32).collect();
            let mut candidates: Vec<u32> = all_rows
                .iter()
                .copied()
                .filter(|_| random.below(3) > 0)
                .collect();
            for index in (1..candidates.len()).rev() {
                candidates.swap(index, random.below(index + 1));
            }

            assert_eq!(
                store.sort_rows_multi(sheet, &columns, &ascending, &candidates, &[], Vec::new()),
                compared_order(&store, sheet, &columns, &ascending, &candidates),
                "keys {columns:?}, ascending {ascending:?}, shuffled candidates"
            );
            assert_eq!(
                store.sort_rows_multi(sheet, &columns, &ascending, &[], &[], Vec::new()),
                compared_order(&store, sheet, &columns, &ascending, &all_rows),
                "keys {columns:?}, ascending {ascending:?}, all rows"
            );
            assert_eq!(
                store.sort_rows(
                    SheetHandle::from_raw(sheet),
                    columns[0] as usize,
                    ascending[0] != 0
                ),
                compared_order(&store, sheet, &columns[..1], &ascending[..1], &all_rows),
                "one key {}, ascending {}",
                columns[0],
                ascending[0]
            );
        }
    }

    #[test]
    fn a_stored_nan_sorts_after_every_other_number() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 4);
        for (row, value) in [f64::NAN, f64::INFINITY, 1.0, f64::NEG_INFINITY]
            .into_iter()
            .enumerate()
        {
            store.set_number(sheet, row, 0, value, 0);
        }
        store.set_string(sheet, 3, 0, "text", 0);
        assert_eq!(
            store.sort_rows(SheetHandle::from_raw(sheet), 0, true),
            vec![2, 1, 0, 3]
        );
        assert_eq!(
            store.sort_rows(SheetHandle::from_raw(sheet), 0, false),
            vec![3, 0, 1, 2]
        );
    }

    #[test]
    fn number_columns_sort_by_value_then_row_in_both_directions() {
        // Below the radix threshold, so the comparison path sorts.
        let values = [2.0, -0.0, 0.0, -3.5, 2.0, 1e-300];
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, values.len());
        for (row, &value) in values.iter().enumerate() {
            store.set_number(sheet, row, 0, value, 0);
        }
        assert_eq!(
            store.sort_rows(SheetHandle::from_raw(sheet), 0, true),
            vec![3, 1, 2, 5, 0, 4]
        );
        assert_eq!(
            store.sort_rows(SheetHandle::from_raw(sheet), 0, false),
            vec![0, 4, 5, 1, 2, 3]
        );
    }
}
