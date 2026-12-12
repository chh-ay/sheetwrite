//! Pivot tables of the full engine: the definitions the host sends, their
//! caches, and the output each one spills from its anchor.
//!
//! The output is spill state owned by the anchor and never a formula entry,
//! so pivots stay out of formula sources, snapshots, `ISFORMULA` and
//! transfer. Core keeps the definitions and sends them again after a
//! transfer; the caches then rebuild.
//!
//! Each recompute pass records the source rows it changed (see
//! [`CellStore::capture_pivot_changes`]); after the pass,
//! [`CellStore::settle_pivots`] updates those rows in the caches, writes the
//! changed output cells and recomputes the formulas that read them.

use std::collections::BTreeMap;

use rustc_hash::{FxHashMap, FxHashSet};
use wasm_bindgen::prelude::*;

use super::measures::MeasureValue;
use super::model_layout::LaidOutPivot;
use super::model_source::ModelSource;
use super::pivot_output::{attempt_cut, shift_anchor, OutputPlacement, ShiftAxis};
use super::relationships::ColumnRef;
use super::CellStore;
use crate::calc::shift_range;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::{calculated_slot, settled_cell_value};
use crate::formula_slots::{FormulaStore, FormulaWork};
use crate::graph::{DirtyRect, DirtySeeds};
use crate::pivot::{
    source_fields, Aggregation, CellArea, CellPath, Collapsed, DateFilter, ItemName, ItemOrder,
    LabelFilter, LevelOptions, OutputOptions, PivotCache, PivotDefinition, PivotFilter,
    PivotLayout, PivotSource, PivotValue, ValueFilter, ValueRule, ValueSort, CALC_FIELD_BASE,
    GROUP_FIELD_BASE,
};
use crate::pivot_calc::CalculatedField;
use crate::pivot_grouping::{DatePart, FieldGroup, GroupBounds, GroupRule, ItemGroup};
use crate::pivot_show_as::{BaseItem, BaseLevel, ShowAs};
use crate::sheet::SheetData;
use crate::spill::SpillRange;
use crate::tables::{Table, TableColumn};
use crate::types::{AbsCellKey, CellKey, FormulaError, StringStorage, Value, KIND_EMPTY};

mod payload;

/// Value field whose field slot names a measure ID in the string payload.
const MEASURE_VALUE_CODE: u32 = 7;

/// Pivots one sheet may hold; a payload with more is malformed. Core's
/// workbook pivot bound is lower.
const MAX_PIVOTS_PER_SHEET: usize = 1_024;

/// Pivot output that keeps changing its own source after this many rounds
/// is a cycle and shows `#CYCLE!`.
const MAX_SETTLE_ROUNDS: usize = 32;

const SOURCE_RANGE: u32 = 0;
const SOURCE_TABLE: u32 = 1;
const SOURCE_INVALID: u32 = 2;
const SOURCE_MODEL: u32 = 3;

/// Most fields of a model source; twin of `MAX_PIVOT_FIELD_ENTRIES` in
/// `packages/core/src/pivot.ts`.
const MAX_MODEL_FIELDS: usize = 256;
/// Unused bound slots after a table id, and after the absent-string slot of
/// an invalid source, so every source takes the slots of a range (sheet,
/// r0, c0, r1, c1). Twins of `TABLE_SOURCE_PADDING` and
/// `INVALID_SOURCE_PADDING` in `packages/core/src/pivot.ts`.
const TABLE_SOURCE_PADDING: usize = 4;
const INVALID_SOURCE_PADDING: usize = 4;

/// Numbers per pivot in a `pivotStatus` record; twin of
/// `PIVOT_STATUS_STRIDE` in `packages/core/src/store/pivot-status.ts`.
pub(super) const STATUS_STRIDE: usize = 8;

const FILTER_NULL: u32 = 0;
const FILTER_NUMBER: u32 = 1;
const FILTER_TEXT: u32 = 2;
const FILTER_BOOL: u32 = 3;

const SORT_ROWS: u32 = 0;
const SORT_COLUMNS: u32 = 1;

const FLAG_ROW_TOTALS: u32 = 1;
const FLAG_COLUMN_TOTALS: u32 = 1 << 1;

/// Bits of the output options' flags.
const OUTPUT_VALUES_ON_ROWS: u32 = 1;
const OUTPUT_FIELD_HEADERS: u32 = 1 << 1;
const OUTPUT_REPORT_FILTER_ROWS: u32 = 1 << 2;

/// Numbers per item in the wire format, used to bound counts before
/// allocating for them.
const VALUE_NUMBERS: usize = 3;
const FILTER_NUMBERS: usize = 2;
const FILTER_VALUE_NUMBERS: usize = 2;
const SORT_NUMBERS: usize = 3;
const LABEL_FILTER_NUMBERS: usize = 6;
const VALUE_FILTER_NUMBERS: usize = 5;
/// A grouping's fewest numbers: base field, kind, name, then its rule.
const GROUP_NUMBERS: usize = 4;
const CALCULATED_NUMBERS: usize = 2;
const SHOW_AS_NUMBERS: usize = 5;
const VALUE_SORT_NUMBERS: usize = 5;
const DATE_FILTER_NUMBERS: usize = 3;

/// Grouping kinds on the wire.
const GROUP_DATES: u32 = 0;
const GROUP_NUMBERS_KIND: u32 = 1;
const GROUP_ITEMS: u32 = 2;

/// Base item kinds of Show Values As on the wire.
const BASE_ITEM_NONE: u32 = 0;
const BASE_ITEM_VALUE: u32 = 1;
const BASE_ITEM_PREVIOUS: u32 = 2;
const BASE_ITEM_NEXT: u32 = 3;
const FIELD_NAME_NUMBERS: usize = 2;
const ITEM_NAME_NUMBERS: usize = 4;
const COLLAPSED_NUMBERS: usize = 3;
/// Numbers of a manual item order before its items: field and item count.
const ITEM_ORDER_NUMBERS: usize = 2;
/// `pivotQuery`'s questions: what a cell is, Show Details' rows, +/- buttons.
const QUERY_CELL_PATH: u32 = 0;
const QUERY_DETAIL_ROWS: u32 = 1;
const QUERY_EXPAND_BUTTONS: u32 = 2;
/// The values of a calculated column, by its position `at[0]` among the
/// calculated columns; the sheet and the pivot index are not read.
const QUERY_CALCULATED_COLUMN: u32 = 3;

/// The wire value of a value field without a custom name, and of any other
/// absent text.
const NO_NAME: f64 = -1.0;

/// Where a pivot reads its source rows.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum SourceRef {
    /// Inclusive rows and columns; the first row holds the headers.
    Range {
        sheet: usize,
        rows: (u32, u32),
        columns: (u32, u32),
    },
    Table(String),
    Model {
        table: String,
        fields: Vec<ColumnRef>,
    },
    Invalid,
}

/// One decoded pivot definition: where it reads and writes on the workbook,
/// plus the fields and options its cache builds from.
#[derive(Clone, Debug, PartialEq)]
struct SheetPivot {
    id: String,
    source: SourceRef,
    anchor: CellKey,
    definition: PivotDefinition,
}

/// Reads one sheet's packed definitions; see `setPivots`.
struct Payload<'a> {
    numbers: &'a [f64],
    strings: &'a [String],
    at: usize,
}

/// The slot as a string or field index; `None` for a negative, fractional or
/// oversized number.
fn as_index(number: f64) -> Option<u32> {
    (number >= 0.0 && number.fract() == 0.0 && number <= f64::from(u32::MAX))
        .then_some(number as u32)
}

/// The cells a pivot reads and, for a table, its column names.
struct PivotSourceArea<'a> {
    rect: SourceRect,
    names: Option<&'a [TableColumn]>,
}

fn decode_definitions(numbers: &[f64], strings: &[String]) -> Option<Vec<SheetPivot>> {
    let mut payload = Payload {
        numbers,
        strings,
        at: 0,
    };
    let mut definitions = Vec::new();
    while payload.at < numbers.len() {
        if definitions.len() == MAX_PIVOTS_PER_SHEET {
            return None;
        }
        definitions.push(payload.definition()?);
    }
    let mut ids = FxHashSet::default();
    definitions
        .iter()
        .all(|definition| ids.insert(definition.id.as_str()))
        .then_some(definitions)
}

/// The `sheet` of a stored table's [`SourceRect`], which is on no sheet.
const NO_SHEET: usize = usize::MAX;

/// The source cells a cache was built from: an optional header row, then
/// `rows` data rows from `first`, over `columns` columns from `col_start`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SourceRect {
    sheet: usize,
    header: Option<u32>,
    first: u32,
    rows: u32,
    col_start: u32,
    columns: u32,
}

impl SourceRect {
    pub(super) fn table(table: &Table) -> Self {
        let first = table.row_start + u32::from(table.header_row);
        let end = table.row_end + 1 - u32::from(table.totals_row);
        Self {
            sheet: table.sheet as usize,
            header: table.header_row.then_some(table.row_start),
            first,
            rows: end.saturating_sub(first),
            col_start: table.col_start,
            columns: table.col_end - table.col_start + 1,
        }
    }

    /// The rows of a stored table, which are on no sheet: no pass changes
    /// them, so a pivot over one rebuilds only when the store replaces it.
    pub(super) const fn stored(rows: u32, columns: u32) -> Self {
        Self {
            sheet: NO_SHEET,
            header: None,
            first: 0,
            rows,
            col_start: 0,
            columns,
        }
    }

    fn bounds(self) -> Option<DirtyRect> {
        let top = self.header.unwrap_or(self.first);
        let bottom = (self.first + self.rows).checked_sub(1)?.max(top);
        DirtyRect::new(
            top as usize,
            self.col_start as usize,
            bottom as usize,
            (self.col_start + self.columns - 1) as usize,
        )
    }

    fn meets(self, range: SpillRange) -> bool {
        self.bounds().is_some_and(|bounds| {
            bounds.intersects(DirtyRect {
                row_start: range.anchor.0,
                col_start: range.anchor.1,
                row_end: range.row_end,
                col_end: range.col_end,
            })
        })
    }

    const fn holds_col(self, column: u32) -> bool {
        column >= self.col_start && column - self.col_start < self.columns
    }

    /// Records that the cell at `(row, column)` changed.
    fn touch(self, (row, column): CellKey, pending: &mut Pending) {
        if !self.holds_col(column) {
            return;
        }
        if self.header == Some(row) {
            pending.headers = true;
        } else if row >= self.first && row - self.first < self.rows {
            pending.rows.push(row - self.first);
        }
    }

    /// Records that every cell of `rect` changed.
    fn touch_rect(self, rect: DirtyRect, pending: &mut Pending) {
        let cols_end = self.col_start + self.columns - 1;
        if rect.col_end < self.col_start || rect.col_start > cols_end {
            return;
        }
        if self
            .header
            .is_some_and(|header| rect.row_start <= header && header <= rect.row_end)
        {
            pending.headers = true;
        }
        let Some(last) = (self.first + self.rows).checked_sub(1) else {
            return;
        };
        let start = rect.row_start.max(self.first);
        let end = rect.row_end.min(last);
        if start <= end {
            pending.rows.extend(start - self.first..=end - self.first);
        }
    }
}

/// One source as the cache reads it: settled cell values below the header.
struct StoreSource<'a> {
    /// `None` for a stored table, which only a model source reads.
    sheet: Option<&'a SheetData>,
    strings: &'a StringStorage,
    slots: &'a FormulaStore,
    rect: SourceRect,
    /// A table's column names, which are its field names.
    names: Option<&'a [TableColumn]>,
    model: Option<ModelSource<'a>>,
}

impl PivotSource for StoreSource<'_> {
    fn rows(&self) -> usize {
        self.rect.rows as usize + self.model.as_ref().map_or(0, ModelSource::item_rows)
    }

    fn width(&self) -> usize {
        self.model
            .as_ref()
            .map_or(self.rect.columns as usize, ModelSource::width)
    }

    fn header(&self, field: usize) -> Value {
        if let Some(model) = &self.model {
            return model.header(field);
        }
        if let Some(names) = self.names {
            return names
                .get(field)
                .map_or(Value::Blank, |column| Value::text(column.name.as_str()));
        }
        let (Some(sheet), Some(row)) = (self.sheet, self.rect.header) else {
            return Value::Blank;
        };
        settled_cell_value(
            sheet,
            self.strings,
            row as usize,
            self.rect.col_start as usize + field,
            self.slots,
        )
    }

    fn value(&self, row: usize, field: usize) -> Value {
        if let Some(model) = &self.model {
            return model.value(row, field);
        }
        let Some(sheet) = self.sheet else {
            return Value::Blank;
        };
        settled_cell_value(
            sheet,
            self.strings,
            self.rect.first as usize + row,
            self.rect.col_start as usize + field,
            self.slots,
        )
    }
}

/// Work a pivot owes since its last update.
#[derive(Default)]
struct Pending {
    rebuild: bool,
    headers: bool,
    /// Its output was cut, or a blocker of its attempt changed.
    readmit: bool,
    /// The definition's row filters changed and its cache has the old ones.
    refilter: bool,
    /// Changed source data rows, unsorted, possibly repeated.
    rows: Vec<u32>,
}

/// What [`Pending::apply`] did to a kept cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CacheUpdate {
    /// The cache has to be built again.
    Rebuild,
    /// The cache took the work; `regrouped` when a row moved to other
    /// groups, or the groups or filters changed.
    Updated { regrouped: bool },
}

impl Pending {
    const fn is_empty(&self) -> bool {
        !self.rebuild && !self.headers && !self.readmit && !self.refilter && self.rows.is_empty()
    }

    /// Brings the `kept` cache, built for `definition` over the same source
    /// bounds, up to date with this work on `source`. It has to be built
    /// again when value filters and automatic grouping bounds depend on the
    /// whole source, a calculated field resolves its names against the
    /// headers, and a cache may fail to take its new filters.
    fn apply(
        &mut self,
        kept: Option<&mut PivotCache>,
        definition: &PivotDefinition,
        source: &impl PivotSource,
    ) -> CacheUpdate {
        let Some(cache) = kept else {
            return CacheUpdate::Rebuild;
        };
        if self.rebuild || definition.rebuilds_on_edit(self.headers) {
            return CacheUpdate::Rebuild;
        }
        if self.headers {
            cache.update_headers(source);
        }
        if self.refilter && !cache.refilter(definition, source) {
            return CacheUpdate::Rebuild;
        }
        self.rows.sort_unstable();
        self.rows.dedup();
        let moved = cache.update_rows(&self.rows, source);
        CacheUpdate::Updated {
            regrouped: moved || self.headers || self.refilter,
        }
    }

    /// Marks the work done, keeping the row buffer's capacity for the next
    /// pass.
    fn clear(&mut self) {
        self.rebuild = false;
        self.headers = false;
        self.readmit = false;
        self.refilter = false;
        self.rows.clear();
    }
}

struct Pivot {
    /// The definition as the sheet sent it, with its id, source and anchor.
    saved: SheetPivot,
    /// `None` until built, and after a source error, a failed build, a
    /// cycle, or while its anchor collides with another pivot's.
    cache: Option<PivotCache>,
    /// The source the cache holds.
    source: Option<SourceRect>,
    /// Every table rectangle a model pivot reads, base table first. Edits in
    /// them rebuild it, and output over any of them shows `#SPILL!`. No key
    /// index or row map is kept.
    related: Option<Box<[SourceRect]>>,
    /// The layout of the installed output.
    layout: Option<PivotLayout>,
    error: Option<FormulaError>,
    /// The output range last attempted, installed or blocked.
    attempt: Option<SpillRange>,
    pending: Pending,
}

// The registry's `Vec<Pivot>` keeps spare slots, so every byte here is
// retained several times over per sheet with pivots. Only the shipped
// target is pinned: native test builds carry test-only fields.
#[cfg(target_arch = "wasm32")]
assert_size!(Pivot, 1300);

impl Pivot {
    /// Whether `next` changes only the row filters of this pivot, so its
    /// cache can take them with [`PivotCache::refilter`]. Value filters rank
    /// every item, so a pivot with them is rebuilt, and so is a cache that
    /// groups few rows, which builds faster than the refilter pass.
    fn refilters_to(&self, next: &SheetPivot) -> bool {
        self.saved.source == next.source
            && self.saved.anchor == next.anchor
            && next.definition.value_filters.is_empty()
            && self
                .cache
                .as_ref()
                .is_some_and(|cache| !cache.groups_few_rows())
            && self.saved.definition.same_but_row_filters(&next.definition)
    }

    fn new(saved: SheetPivot) -> Self {
        Self {
            saved,
            cache: None,
            source: None,
            related: None,
            layout: None,
            error: None,
            attempt: None,
            pending: Pending {
                rebuild: true,
                ..Pending::default()
            },
        }
    }

    /// Heap bytes the pivot owns; the `Vec<Pivot>` slot is counted by the
    /// registry.
    fn heap_bytes(&self) -> usize {
        let saved = &self.saved;
        let table = match &saved.source {
            SourceRef::Table(id) => id.capacity(),
            SourceRef::Model { table, fields } => {
                table.capacity()
                    + fields.capacity() * size_of::<ColumnRef>()
                    + fields
                        .iter()
                        .map(|field| field.table.capacity() + field.column.capacity())
                        .sum::<usize>()
            }
            SourceRef::Range { .. } | SourceRef::Invalid => 0,
        };
        saved.id.capacity()
            + table
            + saved.definition.retained_bytes()
            + self.cache.as_ref().map_or(0, PivotCache::retained_bytes)
            + self.layout.as_ref().map_or(0, PivotLayout::retained_bytes)
            + self.pending.rows.capacity() * size_of::<u32>()
            + self
                .related
                .as_ref()
                .map_or(0, |rects| rects.len() * size_of::<SourceRect>())
    }
}

/// Where a pivot reads and writes, for the overlap check.
#[derive(Clone, Copy)]
struct Footprint {
    owner: usize,
    source: Option<SourceRect>,
    attempt: Option<SpillRange>,
}

/// Every pivot of the workbook by owning sheet, in the order the host sent
/// them.
#[derive(Default)]
pub(crate) struct PivotRegistry {
    sheets: BTreeMap<usize, Vec<Pivot>>,
    /// Scratch buffers each update pass refills, so a recompute does not
    /// allocate: every pivot's footprint in registry order, and the anchor
    /// counts of one sheet.
    footprints: Vec<Footprint>,
    anchor_counts: FxHashMap<CellKey, usize>,
}

impl PivotRegistry {
    pub(crate) fn retained_bytes(&self) -> usize {
        // A B-tree entry costs its key and value plus a share of the node.
        const BTREE_ENTRY_OVERHEAD: usize = 8;
        let scratch = self.footprints.capacity() * size_of::<Footprint>()
            + self.anchor_counts.capacity() * size_of::<(CellKey, usize)>();
        size_of::<Self>()
            + scratch
            + self
                .sheets
                .values()
                .map(|pivots| {
                    size_of::<usize>()
                        + size_of::<Vec<Pivot>>()
                        + BTREE_ENTRY_OVERHEAD
                        + pivots.capacity() * size_of::<Pivot>()
                        + pivots.iter().map(Pivot::heap_bytes).sum::<usize>()
                })
                .sum::<usize>()
    }

    fn pivots_mut(&mut self) -> impl Iterator<Item = &mut Pivot> {
        self.sheets.values_mut().flatten()
    }

    /// Whether no pivot owes work, so an update pass has nothing to do.
    fn is_idle(&self) -> bool {
        self.sheets
            .values()
            .flatten()
            .all(|pivot| pivot.pending.is_empty())
    }

    fn refresh_footprints(&mut self) {
        self.footprints.clear();
        self.footprints
            .extend(self.sheets.iter().flat_map(|(&owner, pivots)| {
                pivots.iter().map(move |pivot| Footprint {
                    owner,
                    source: pivot.source,
                    attempt: pivot.attempt,
                })
            }));
    }
}

/// Whether the output `range` of pivot `index` meets its own source or the
/// source of a pivot that feeds it, directly or through other pivots.
fn meets_upstream_source(footprints: &[Footprint], index: usize, range: SpillRange) -> bool {
    let owner = footprints[index].owner;
    let mut upstream = vec![index];
    let mut seen = vec![false; footprints.len()];
    seen[index] = true;
    let mut next = 0;
    while let Some(&current) = upstream.get(next) {
        next += 1;
        let Some(source) = footprints[current].source else {
            continue;
        };
        if source.sheet == owner && source.meets(range) {
            return true;
        }
        for (other, footprint) in footprints.iter().enumerate() {
            if !seen[other]
                && footprint.owner == source.sheet
                && footprint
                    .attempt
                    .is_some_and(|attempt| source.meets(attempt))
            {
                seen[other] = true;
                upstream.push(other);
            }
        }
    }
    false
}

/// The names and types of a pivot's source fields, for the field list.
#[wasm_bindgen]
#[derive(Debug)]
pub struct PivotFields {
    names: Vec<String>,
    types: Vec<u8>,
    date_groups: Vec<u8>,
}

#[wasm_bindgen]
impl PivotFields {
    /// Surrenders the field names: header text, or `ColumnN` for a blank
    /// header. The list keeps an empty buffer afterwards.
    #[wasm_bindgen(js_name = takeNames)]
    pub fn take_names(&mut self) -> Vec<String> {
        std::mem::take(&mut self.names)
    }

    /// Surrenders the field types: 0 blank, 1 number, 2 text, 3 boolean,
    /// 4 mixed.
    #[wasm_bindgen(js_name = takeTypes)]
    pub fn take_types(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.types)
    }

    /// Surrenders each field's automatic date groups, the parts Excel
    /// groups a date field by when it goes to Rows or Columns: bit 4
    /// months, 5 quarters, 6 years; 0 for a field that is not all numbers.
    #[wasm_bindgen(js_name = takeDateGroups)]
    pub fn take_date_groups(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.date_groups)
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Replaces every pivot anchored on `sheet` with the packed definitions,
    /// concatenated per pivot: `[id, sourceKind, ...source, anchorRow,
    /// anchorCol, nRows, ...rowFields, nCols, ...colFields, nValues,
    /// ...(field, aggregation, name | -1), nFilters, ...(field, nValues,
    /// ...(kind, payload)), nSort, ...(axis, field, descending), flags]`.
    /// `source` takes five slots for kind 0 (range: `sourceSheet, r0, c0, r1,
    /// c1`), 1 (table: `tableId` and four unused slots) and 2 (invalid: an
    /// absent-string marker and four unused slots). Kind 3 (model) is
    /// `tableId, nFields, ...(table, column)`. A value field with aggregation
    /// 7 shows a measure: its field slot is the text slot of the measure id.
    /// Text slots index `strings`. A pivot whose definition did not change
    /// keeps its cache. Output appears at the next recalculation. Returns
    /// `false`, changing nothing, for a malformed payload or a dead sheet.
    #[wasm_bindgen(js_name = setPivots)]
    pub fn set_pivots(&mut self, sheet: usize, numbers: &[f64], strings: Vec<String>) -> bool {
        if !self.sheet_alive.get(sheet).copied().unwrap_or(false) {
            return false;
        }
        let Some(definitions) = decode_definitions(numbers, &strings) else {
            return false;
        };
        if definitions.is_empty() && self.pivots.is_none() {
            return true;
        }

        let mut registry = self.pivots.take().unwrap_or_default();
        let mut previous: Vec<Option<Pivot>> = registry
            .sheets
            .remove(&sheet)
            .unwrap_or_default()
            .into_iter()
            .map(Some)
            .collect();
        let mut next = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let kept = previous
                .iter_mut()
                .find(|slot| {
                    slot.as_ref()
                        .is_some_and(|pivot| pivot.saved.id == definition.id)
                })
                .and_then(Option::take);
            match kept {
                Some(pivot) if pivot.saved == definition => next.push(pivot),
                // A slicer click: the cache takes the new filters and moves
                // only the rows they add or drop.
                Some(mut pivot) if pivot.refilters_to(&definition) => {
                    pivot.saved = definition;
                    pivot.pending.refilter = true;
                    self.sheets[sheet]
                        .formulas
                        .mark_cell_dirty(pivot.saved.anchor);
                    next.push(pivot);
                }
                replaced => {
                    self.remove_moved_pivot_output(sheet, replaced, definition.anchor);
                    let data = &mut self.sheets[sheet];
                    data.formulas.mark_cell_dirty(definition.anchor);
                    next.push(Pivot::new(definition));
                }
            }
        }
        for removed in previous.into_iter().flatten() {
            self.remove_pivot_output(sheet, removed.saved.anchor);
        }

        if !next.is_empty() {
            registry.sheets.insert(sheet, next);
        }
        self.pivots = (!registry.sheets.is_empty()).then_some(registry);
        true
    }

    /// One record per pivot of `sheet`, in the order sent: `[error (0 ok,
    /// else error slot + 1), rowStart, colStart, rows, cols, headerRows,
    /// labelCols, pageRows]`. `headerRows` counts every row above the first
    /// data row, the `pageRows` report filter rows (and the blank row below
    /// them) first. A pivot with an error covers only its anchor, which
    /// shows the error, or nothing (0 × 0) when a source value or formula
    /// holds the anchor: that cell belongs to the user.
    #[wasm_bindgen(js_name = pivotStatus)]
    pub fn pivot_status(&self, sheet: usize) -> Vec<u32> {
        // Only the pivot family fills the registry, so an empty one answers
        // without it.
        if self.pivots.is_none() {
            return Vec::new();
        }
        self.pivot_status_family(sheet)
    }

    /// One `[rowEnd, colEnd]` pair per pivot of `sheet`, in the order sent:
    /// the exclusive end of the output range last attempted, installed or
    /// blocked, or `[0, 0]` without one. Core grows a spreadsheet to it when
    /// the output runs past the sheet's last row or column.
    #[wasm_bindgen(js_name = pivotExtents)]
    pub fn pivot_extents(&self, sheet: usize) -> Vec<u32> {
        let Some(pivots) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet))
        else {
            return Vec::new();
        };
        pivots
            .iter()
            .flat_map(|pivot| match pivot.attempt {
                Some(range) => [range.row_end + 1, range.col_end + 1],
                None => [0, 0],
            })
            .collect()
    }

    /// The fields of pivot `index` on `sheet`; empty while its source is
    /// invalid.
    #[wasm_bindgen(js_name = pivotFields)]
    pub fn pivot_fields(&self, sheet: usize, index: usize) -> PivotFields {
        if self.pivots.is_none() {
            return PivotFields {
                names: Vec::new(),
                types: Vec::new(),
                date_groups: Vec::new(),
            };
        }
        self.pivot_fields_family(sheet, index)
    }

    /// The output cells of pivot `index` on `sheet`, in row-major order; empty
    /// while the pivot has no layout. It serves the pivots that place no
    /// output: those of a dashboard and the chart copies of a worksheet pivot.
    #[wasm_bindgen(js_name = pivotOutput)]
    pub fn pivot_output(&self, sheet: usize, index: usize) -> PivotOutput {
        if self.pivots.is_none() {
            return PivotOutput::default();
        }
        self.pivot_output_family(sheet, index)
    }

    /// The axis depth of each data row `start..end` of pivot `index` on
    /// `sheet`, counted from the first row below the header rows: 0 for the
    /// grand total, `n` for a group of the `n`th row field. A compact layout
    /// shows every row field's labels in one column; the depth names the
    /// field whose number format a label takes. Stops at the last data row;
    /// empty while the pivot has no layout.
    #[wasm_bindgen(js_name = pivotRowDepths)]
    pub fn pivot_row_depths(
        &self,
        sheet: usize,
        index: usize,
        start: usize,
        end: usize,
    ) -> Vec<u32> {
        if self.pivots.is_none() {
            return Vec::new();
        }
        self.pivot_row_depths_family(sheet, index, start, end)
    }

    /// One of core's in-grid questions about pivot `index` on `sheet`, as a
    /// `PivotOutput`'s cells, by `query`, with `at` its two numbers:
    /// `QUERY_CELL_PATH` (what output cell `at` is; see `pivot_cell_path`),
    /// `QUERY_DETAIL_ROWS` (the source rows behind value cell `at`; see
    /// `pivot_detail_rows`) or `QUERY_EXPAND_BUTTONS` (the +/- buttons in
    /// output rows `at[0]..at[1]`; see `pivot_expand_buttons`), or
    /// `QUERY_CALCULATED_COLUMN` (the values of calculated column `at[0]`,
    /// which need the DAX family; see `calculated_column_output`).
    /// One export in the pivot family answers all four. No cells for another
    /// query, for `at` without two numbers, or while the pivot has no layout.
    #[wasm_bindgen(js_name = pivotQuery)]
    pub fn pivot_query(&self, sheet: usize, index: usize, query: u32, at: &[u32]) -> PivotOutput {
        let (Some(&first), Some(&second)) = (at.first(), at.get(1)) else {
            return PivotOutput::default();
        };
        if self.pivots.is_none() && query != QUERY_CALCULATED_COLUMN {
            return PivotOutput::default();
        }
        self.pivot_query_family(sheet, index, query, (first as usize, second as usize))
    }
}

/// The pivot family's bodies of the queries above: entries of its module.
impl CellStore {
    #[inline(never)]
    fn pivot_status_family(&self, sheet: usize) -> Vec<u32> {
        let Some(pivots) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet))
        else {
            return Vec::new();
        };
        let data = &self.sheets[sheet];
        let mut status = Vec::with_capacity(pivots.len() * STATUS_STRIDE);
        for pivot in pivots {
            let (row, column) = pivot.saved.anchor;
            let record: [u32; STATUS_STRIDE] = match (pivot.error, &pivot.layout) {
                (Some(error), _) => {
                    let user_anchor = data.formulas.contains((row, column))
                        || (data.cells.contains_cell(row as usize, column as usize)
                            && data
                                .cells
                                .source_kind_at(data.cells.index(row as usize, column as usize))
                                != KIND_EMPTY);
                    let size = u32::from(!user_anchor);
                    [error.slot() as u32 + 1, row, column, size, size, 0, 0, 0]
                }
                (None, Some(layout)) => [
                    0,
                    row,
                    column,
                    layout.rows as u32,
                    layout.columns as u32,
                    layout.header_rows as u32,
                    layout.label_cols as u32,
                    layout.page_rows as u32,
                ],
                (None, None) => [0, row, column, 0, 0, 0, 0, 0],
            };
            status.extend(record);
        }
        status
    }

    #[inline(never)]
    fn pivot_fields_family(&self, sheet: usize, index: usize) -> PivotFields {
        let fields = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))
            .and_then(|pivot| self.read_pivot_source(&pivot.saved.source).ok())
            .map(|source| source_fields(&source));
        fields.map_or_else(
            || PivotFields {
                names: Vec::new(),
                types: Vec::new(),
                date_groups: Vec::new(),
            },
            |found| PivotFields {
                names: found.names,
                types: found.types,
                date_groups: found.date_groups,
            },
        )
    }

    #[inline(never)]
    fn pivot_output_family(&self, sheet: usize, index: usize) -> PivotOutput {
        let mut output = PivotOutput::default();
        let Some(pivot) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))
        else {
            return output;
        };
        let (Some(layout), Some(cache)) = (pivot.layout.as_ref(), pivot.cache.as_ref()) else {
            return output;
        };
        output.layout = [
            layout.rows,
            layout.columns,
            layout.header_rows,
            layout.label_cols,
            layout.page_rows,
        ]
        .map(|count| u32::try_from(count).unwrap_or(u32::MAX));
        let mut cells: Vec<Value> = (0..layout.rows * layout.columns)
            .map(|offset| cache.cell(layout, offset))
            .collect();
        // Measure slots are blank in the cache; their values are computed
        // here, as `update_pivot` computes them for placed output.
        let measures = match &pivot.saved.source {
            SourceRef::Model { table, fields } => {
                self.pivot_measure_cells(cache, layout, table, fields)
            }
            SourceRef::Range { .. } | SourceRef::Table(_) | SourceRef::Invalid => Vec::new(),
        };
        for MeasureValue { offset, value, .. } in measures {
            if let Some(cell) = cells.get_mut(offset) {
                *cell = value;
            }
        }
        for cell in &cells {
            output.push(cell);
        }
        output
    }

    #[inline(never)]
    fn pivot_row_depths_family(
        &self,
        sheet: usize,
        index: usize,
        start: usize,
        end: usize,
    ) -> Vec<u32> {
        let Some(pivot) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))
        else {
            return Vec::new();
        };
        let (Some(layout), Some(cache)) = (pivot.layout.as_ref(), pivot.cache.as_ref()) else {
            return Vec::new();
        };
        (start..end)
            .map_while(|row| cache.row_depth(layout, row))
            .collect()
    }

    #[inline(never)]
    fn pivot_query_family(
        &self,
        sheet: usize,
        index: usize,
        query: u32,
        (first, second): (usize, usize),
    ) -> PivotOutput {
        if query == QUERY_CELL_PATH {
            return self.pivot_cell_path(sheet, index, first, second);
        }
        if query == QUERY_CALCULATED_COLUMN {
            return self.calculated_column_output(first);
        }
        let words = if query == QUERY_DETAIL_ROWS {
            self.pivot_detail_rows(sheet, index, first, second)
        } else if query == QUERY_EXPAND_BUTTONS {
            self.pivot_expand_buttons(sheet, index, first, second)
        } else {
            Vec::new()
        };
        let mut output = PivotOutput::default();
        for word in words {
            output.push(&Value::Number(f64::from(word)));
        }
        output
    }

    /// What output cell (`row`, `column`), counted from the anchor, of pivot
    /// `index` on `sheet` is, as cells. First come the info words as
    /// numbers: area, slot + 1, field axis (0 none, 1 rows, 2 columns),
    /// field depth, page field + 1, row item count and column item count,
    /// then each row item's field and each column item's field, outermost
    /// first. The items' keys follow in the same order. Areas: 0 outside, 1
    /// report filter, 2 row caption, 3 column caption, 4 value caption, 5
    /// row label, 6 column label, 7 value, 8 blank.
    pub(crate) fn pivot_cell_path(
        &self,
        sheet: usize,
        index: usize,
        row: usize,
        column: usize,
    ) -> PivotOutput {
        let mut output = PivotOutput::default();
        if let Some((cache, layout)) = self.pivot_cache_layout(sheet, index) {
            output.push_cell_path(cache, &cache.cell_path(layout, row, column));
        }
        output
    }

    /// The source rows behind value cell (`row`, `column`) of pivot `index` on
    /// `sheet`, ascending, counted from the source's first data row (a model
    /// source's base table): Excel's Show Details. Empty for any other cell.
    pub(crate) fn pivot_detail_rows(
        &self,
        sheet: usize,
        index: usize,
        row: usize,
        column: usize,
    ) -> Vec<u32> {
        let Some((cache, layout)) = self.pivot_cache_layout(sheet, index) else {
            return Vec::new();
        };
        let path = cache.cell_path(layout, row, column);
        match (path.area, path.row_group, path.col_group) {
            (CellArea::Value, Some(row_group), Some(col_group)) => {
                cache.detail_rows((row_group, col_group))
            }
            _ => Vec::new(),
        }
    }

    /// Excel's +/- buttons of pivot `index` on `sheet` in its output rows
    /// `start..end`: `[row, column, collapsed, depth]` per button, counted from
    /// the anchor, `depth` that of the item's field.
    pub(crate) fn pivot_expand_buttons(
        &self,
        sheet: usize,
        index: usize,
        start: usize,
        end: usize,
    ) -> Vec<u32> {
        self.pivot_cache_layout(sheet, index)
            .map(|(cache, layout)| cache.expand_buttons(layout, start..end))
            .unwrap_or_default()
    }

    /// The cache and layout of pivot `index` on `sheet`, while it has both.
    fn pivot_cache_layout(
        &self,
        sheet: usize,
        index: usize,
    ) -> Option<(&PivotCache, &PivotLayout)> {
        let pivot = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))?;
        Some((pivot.cache.as_ref()?, pivot.layout.as_ref()?))
    }
}

/// The output cells of a pivot that places none in cells, in row-major order.
#[wasm_bindgen]
#[derive(Default)]
pub struct PivotOutput {
    kinds: Vec<u8>,
    numbers: Vec<f64>,
    texts: Vec<String>,
    layout: [u32; 5],
}

/// A summary: the lists hold one entry per output cell.
impl std::fmt::Debug for PivotOutput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PivotOutput")
            .field("cells", &self.kinds.len())
            .field("layout", &self.layout)
            .finish_non_exhaustive()
    }
}

impl PivotOutput {
    /// Pushes `path`'s info words, then its items' keys (see
    /// `CellStore::pivot_cell_path`).
    fn push_cell_path(&mut self, cache: &PivotCache, path: &CellPath) {
        let index = |value: Option<usize>| value.map_or(0, |at| at + 1);
        let (axis, depth) = match path.field {
            Some((true, depth)) => (1, depth as usize),
            Some((false, depth)) => (2, depth as usize),
            None => (0, 0),
        };
        let row_items = path
            .row_group
            .map(|group| cache.group_items(true, group))
            .unwrap_or_default();
        let col_items = path
            .col_group
            .map(|group| cache.group_items(false, group))
            .unwrap_or_default();
        let info = [
            path.area as usize,
            index(path.slot),
            axis,
            depth,
            index(path.page_field),
            row_items.len(),
            col_items.len(),
        ];
        let items = row_items.iter().chain(&col_items);
        for word in info
            .into_iter()
            .chain(items.clone().map(|(field, _)| *field))
        {
            self.push(&Value::Number(word as f64));
        }
        for (_, key) in items {
            self.push(key);
        }
    }

    /// Lists `value` as the next output cell.
    pub(super) fn push(&mut self, value: &Value) {
        let (kind, number) = match value {
            Value::Blank => (0, 0.0),
            Value::Number(number) => (1, *number),
            Value::Text(text) => {
                self.texts.push(text.to_string());
                (2, 0.0)
            }
            Value::Bool(flag) => (3, f64::from(u8::from(*flag))),
            Value::Error(error) => (4, error.slot() as f64),
        };
        self.kinds.push(kind);
        self.numbers.push(number);
    }
}

#[wasm_bindgen]
impl PivotOutput {
    /// Surrenders the cell kinds: 0 blank, 1 number, 2 text, 3 boolean,
    /// 4 error. The output keeps an empty buffer afterwards.
    #[wasm_bindgen(js_name = takeKinds)]
    pub fn take_kinds(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.kinds)
    }

    /// Surrenders, per cell, the number, the boolean as 0 or 1, or the error
    /// slot.
    #[wasm_bindgen(js_name = takeNumbers)]
    pub fn take_numbers(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.numbers)
    }

    /// Surrenders the text cells, in order.
    #[wasm_bindgen(js_name = takeTexts)]
    pub fn take_texts(&mut self) -> Vec<String> {
        std::mem::take(&mut self.texts)
    }

    /// `[rows, columns, headerRows, labelCols, pageRows]` of the output; zeros
    /// without a layout.
    #[wasm_bindgen(js_name = layout)]
    #[must_use]
    pub fn layout(&self) -> Vec<u32> {
        self.layout.to_vec()
    }
}

impl CellStore {
    fn read_pivot_source<'a>(
        &'a self,
        source: &'a SourceRef,
    ) -> Result<StoreSource<'a>, FormulaError> {
        let PivotSourceArea { rect, names } = self.resolve_pivot_source(source)?;
        let model = match source {
            SourceRef::Model { table, fields } => Some(ModelSource::build(self, table, fields)?),
            SourceRef::Range { .. } | SourceRef::Table(_) | SourceRef::Invalid => None,
        };
        Ok(StoreSource {
            sheet: self.sheets.get(rect.sheet),
            strings: &self.strings,
            slots: &self.formula_slots,
            rect,
            names,
            model,
        })
    }

    fn resolve_pivot_source(
        &self,
        source: &SourceRef,
    ) -> Result<PivotSourceArea<'_>, FormulaError> {
        match source {
            SourceRef::Range {
                sheet,
                rows,
                columns,
            } => {
                let data = self
                    .sheets
                    .get(*sheet)
                    .filter(|_| self.sheet_alive.get(*sheet).copied().unwrap_or(false))
                    .ok_or(FormulaError::Ref)?;
                if rows.1 as usize >= data.cells.row_count()
                    || columns.1 as usize >= data.cells.n_cols()
                {
                    return Err(FormulaError::Ref);
                }
                Ok(PivotSourceArea {
                    rect: SourceRect {
                        sheet: *sheet,
                        header: Some(rows.0),
                        first: rows.0 + 1,
                        rows: rows.1 - rows.0,
                        col_start: columns.0,
                        columns: columns.1 - columns.0 + 1,
                    },
                    names: None,
                })
            }
            SourceRef::Table(id) => {
                let table = self.table_by_id(id).ok_or(FormulaError::Ref)?;
                Ok(PivotSourceArea {
                    rect: SourceRect::table(table),
                    names: Some(&table.columns),
                })
            }
            SourceRef::Model { table: id, .. } => {
                if let Some(table) = self.table_by_id(id) {
                    return Ok(PivotSourceArea {
                        rect: SourceRect::table(table),
                        names: Some(&table.columns),
                    });
                }
                let (_, stored) = self.stored_table(id).ok_or(FormulaError::Ref)?;
                Ok(PivotSourceArea {
                    rect: SourceRect::stored(stored.rows, u32_from_usize(stored.columns.len())),
                    names: None,
                })
            }
            SourceRef::Invalid => Err(FormulaError::Ref),
        }
    }

    /// Records, before a pass clears the dirty state of `sheets`, the source
    /// rows each pivot must update (cells written or recalculated in the
    /// pass, including the formula results in `affected`), and whether a
    /// change inside its output range means its output must be placed again.
    pub(crate) fn capture_pivot_changes<I>(&mut self, sheets: I, affected: Option<&FormulaWork>)
    where
        I: IntoIterator<Item = usize> + Clone,
    {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return;
        };
        let finished = |sheet: usize| sheets.clone().into_iter().any(|done| done == sheet);
        let changes = PassChanges {
            sheets: &self.sheets,
            slots: &self.formula_slots,
            affected,
        };

        for (&owner, pivots) in &mut registry.sheets {
            for pivot in pivots {
                capture_pivot_change(pivot, owner, changes, &finished);
            }
        }
    }

    /// Updates every pivot with pending changes and recomputes the formulas
    /// that read changed output, round by round, until nothing changes.
    /// Pending changes wait, recorded, while the pivot family is not resident.
    pub(crate) fn settle_pivots(&mut self) {
        if self.pivots.as_deref().is_none_or(PivotRegistry::is_idle)
            || !crate::families::is_resident(crate::families::Module::Pivot)
        {
            return;
        }
        self.settle_pivots_family();
    }

    /// The pivot family's entry: [`Self::settle_pivots`] once the family is
    /// resident. The `_family` suffix keeps wasm-opt from inlining it back.
    #[inline(never)]
    fn settle_pivots_family(&mut self) {
        for _ in 0..MAX_SETTLE_ROUNDS {
            let mut changed = self.update_pivots();
            if changed.is_empty() {
                return;
            }
            self.mark_pivot_data_readers_dirty(&mut changed);
            self.add_volatile_sheets(&mut changed);
            self.recompute_formulas(&changed);
        }

        // The output keeps changing its own sources: a cycle.
        let changed = self.show_pending_pivots_as_cycles();
        self.recompute_formulas(&changed);

        let pivots = self.pivots.as_deref_mut().into_iter();
        for pivot in pivots.flat_map(PivotRegistry::pivots_mut) {
            // A stale cache rebuilds at the pivot's next source change.
            if !pivot.pending.is_empty() {
                pivot.pending.clear();
                pivot.cache = None;
            }
        }
    }

    /// Removes the output of `replaced` when its new definition moves it to
    /// `anchor`; otherwise the old cells stay behind.
    fn remove_moved_pivot_output(
        &mut self,
        sheet: usize,
        replaced: Option<Pivot>,
        anchor: CellKey,
    ) {
        if let Some(old) = replaced.filter(|old| old.saved.anchor != anchor) {
            self.remove_pivot_output(sheet, old.saved.anchor);
        }
    }

    /// Adds to `changed` every sheet with a volatile formula: one can reach
    /// changed output through OFFSET or INDIRECT, so it recalculates too.
    fn add_volatile_sheets(&self, changed: &mut Vec<usize>) {
        for (sheet, data) in self.sheets.iter().enumerate() {
            if data.formulas.has_volatile() && !changed.contains(&sheet) {
                changed.push(sheet);
            }
        }
    }

    /// Shows #CYCLE! in each pivot whose output still changes its own
    /// sources after the last settle round. Returns the sheets that changed.
    fn show_pending_pivots_as_cycles(&mut self) -> Vec<usize> {
        let mut changed = Vec::new();
        let Some(mut registry) = self.pivots.take() else {
            return changed;
        };
        let owned = registry
            .sheets
            .iter_mut()
            .flat_map(|(&owner, pivots)| pivots.iter_mut().map(move |pivot| (owner, pivot)));
        for (owner, pivot) in owned {
            if pivot.pending.is_empty() {
                continue;
            }
            pivot.pending.clear();
            pivot.cache = None;
            if self.show_pivot_error(owner, pivot, FormulaError::Cycle, None)
                && !changed.contains(&owner)
            {
                changed.push(owner);
            }
        }
        self.pivots = Some(registry);
        changed
    }

    /// Marks dirty the GETPIVOTDATA formulas that read a sheet in `changed`,
    /// whose pivot output changed, and adds their sheets to `changed`.
    /// GETPIVOTDATA reads output cells that no reference names, but its
    /// pivot reference is one of its reads, as in Excel, where it depends on
    /// its pivot instead of being volatile.
    fn mark_pivot_data_readers_dirty(&mut self, changed: &mut Vec<usize>) {
        let reads_changed = |sheet: u32| changed.contains(&(sheet as usize));
        let readers: Vec<AbsCellKey> = self
            .formula_slots
            .pivot_readers()
            .filter(|(_, entry)| {
                entry
                    .reads
                    .cells
                    .iter()
                    .any(|cell| reads_changed(cell.sheet))
                    || entry
                        .reads
                        .ranges
                        .iter()
                        .any(|range| reads_changed(range.sheet))
            })
            .map(|(key, _)| key)
            .collect();
        for key in readers {
            let sheet = key.sheet as usize;
            self.sheets[sheet].formulas.mark_cell_dirty(key.local());
            if !changed.contains(&sheet) {
                changed.push(sheet);
            }
        }
    }

    /// Updates each pivot with pending changes. Returns the sheets whose
    /// cells changed; those cells are marked dirty.
    fn update_pivots(&mut self) -> Vec<usize> {
        // Every change that needs output work marks a pivot pending, including
        // anchors that a structural edit moves together or apart.
        if self.pivots.as_deref().is_none_or(PivotRegistry::is_idle) {
            return Vec::new();
        }
        let Some(mut registry) = self.pivots.take() else {
            return Vec::new();
        };

        registry.refresh_footprints();
        let mut changed = Vec::new();
        let mut index = 0;
        for (&owner, pivots) in &mut registry.sheets {
            let anchor_counts = &mut registry.anchor_counts;
            anchor_counts.clear();
            for pivot in pivots.iter() {
                *anchor_counts.entry(pivot.saved.anchor).or_insert(0) += 1;
            }

            // Dashboard pivots place no output, so their anchors never collide.
            let detached = self.sheets[owner].cells.n_cols() == 0;
            let mut owner_changed = false;
            for pivot in pivots {
                let collided = !detached && anchor_counts[&pivot.saved.anchor] > 1;
                // A collided pivot shows #SPILL!; any other updates when pending.
                owner_changed |= (collided
                    && self.show_anchor_collision(owner, pivot, &mut registry.footprints[index]))
                    || (!collided
                        && !pivot.pending.is_empty()
                        && self.update_pivot(owner, pivot, &mut registry.footprints, index));
                index += 1;
            }
            // Each owner comes up once, so it is pushed at most once.
            if owner_changed {
                changed.push(owner);
            }
        }

        self.pivots = Some(registry);
        changed
    }

    /// Structural deletion can clamp distinct anchors together: keep both
    /// definitions, but let neither install output. Returns whether the
    /// pivot's cells changed.
    fn show_anchor_collision(
        &mut self,
        owner: usize,
        pivot: &mut Pivot,
        footprint: &mut Footprint,
    ) -> bool {
        pivot.pending.clear();
        pivot.cache = None;
        footprint.attempt = SpillRange::new(pivot.saved.anchor, 1, 1);
        self.show_pivot_error(owner, pivot, FormulaError::Spill, None)
    }

    fn update_pivot(
        &mut self,
        owner: usize,
        pivot: &mut Pivot,
        footprints: &mut [Footprint],
        index: usize,
    ) -> bool {
        let readmit = pivot.pending.readmit;
        let refreshed = self.refresh_pivot_cache(pivot);
        pivot.pending.clear();
        footprints[index].source = pivot.source;
        if let Err(error) = refreshed {
            footprints[index].attempt = None;
            return self.show_pivot_error(owner, pivot, error, None);
        }

        let Some(cache) = pivot.cache.as_mut() else {
            return self.show_pivot_error(owner, pivot, FormulaError::Ref, None);
        };
        if let Some(error) = cache.error() {
            cache.clear_changes();
            footprints[index].attempt = None;
            return self.show_pivot_error(owner, pivot, error, None);
        }

        // Unchanged groups and intact output: write only the changed cells.
        let anchor = pivot.saved.anchor;
        let shown = pivot.error.is_none() && !readmit;
        let intact = pivot.layout.as_ref().filter(|layout| {
            shown
                && !pivot
                    .saved
                    .definition
                    .values
                    .iter()
                    .any(|value| value.measure.is_some())
                && self.sheets[owner].spill.installed(anchor)
                    == SpillRange::new(anchor, layout.rows, layout.columns)
        });
        if let Some(layout) = intact {
            if let Some(offsets) = cache.take_changes(layout) {
                let at = AbsCellKey::from_local(owner, anchor);
                return self.write_pivot_cells(at, cache, layout, &offsets);
            }
        } else {
            cache.clear_changes();
        }

        let laid_out = match self.pivot_layout(cache, &pivot.saved.source) {
            Ok(laid_out) => laid_out,
            Err(error) => return self.show_pivot_error(owner, pivot, error, None),
        };
        // A pivot anchored right of the last column of its sheet has no cells
        // to hold output: a dashboard has no columns, and core anchors a
        // chart's copy of a worksheet pivot right of the last column. The
        // pivot keeps its layout and `pivotOutput` reads the cells from the
        // cache. No cell changes, so no sheet is dirty.
        if anchor.1 as usize >= self.sheets[owner].cells.n_cols() {
            footprints[index].attempt = None;
            pivot.attempt = None;
            pivot.error = None;
            pivot.layout = Some(laid_out.layout);
            return false;
        }
        let Some(range) = SpillRange::new(anchor, laid_out.layout.rows, laid_out.layout.columns)
        else {
            return self.show_pivot_error(owner, pivot, FormulaError::Num, None);
        };

        footprints[index].attempt = Some(range);
        // Excel refuses output over any table a model pivot reads.
        let meets_related = pivot
            .related
            .iter()
            .flat_map(|rects| rects.iter())
            .any(|rect| rect.sheet == owner && rect.meets(range));
        if meets_related || meets_upstream_source(footprints, index, range) {
            return self.show_pivot_error(owner, pivot, FormulaError::Spill, Some(range));
        }

        self.install_pivot_output(owner, pivot, laid_out, range)
    }

    /// Places the output of `laid_out` at `range`, the pivot's admitted
    /// footprint, then writes its measure values, which the cache's output
    /// leaves blank. Returns whether a cell changed.
    fn install_pivot_output(
        &mut self,
        owner: usize,
        pivot: &mut Pivot,
        laid_out: LaidOutPivot,
        range: SpillRange,
    ) -> bool {
        let Some(cache) = pivot.cache.as_ref() else {
            return self.show_pivot_error(owner, pivot, FormulaError::Ref, None);
        };
        let LaidOutPivot { layout, measures } = laid_out;
        let OutputPlacement { changed, placed } =
            self.place_pivot_output(owner, range, |offset| cache.cell(&layout, offset));
        pivot.attempt = Some(range);
        match placed {
            Ok(()) => {
                pivot.error = None;
                let columns = layout.columns;
                pivot.layout = Some(layout);
                let placed_changed = self.mark_pivot_cells_dirty(owner, changed);
                // Measure cells are blank in the cache's output; their values
                // go in after the output is installed.
                let anchor = pivot.saved.anchor;
                let values = measures.into_iter().map(|cell| (cell.offset, cell.value));
                self.write_pivot_values(owner, anchor, columns, values) || placed_changed
            }
            Err(error) => {
                let vacated = self.mark_pivot_cells_dirty(owner, changed);
                self.show_pivot_error(owner, pivot, error, Some(range)) || vacated
            }
        }
    }

    /// Adds every model table to `related`: a measure may read any of them,
    /// so a pivot with a measure value recalculates on a change in any.
    fn add_every_table(&self, related: &mut Box<[SourceRect]>) {
        let mut rects = related.to_vec();
        for rect in self
            .bindings
            .tables
            .iter()
            .map(|(_, table)| SourceRect::table(table))
        {
            if !rects.contains(&rect) {
                rects.push(rect);
            }
        }
        *related = rects.into_boxed_slice();
    }

    /// Builds the cache when the definition or the source bounds changed,
    /// otherwise updates the pending rows and headers. Leaves the pending
    /// work for the caller to clear.
    fn refresh_pivot_cache(&self, pivot: &mut Pivot) -> Result<(), FormulaError> {
        for value in &pivot.saved.definition.values {
            let missing = value.measure.as_ref();
            if missing.is_some_and(|id| self.measure_by_id(id).is_none()) {
                return Err(FormulaError::Ref);
            }
        }
        let mut source = match self.read_pivot_source(&pivot.saved.source) {
            Ok(source) => source,
            Err(error) => {
                pivot.cache = None;
                pivot.source = None;
                // A failed model still reads its tables, so fixing a key or
                // a missing table must wake it.
                pivot.related = matches!(pivot.saved.source, SourceRef::Model { .. }).then(|| {
                    self.bindings
                        .tables
                        .iter()
                        .map(|(_, table)| SourceRect::table(table))
                        .collect()
                });
                return Err(error);
            }
        };
        let rect = source.rect;
        pivot.related = source
            .model
            .as_mut()
            .map(|model| std::mem::take(&mut model.dependencies));
        let reads_measures =
            (pivot.saved.definition.values.iter()).any(|value| value.measure.is_some());
        if let Some(related) = pivot.related.as_mut().filter(|_| reads_measures) {
            self.add_every_table(related);
        }

        // A calculated column's values follow every table, not the rows that
        // changed, so a pivot that groups by one builds anew.
        let reads_calculated = source
            .model
            .as_ref()
            .is_some_and(|model| model.reads_calculated);
        let kept = pivot
            .cache
            .as_mut()
            .filter(|_| !reads_calculated && pivot.source == Some(rect));
        let (pending, definition) = (&mut pivot.pending, &pivot.saved.definition);
        let base_rows = usize_from_u32(rect.rows);
        if !update_kept_cache(kept, pending, definition, &mut source, base_rows) {
            // Free the old cache before building the new one, and leave
            // `None` when the build fails.
            pivot.cache = None;
            pivot.source = Some(rect);
            if let Some(model) = source.model.as_mut() {
                model.list_items(&pivot.saved.definition);
            }
            let mut cache = PivotCache::build(&pivot.saved.definition, &source)?;
            cache.name_measures(|id| {
                self.measure_by_id(id)
                    .map(|measure| measure.to.column.clone())
            });
            pivot.cache = Some(cache);
        }
        Ok(())
    }

    /// Writes the changed `offsets` of the output installed at `at` in place.
    fn write_pivot_cells(
        &mut self,
        at: AbsCellKey,
        cache: &PivotCache,
        layout: &PivotLayout,
        offsets: &[usize],
    ) -> bool {
        // Changes are value cells below the header rows: the anchor is a
        // header cell, and a changed header forces a relayout instead.
        debug_assert!(
            offsets
                .iter()
                .all(|&offset| offset >= layout.header_rows * layout.columns),
            "a changed offset inside the header rows"
        );

        let values = offsets
            .iter()
            .map(|&offset| (offset, cache.cell(layout, offset)));
        self.write_pivot_values(at.sheet as usize, at.local(), layout.columns, values)
    }

    /// Writes `(offset, value)` cells into installed output that is `columns`
    /// wide, and marks the cells whose value changed dirty.
    fn write_pivot_values(
        &mut self,
        owner: usize,
        anchor: CellKey,
        columns: usize,
        values: impl IntoIterator<Item = (usize, Value)>,
    ) -> bool {
        let data = &mut self.sheets[owner];
        let mut changed = Vec::new();
        for (offset, value) in values {
            let cell = (
                anchor.0 + offset.div_euclid(columns) as u32,
                anchor.1 + (offset % columns) as u32,
            );
            let index = data.cells.index(cell.0 as usize, cell.1 as usize);
            let slot = calculated_slot(&mut self.strings, &value);
            if data.cells.calculated_cell_at(index) != Some(slot) {
                assert!(
                    data.cells.set_derived(index, slot.0, slot.1),
                    "calculated overlay allocation failed"
                );
                changed.push(cell);
            }
        }
        self.mark_pivot_cells_dirty(owner, changed)
    }

    /// Shows `error` at the pivot's anchor. See [`Self::show_output_error`]
    /// for how `attempt` stays registered.
    fn show_pivot_error(
        &mut self,
        owner: usize,
        pivot: &mut Pivot,
        error: FormulaError,
        attempt: Option<SpillRange>,
    ) -> bool {
        pivot.layout = None;
        pivot.error = Some(error);
        let (changed, shown_attempt) =
            self.show_output_error(owner, pivot.saved.anchor, error, attempt);
        pivot.attempt = shown_attempt;
        changed
    }

    /// Moves range sources and anchors with a row or column insert or delete
    /// on `sheet`. Core also remaps or drops field indices and sends the
    /// definitions again; this step only moves the spans and marks the moved
    /// pivots pending. The edit cleared the sheet's spills, so the moved
    /// pivots rebuild and place their output again.
    pub(crate) fn shift_pivots(&mut self, sheet: usize, axis: ShiftAxis, at: u32, delta: i64) {
        let extent_after = match axis {
            ShiftAxis::Rows => self.sheets[sheet].cells.row_count(),
            ShiftAxis::Cols => self.sheets[sheet].cells.n_cols(),
        };
        let Some(registry) = self.pivots.as_deref_mut() else {
            return;
        };
        let shift = PivotShift {
            sheet,
            axis,
            at,
            delta,
            extent_after,
        };
        for (&owner, pivots) in &mut registry.sheets {
            for pivot in pivots {
                shift.apply(owner, pivot);
            }
        }
    }

    /// Drops the pivots of a removed sheet; pivots that read it show `#REF!`.
    pub(crate) fn forget_pivot_sheet(&mut self, sheet: usize) {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return;
        };
        registry.sheets.remove(&sheet);
        for pivot in registry.pivots_mut() {
            pivot.pending.rebuild = true;
        }
        if registry.sheets.is_empty() {
            self.pivots = None;
        }
    }

    /// Relationships changed: model pivots resolve their paths again.
    /// Returns whether any pivot reads a model source.
    pub(crate) fn invalidate_model_pivots(&mut self) -> bool {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return false;
        };
        let mut found = false;
        for pivot in registry.pivots_mut() {
            if matches!(pivot.saved.source, SourceRef::Model { .. }) {
                pivot.pending.rebuild = true;
                found = true;
            }
        }
        found
    }

    /// A table changed: pivots that read a table resolve and build again.
    pub(crate) fn invalidate_table_pivots(&mut self) {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return;
        };
        for pivot in registry.pivots_mut() {
            if matches!(
                pivot.saved.source,
                SourceRef::Table(_) | SourceRef::Model { .. }
            ) {
                pivot.pending.rebuild = true;
            }
        }
    }

    /// `GETPIVOTDATA`: the value cell of the installed pivot whose output
    /// holds `cell` on `sheet`, for `data_field` and the field and item
    /// pairs. No pivot there is `#REF!`.
    pub(crate) fn pivot_data(
        &self,
        sheet: usize,
        cell: CellKey,
        data_field: &str,
        items: &[(String, Value)],
    ) -> Result<Value, FormulaError> {
        let pivot = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet))
            .and_then(|pivots| {
                pivots.iter().find(|pivot| {
                    pivot.error.is_none()
                        && pivot.attempt.is_some_and(|attempt| attempt.contains(cell))
                })
            })
            .ok_or(FormulaError::Ref)?;
        let (Some(cache), Some(layout), Some(attempt)) =
            (&pivot.cache, &pivot.layout, pivot.attempt)
        else {
            return Err(FormulaError::Ref);
        };
        let measure_value = |offset: usize| {
            settled_cell_value(
                &self.sheets[sheet],
                &self.strings,
                attempt.anchor.0 as usize + offset.div_euclid(layout.columns),
                attempt.anchor.1 as usize + offset % layout.columns,
                &self.formula_slots,
            )
        };
        cache.data_value(layout, data_field, items, &measure_value)
    }

    /// Aggregate updates of pivot `index` on `sheet` since its cache was
    /// built: the measure of incremental work, which no value shows.
    #[cfg(test)]
    pub(crate) fn pivot_aggregate_updates(&self, sheet: usize, index: usize) -> usize {
        self.pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index)?.cache.as_ref())
            .map_or(0, |cache| cache.aggregate_updates)
    }

    #[cfg(test)]
    pub(crate) fn pivot_output_reads(&self, sheet: usize, index: usize) -> usize {
        self.pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index)?.cache.as_ref())
            .map_or(0, |cache| cache.output_reads.get())
    }
}

/// Brings `kept`, a cache over the same source bounds, up to date with the
/// `pending` work on `source`, whose base has `base_rows` data rows;
/// `false` when it has to be built again for `definition`. A model's item
/// combinations are the cache's rows after the base rows. They stay while
/// no updated row moves to other items, and are listed again in place when
/// one does; another number of them builds anew.
fn update_kept_cache(
    kept: Option<&mut PivotCache>,
    pending: &mut Pending,
    definition: &PivotDefinition,
    source: &mut StoreSource<'_>,
    base_rows: usize,
) -> bool {
    let Some(cache) = kept else {
        return false;
    };
    let Some(item_rows) = cache.source_rows().checked_sub(base_rows) else {
        return false;
    };
    let follows = match source.model.as_mut() {
        Some(model) => {
            model.keep_item_rows(item_rows);
            model.items_follow_rows()
        }
        None if item_rows == 0 => true,
        None => return false,
    };
    let CacheUpdate::Updated { regrouped } = pending.apply(Some(&mut *cache), definition, source)
    else {
        return false;
    };
    let Some(model) = source.model.as_mut().filter(|_| regrouped || !follows) else {
        return true;
    };
    model.list_items(definition);
    if model.item_rows() != item_rows {
        return false;
    }
    // The pending rows are done: their buffer lists the combinations.
    let rows = &mut pending.rows;
    rows.clear();
    rows.extend((base_rows..base_rows + item_rows).map(u32_from_usize));
    cache.update_rows(rows, source);
    true
}

/// One row or column insert or delete on `sheet`, as pivots move with it.
#[derive(Clone, Copy)]
struct PivotShift {
    sheet: usize,
    axis: ShiftAxis,
    at: u32,
    delta: i64,
    /// The sheet's row or column count after the edit.
    extent_after: usize,
}

impl PivotShift {
    /// Moves the range source and the anchor of `pivot`, owned by sheet
    /// `owner`, and marks it pending when either moved.
    fn apply(self, owner: usize, pivot: &mut Pivot) {
        let definition = &mut pivot.saved;
        let mut moved = owner == self.sheet;
        if let SourceRef::Range {
            sheet: source_sheet,
            rows,
            columns,
        } = &mut definition.source
        {
            if *source_sheet == self.sheet {
                moved = true;
                let span = match self.axis {
                    ShiftAxis::Rows => rows,
                    ShiftAxis::Cols => columns,
                };
                match shift_range(span.0, span.1, self.at, self.delta) {
                    Some(shifted) => *span = shifted,
                    None => definition.source = SourceRef::Invalid,
                }
            }
        }
        if owner == self.sheet {
            let coordinate = match self.axis {
                ShiftAxis::Rows => &mut definition.anchor.0,
                ShiftAxis::Cols => &mut definition.anchor.1,
            };
            *coordinate = shift_anchor(*coordinate, self.at, self.delta, self.extent_after);
            pivot.layout = None;
            pivot.attempt = None;
        }
        if moved {
            pivot.pending.rebuild = true;
            pivot.pending.readmit = true;
        }
    }
}

/// Records the pass's changes to `pivot`, owned by sheet `owner`, whose
/// sheets `finished` tells apart once the pass recalculated them. The cache
/// tracks its own source row by row; a model's other tables (after the base,
/// which equals `source`) only rebuild.
fn capture_pivot_change(
    pivot: &mut Pivot,
    owner: usize,
    changes: PassChanges<'_>,
    finished: &dyn Fn(usize) -> bool,
) {
    let skip = usize::from(pivot.source.is_some());
    let related = pivot
        .related
        .iter()
        .flat_map(|rects| rects.iter().skip(skip));
    let mut dependency_changes = Pending::default();
    for (index, &rect) in pivot.source.iter().chain(related).enumerate() {
        let pending = if index < skip {
            &mut pivot.pending
        } else {
            &mut dependency_changes
        };
        capture_source(changes, rect, finished(rect.sheet), pending);
    }
    if !dependency_changes.is_empty() {
        pivot.pending.rebuild = true;
    }

    if let Some(attempt) = pivot.attempt.filter(|_| finished(owner)) {
        let installed = pivot.error.is_none();
        pivot.pending.readmit |= attempt_cut(&changes.sheets[owner], attempt, installed);
    }
}

/// What a pass changed, as pivots read it before the pass clears it: the
/// sheets, whose dirty seeds name their written cells, and the formula
/// results stored in the pass, whose ids `slots` resolves.
#[derive(Clone, Copy)]
struct PassChanges<'a> {
    sheets: &'a [SheetData],
    slots: &'a FormulaStore,
    affected: Option<&'a FormulaWork>,
}

/// Records in `pending` the changes to the source `rect`: the dirty seeds of
/// its sheet when `capture_dirty` (the pass finished that sheet), and the
/// formula results the pass stored.
fn capture_source(
    changes: PassChanges<'_>,
    rect: SourceRect,
    capture_dirty: bool,
    pending: &mut Pending,
) {
    let PassChanges {
        sheets,
        slots,
        affected,
    } = changes;
    let Some(data) = sheets.get(rect.sheet) else {
        return;
    };
    if pending.rebuild {
        return;
    }
    if capture_dirty {
        match data.formulas.dirty_seeds() {
            DirtySeeds::All => {
                pending.rebuild = true;
                return;
            }
            DirtySeeds::Cells(cells) => {
                for &cell in cells {
                    rect.touch(cell, pending);
                }
            }
            DirtySeeds::Ranges(rects) => {
                for &dirty in rects {
                    rect.touch_rect(dirty, pending);
                }
            }
        }
    }
    // Formula results stored in the pass are not dirty seeds.
    for key in affected.into_iter().flat_map(|work| work.keys(slots)) {
        if key.sheet as usize == rect.sheet {
            rect.touch(key.local(), pending);
        }
    }
    // Rebuilding reads each row once; updating more rows than the source
    // holds would cost more.
    if pending.rows.len() > rect.rows as usize {
        pending.rows = Vec::new();
        pending.rebuild = true;
    }
}
