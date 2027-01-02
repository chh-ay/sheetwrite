//! Physical source cells, calculated slots, paging and borrowed read runs.

use crate::calc::{SHEET_COLS, SHEET_ROWS};
use crate::convert::{u32_from_usize, u64_from_usize, usize_from_u32};
use crate::derived::{decode_cell, encode_cell};
use crate::graph::DirtyRect;
use crate::types::{
    CellKey, FormulaError, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER,
    KIND_STRING, NO_STRING,
};
use std::sync::atomic::{AtomicU64, Ordering};

use dense_or_pages::local_chunk_rows;
use paged::{PagedCell, PagedStorage};
pub(crate) use paged::{UnsavedCell, NEEDS_NO_ROOM, TAKEN_BACK};

mod dense_or_pages;
mod filled;
mod paged;
mod replaced_results;
mod run;
mod structural;
mod transfer;

pub(crate) use run::CellRun;
pub(crate) use structural::StorageSize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StyledCell {
    pub(crate) kind: u8,
    pub(crate) payload: u64,
    pub(crate) style: u32,
}

impl StyledCell {
    pub(crate) const EMPTY: Self = Self::empty(0);

    pub(crate) const fn empty(style: u32) -> Self {
        Self {
            kind: KIND_EMPTY,
            payload: 0,
            style,
        }
    }

    /// A formula cell with `style`; its value lives in the calculated slot.
    pub(crate) const fn formula(style: u32) -> Self {
        Self {
            kind: KIND_FORMULA,
            payload: 0,
            style,
        }
    }
}

/// The kind bytes and the payload words of a run of cells, of equal length.
#[derive(Clone, Copy)]
pub(crate) struct RawCells<'a> {
    pub(crate) kinds: &'a [u8],
    pub(crate) payloads: &'a [u64],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PagedStats {
    pub(crate) resident_chunks: usize,
    pub(crate) loaded_cells: usize,
    pub(crate) dirty_cells: usize,
    pub(crate) clean_bytes: usize,
    pub(crate) dirty_bytes: usize,
}

// One u64 per cell keeps the numeric bits and string-pool id in one cache
// stream. `kind` stays the discriminator; the payload holds canonical f64 bits
// for numbers and `STR_TAG | id` for string-pool ids.
// Numeric writes canonicalize NaN to `CANON_NAN`, so no number has the tag's
// high bits (a negative quiet NaN pattern).

pub(crate) const STR_TAG_HI: u64 = 0xFFFC_0000;
const STR_TAG: u64 = STR_TAG_HI << 32;
const CANON_NAN: u64 = 0x7FF8_0000_0000_0000;

#[inline]
pub(crate) const fn encode_num(value: f64) -> u64 {
    if value.is_nan() {
        CANON_NAN
    } else {
        value.to_bits()
    }
}

#[inline]
pub(crate) fn encode_str_id(id: u32) -> u64 {
    debug_assert!(
        id != NO_STRING,
        "NO_STRING is expressed by a non-tagged payload"
    );
    STR_TAG | u64::from(id)
}

#[inline]
pub(crate) const fn payload_is_str(bits: u64) -> bool {
    (bits >> 32) == STR_TAG_HI
}

/// Numeric view of a payload; string-tagged payloads read as `0.0`.
#[inline]
pub(crate) const fn payload_num(bits: u64) -> f64 {
    if payload_is_str(bits) {
        0.0
    } else {
        f64::from_bits(bits)
    }
}

/// String-pool view of a payload; non-tagged payloads read as `NO_STRING`.
#[inline]
pub(crate) const fn payload_str_id(bits: u64) -> u32 {
    if payload_is_str(bits) {
        bits as u32
    } else {
        NO_STRING
    }
}

/// Default allocation-lazy row granularity used when the host does not supply one.
pub(crate) const DEFAULT_PAGE_CHUNK_ROWS: usize = 4096;
// The CALCULATED bit of a dense kind byte marks a slot whose payload holds a
// calculated value (see `encode_cell`). It is independent of the source kind
// in the low bits: a calculated spill child keeps an empty source, and a
// formula cell keeps a formula source. The source payload of such a slot
// reads as zero.
const CALCULATED: u8 = 0x80;
#[inline]
const fn dense_source(kind: u8, payload: u64) -> (u8, u64) {
    if kind & CALCULATED != 0 {
        (kind & !CALCULATED, 0)
    } else {
        (kind, payload)
    }
}
/// The resolved kind and payload of a raw dense slot: a calculated slot
/// decodes its value, a literal is its own value.
#[inline]
pub(crate) fn dense_resolved(kind: u8, payload: u64) -> (u8, u64) {
    if kind & CALCULATED != 0 {
        decode_cell(payload)
    } else {
        (kind, payload)
    }
}

/// How an unrevisioned column write treats a paged row that holds an
/// unacknowledged edit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirtyRowWrite {
    /// A page load leaves the edit alone.
    Keep,
    /// Any other write replaces the edit's value in place, as one cell write does.
    Update,
}

pub(crate) const DEFAULT_MAX_PAGED_DIRTY_CELLS: usize = 1_000_000;

/// The largest chunk a paged sheet accepts: the rows of a whole sheet.
pub(crate) const MAX_PAGE_CHUNK_ROWS: usize = SHEET_ROWS as usize;

/// The most cells that the dense sheets of a workbook have together, empty
/// ones included. It bounds what empty cells cost: about 65 MB.
pub(crate) const MAX_DENSE_CELLS: usize = 5_000_000;

pub(crate) fn checked_dense_cell_count(n_cols: usize, row_count: usize) -> Option<usize> {
    n_cols
        .checked_mul(row_count)
        .filter(|&cells| cells <= MAX_DENSE_CELLS)
}

/// Kinds, payloads and styles of a dense grid.
type DenseBuffers = (Vec<u8>, Vec<u64>, Vec<u32>);

/// Empty dense buffers for a grid, or an error when the grid is over
/// [`MAX_DENSE_CELLS`] or memory runs out.
fn try_dense_buffers(n_cols: usize, row_count: usize) -> Result<DenseBuffers, String> {
    let length = checked_dense_cell_count(n_cols, row_count).ok_or_else(|| {
        format!(
            "dense sheet resource limit exceeded: {n_cols} columns by {row_count} rows exceeds {MAX_DENSE_CELLS} cells"
        )
    })?;
    let kind = dense_buffer(length, KIND_EMPTY, "kinds")?;
    let payload = dense_buffer(length, 0, "payloads")?;
    let style = dense_buffer(length, 0, "styles")?;
    Ok((kind, payload, style))
}

/// Copies the calculated values of the `live` rows of one dense column,
/// whose kind bytes and payloads are `cells`, into `column` of `paged`.
fn copy_calculated_column(
    RawCells { kinds, payloads }: RawCells<'_>,
    live: &[usize],
    column: usize,
    paged: &mut PagedStorage,
) -> Result<(), String> {
    for &row in live {
        if kinds[row] & CALCULATED == 0 {
            continue;
        }
        let (kind, payload) = decode_cell(payloads[row]);
        if !paged.set_calculated(row, column, kind, payload) {
            return Err("local sheet allocation failed for calculated values".to_owned());
        }
    }
    Ok(())
}

/// [`CellStorage::write_literal_block`] on paged storage: false for a
/// revisioned write to cells of a datasource.
fn write_paged_block(
    paged: &mut PagedStorage,
    start: (usize, usize),
    (rows, columns): (usize, usize),
    revision: Option<u64>,
    cell: &impl Fn(usize, usize) -> StyledCell,
) -> bool {
    let end = (start.0 + rows, start.1 + columns);
    if revision.is_some() && paged.to_come.meets(start, end) {
        return false;
    }
    for col_offset in 0..columns {
        let column_cell = |row_offset| {
            let StyledCell {
                kind,
                payload,
                style,
            } = cell(row_offset, col_offset);
            (start.0 + row_offset, kind, payload, style)
        };
        paged.write_column(
            start.1 + col_offset,
            rows,
            &column_cell,
            DirtyRowWrite::Update,
        );
    }
    true
}

/// `cell_count` copies of `fill`, or the message naming the cell buffer that could not be allocated.
fn dense_buffer<T: Copy>(cell_count: usize, fill: T, buffer: &str) -> Result<Vec<T>, String> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(cell_count)
        .map_err(|_| format!("dense sheet allocation failed for cell {buffer}"))?;
    values.resize(cell_count, fill);
    Ok(values)
}

/// A run of `len` rows copied from `from` in the old grid to `to` in the new.
#[derive(Clone, Copy)]
struct RowRun {
    from: usize,
    to: usize,
    len: usize,
}

/// What one cell's source slots hold: its kind, its payload and its style.
/// Writes take it whole, as the three slots always change together.
#[derive(Clone, Copy)]
pub(crate) struct SourceCell {
    pub(crate) kind: u8,
    pub(crate) payload: u64,
    pub(crate) style: u32,
}

impl SourceCell {
    pub(crate) const fn new(kind: u8, payload: u64, style: u32) -> Self {
        Self {
            kind,
            payload,
            style,
        }
    }
}

/// A paged sheet's shape and budgets, as the host asks for them: its size,
/// the rows in one page, the bytes its loaded pages may hold and the cells
/// its dirty overlay may hold. They travel together from `addPagedSheet` to
/// the paged storage.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PagedShape {
    pub(crate) n_cols: usize,
    pub(crate) row_count: usize,
    pub(crate) chunk_rows: usize,
    pub(crate) byte_budget: usize,
    pub(crate) max_dirty_cells: usize,
}

/// One sheet's physical cells: column-major dense vectors or paged storage with
/// a revisioned dirty overlay. Dense calculated values use the payload slot with
/// the CALCULATED presence bit in kind; paged ones live in calculated pages.
/// Source projections mask both back out.
pub(crate) struct CellStorage {
    n_cols: usize,
    row_count: usize,
    /// The rows that each column has room for. In pages it is `row_count`; a dense
    /// sheet can have more, which hold nothing, so that it grows without copying.
    column_room: usize,
    /// `kind[column * column_room + row]`
    kind: Vec<u8>,
    /// NaN-boxed value payload; `0` when empty.
    payload: Vec<u64>,
    /// Host style-dictionary id; `0` means "no explicit style".
    style: Vec<u32>,
    /// Boxed so a dense sheet carries one pointer for it.
    paged: Option<Box<PagedStorage>>,
    /// Dense slots with the CALCULATED bit. At zero, `invalidate_derived`
    /// skips its scan, so a literal-only sheet invalidates in constant time.
    dense_calculated_cells: usize,
    /// `None` unless an edit may be taken back.
    replaced_results: Option<Box<replaced_results::ReplacedResults>>,
}

/// The value revision: it changes with every call that can change a value
/// any sheet shows or holds loaded (writes, calculated values, structure,
/// loaded pages, string ids, a new sheet) and with every conditional-rule
/// change, and is never reused. It lives outside the cells, so tracking it
/// costs no heap memory. Readers that cache what they read from the cells
/// key the cache on it.
static VALUES_REVISION: AtomicU64 = AtomicU64::new(1);

/// The current value revision ([`VALUES_REVISION`]): equal at two reads
/// only when no call between them could change what any cells hold.
#[inline]
pub(crate) fn values_revision() -> u64 {
    VALUES_REVISION.load(Ordering::Relaxed)
}

/// Takes a new value revision: a call that can change a value starts with it.
#[inline]
pub(crate) fn values_changed() {
    VALUES_REVISION.fetch_add(1, Ordering::Relaxed);
}

impl CellStorage {
    /// Visits every string id a payload holds. Paged storage visits whole
    /// clean pages, including rows that a dirty edit shadows, because
    /// [`Self::remap_string_ids`] rewrites every clean payload and needs each
    /// id in its table.
    pub(crate) fn visit_string_ids(&self, mut visit: impl FnMut(u32)) {
        let mut visit_payload = |payload: u64| {
            let id = payload_str_id(payload);
            if id != NO_STRING {
                visit(id);
            }
        };
        for &payload in &self.payload {
            visit_payload(payload);
        }
        if let Some(paged) = &self.paged {
            paged.visit_payloads(visit_payload);
        }
    }

    pub(crate) fn remap_string_ids(&mut self, remap: &[u32]) {
        self.changed();
        let remap_payload = |payload: &mut u64| {
            let id = payload_str_id(*payload);
            if id != NO_STRING {
                *payload = encode_str_id(remap[id as usize]);
            }
        };
        for payload in &mut self.payload {
            remap_payload(payload);
        }
        if let Some(paged) = &mut self.paged {
            paged.remap_payloads(remap_payload);
        }
    }

    /// Replaces each style id with the one `styles` has at its place; an id
    /// past the list stays.
    pub(crate) fn remap_styles(&mut self, styles: &[u32]) {
        let remap = |style: &mut u32| {
            if let Some(&id) = styles.get(*style as usize) {
                *style = id;
            }
        };

        self.style.iter_mut().for_each(remap);
        if let Some(paged) = &mut self.paged {
            paged.visit_styles_mut(remap);
        }
    }

    /// A dense sheet, or an error when the grid passes [`MAX_DENSE_CELLS`].
    /// Whether a sheet goes dense or local is the store's choice, against its
    /// workbook-wide limits.
    pub(crate) fn try_new(n_cols: usize, row_count: usize) -> Result<Self, String> {
        let (kind, payload, style) = try_dense_buffers(n_cols, row_count)?;

        values_changed();
        Ok(Self {
            n_cols,
            row_count,
            column_room: row_count,
            kind,
            payload,
            style,
            paged: None,
            dense_calculated_cells: 0,
            replaced_results: None,
        })
    }

    /// A dense sheet with no rows or columns; it allocates nothing.
    pub(crate) fn empty() -> Self {
        values_changed();
        Self {
            n_cols: 0,
            row_count: 0,
            column_room: 0,
            kind: Vec::new(),
            payload: Vec::new(),
            style: Vec::new(),
            paged: None,
            dense_calculated_cells: 0,
            replaced_results: None,
        }
    }

    /// A sheet whose cells live in local pages: no datasource, every cell
    /// loaded. The store checks its workbook's local-cell limit first.
    pub(crate) fn try_new_local(n_cols: usize, row_count: usize) -> Result<Self, String> {
        values_changed();
        Ok(Self {
            n_cols,
            row_count,
            column_room: row_count,
            kind: Vec::new(),
            payload: Vec::new(),
            style: Vec::new(),
            paged: Some(Box::new(PagedStorage::new_local(local_chunk_rows(n_cols))?)),
            dense_calculated_cells: 0,
            replaced_results: None,
        })
    }

    /// Gives a local sheet more rows and columns. Pages are found by row and
    /// column, so the cells it holds stay where they are.
    pub(crate) fn grow_local(&mut self, n_cols: usize, row_count: usize) {
        self.changed();
        debug_assert!(
            self.is_local_paged(),
            "a dense sheet's cells move with its size"
        );
        self.n_cols = self.n_cols.max(n_cols);
        self.set_row_count(self.row_count.max(row_count));
    }

    /// For rows that take exactly the room they need.
    const fn set_row_count(&mut self, row_count: usize) {
        self.row_count = row_count;
        self.column_room = row_count;
    }

    pub(crate) fn new_paged(shape: PagedShape) -> Result<Self, String> {
        values_changed();
        Ok(Self {
            n_cols: shape.n_cols,
            row_count: shape.row_count,
            column_room: shape.row_count,
            kind: Vec::new(),
            payload: Vec::new(),
            style: Vec::new(),
            paged: Some(Box::new(PagedStorage::new(
                shape.chunk_rows,
                shape.byte_budget,
                shape.max_dirty_cells,
            )?)),
            dense_calculated_cells: 0,
            replaced_results: None,
        })
    }

    pub(crate) const fn is_paged(&self) -> bool {
        self.paged.is_some()
    }

    /// Whether the sheet loads cells from a datasource. A local sheet is
    /// paged but owns every cell, like a dense one.
    pub(crate) fn is_datasource_paged(&self) -> bool {
        self.paged
            .as_ref()
            .is_some_and(|paged| !paged.to_come.is_empty())
    }

    /// Whether the sheet keeps its cells in local pages, because it did not
    /// fit the store's dense-cell limit when it was added or grew.
    pub(crate) fn is_local_paged(&self) -> bool {
        self.paged
            .as_ref()
            .is_some_and(|paged| paged.to_come.is_empty())
    }

    /// The row and the column of [`Self::index`].
    pub(crate) const fn coordinates(&self, index: usize) -> (usize, usize) {
        (index % self.column_room, index.div_euclid(self.column_room))
    }

    /// Unordered source coordinates holding a value or explicit style. Calculated
    /// output has no source coordinate; explicit spill-child styles remain.
    pub(crate) fn persisted_coordinates(&self) -> Vec<CellKey> {
        if let Some(paged) = &self.paged {
            return paged.persisted_cells().collect();
        }

        let mut coordinates = Vec::new();
        for index in 0..self.kind.len() {
            if self.kind[index] & !CALCULATED == KIND_EMPTY && self.style[index] == 0 {
                continue;
            }
            let (row, column) = self.coordinates(index);
            coordinates.push((row as u32, column as u32));
        }
        coordinates
    }

    #[inline(always)]
    pub(crate) fn kind_at(&self, index: usize) -> u8 {
        if let Some(paged) = &self.paged {
            let (row, column) = self.coordinates(index);
            let PagedCell {
                kind: source,
                loaded,
                ..
            } = paged.read(row, column);
            if !loaded || source != KIND_EMPTY || !paged.has_calculated() {
                return source;
            }

            return paged
                .calculated_at(row, column)
                .map_or(source, |value| value.0);
        }

        // Literals and plain empties are decided by the kind byte alone, so
        // only calculated slots load (and bounds-check) their payload.
        let kind = self.kind[index];
        if kind & CALCULATED == 0 {
            return kind;
        }

        if kind & !CALCULATED == KIND_FORMULA {
            KIND_FORMULA
        } else {
            decode_cell(self.payload[index]).0
        }
    }

    /// A paged calculated value; `None` for dense storage.
    #[inline]
    fn paged_calculated(&self, index: usize) -> Option<(u8, u64)> {
        let paged = self.paged.as_ref()?;
        if !paged.has_calculated() {
            return None;
        }

        let (row, column) = self.coordinates(index);
        paged.calculated_at(row, column)
    }

    #[inline]
    pub(crate) fn source_kind_at(&self, index: usize) -> u8 {
        if let Some(paged) = &self.paged {
            let (row, column) = self.coordinates(index);
            paged.read(row, column).kind
        } else {
            self.kind[index] & !CALCULATED
        }
    }

    /// A cell's source kind and payload with one paged lookup.
    #[inline]
    pub(crate) fn source_at(&self, index: usize) -> (u8, u64) {
        if let Some(paged) = &self.paged {
            let (row, column) = self.coordinates(index);
            let PagedCell { kind, payload, .. } = paged.read(row, column);
            (kind, payload)
        } else {
            dense_source(self.kind[index], self.payload[index])
        }
    }

    /// The source kind and payload with one paged lookup; `None` while unloaded. Past the
    /// stored end every cell is blank.
    #[inline]
    pub(crate) fn loaded_source_at(&self, row: usize, column: usize) -> Option<(u8, u64)> {
        if !self.contains_cell(row, column) {
            return Some((KIND_EMPTY, 0));
        }
        if let Some(paged) = &self.paged {
            let PagedCell {
                kind,
                payload,
                loaded,
                ..
            } = paged.read(row, column);
            loaded.then_some((kind, payload))
        } else {
            let index = self.index(row, column);
            let kind = self.kind[index];
            Some((
                kind & !CALCULATED,
                dense_source(kind, self.payload[index]).1,
            ))
        }
    }

    #[inline]
    pub(crate) fn source_payload_at(&self, index: usize) -> u64 {
        if let Some(paged) = &self.paged {
            let (row, column) = self.coordinates(index);
            paged.read(row, column).payload
        } else {
            dense_source(self.kind[index], self.payload[index]).1
        }
    }

    #[inline]
    pub(crate) fn resolved_payload_at(&self, index: usize) -> u64 {
        let Some(paged) = &self.paged else {
            return dense_resolved(self.kind[index], self.payload[index]).1;
        };

        let (row, column) = self.coordinates(index);
        let PagedCell {
            kind,
            payload,
            loaded,
            ..
        } = paged.read(row, column);
        if !loaded || !paged.has_calculated() {
            return payload;
        }

        if kind == KIND_EMPTY || kind == KIND_FORMULA {
            paged
                .calculated_at(row, column)
                .map_or(payload, |cell| cell.1)
        } else {
            payload
        }
    }

    #[inline]
    pub(crate) fn calculated_cell_at(&self, index: usize) -> Option<(u8, u64)> {
        if self.paged.is_none() {
            return (self.kind[index] & CALCULATED != 0).then(|| decode_cell(self.payload[index]));
        }

        self.paged_calculated(index)
    }

    #[inline]
    pub(crate) fn calculated_error_at(&self, index: usize) -> Option<FormulaError> {
        let (kind, payload) = self.calculated_cell_at(index)?;
        (kind == KIND_ERROR)
            .then(|| FormulaError::from_calculated(payload))
            .flatten()
    }

    pub(crate) fn set_derived(&mut self, index: usize, kind: u8, payload: u64) -> bool {
        self.note_result(index);
        self.write_calculated(index, kind, payload)
    }

    /// Covers the cell at `index`, which has no source, while a run is watched: it
    /// reads as a formula cell, so every reader leaves it to `eval_at`, which records
    /// the read and takes the value at `place` of the pass's list. No result changes,
    /// so none is noted.
    pub(crate) fn cover_watched(&mut self, index: usize, place: usize) {
        self.write_calculated(index, KIND_FORMULA, u64_from_usize(place));
    }

    /// Ends [`Self::cover_watched`].
    pub(crate) fn uncover_watched(&mut self, index: usize, value: Option<(u8, u64)>) {
        match value {
            Some((kind, payload)) => {
                self.write_calculated(index, kind, payload);
            }
            None => self.drop_calculated(index),
        }
    }

    #[inline]
    fn write_calculated(&mut self, index: usize, kind: u8, payload: u64) -> bool {
        self.changed();
        let column_room = self.column_room;

        if let Some(paged) = &mut self.paged {
            return paged.set_calculated(
                index % column_room,
                index.div_euclid(column_room),
                kind,
                payload,
            );
        }

        let source = self.kind[index] & !CALCULATED;
        debug_assert!(
            source == KIND_EMPTY || source == KIND_FORMULA,
            "only an empty or formula cell takes a calculated value"
        );
        self.dense_calculated_cells += usize::from(self.kind[index] & CALCULATED == 0);
        self.kind[index] = source | CALCULATED;
        self.payload[index] = encode_cell(kind, payload);
        true
    }

    /// Allocates the calculated room the inclusive rectangle needs, so the
    /// results written into it cannot fail. Dense slots always have room.
    pub(crate) fn reserve_derived(&mut self, r0: usize, c0: usize, r1: usize, c1: usize) -> bool {
        self.changed();
        self.paged
            .as_mut()
            .is_none_or(|paged| paged.reserve_calculated(r0, c0, r1, c1))
    }

    pub(crate) fn formula_value_kind(&self, index: usize) -> crate::types::FormulaValueKind {
        use crate::types::{FormulaValueKind, KIND_BOOL, KIND_STRING};

        match self.calculated_cell_at(index).map(|cell| cell.0) {
            Some(KIND_STRING) => FormulaValueKind::Text,
            Some(KIND_BOOL) => FormulaValueKind::Bool,
            Some(KIND_EMPTY) => FormulaValueKind::Blank,
            _ => FormulaValueKind::Number,
        }
    }

    pub(crate) fn invalidate_derived(&mut self) {
        self.changed();
        if self.dense_calculated_cells != 0 {
            let cells = self.kind.iter_mut().zip(&mut self.payload);
            for (kind, payload) in cells.filter(|(kind, _)| **kind & CALCULATED != 0) {
                *kind &= !CALCULATED;
                *payload = 0;
            }
            self.dense_calculated_cells = 0;
        }
        if let Some(paged) = &mut self.paged {
            paged.clear_calculated();
        }
    }

    #[inline]
    pub(crate) fn style_at(&self, index: usize) -> u32 {
        if let Some(paged) = &self.paged {
            let (row, column) = self.coordinates(index);
            paged.read(row, column).style
        } else {
            self.style[index]
        }
    }

    /// Whether a write with `revision` may leave the cell unsaved. `None` leaves none.
    pub(crate) fn can_dirty_cell(&self, row: usize, column: usize, revision: Option<u64>) -> bool {
        match (&self.paged, revision) {
            (Some(paged), Some(edit)) => paged.can_dirty_cell(row, column, edit),
            (None, _) | (_, None) => true,
        }
    }

    /// Reserves the dirty overlay for every cell of rectangles that may overlap. Once it
    /// succeeds, no write to them under `revision` can fail, however often a cell is written.
    pub(crate) fn prepare_dirty_rects(&mut self, rects: &[DirtyRect], revision: u64) -> bool {
        self.changed();
        self.paged
            .as_mut()
            .is_none_or(|paged| paged.prepare_dirty_rects(rects, revision))
    }

    /// Reserves room for the writes a range edit makes under `revision`: one
    /// for each cell from `start` to `end` that `writes` selects. Once it
    /// succeeds, none of those writes can fail, so the edit changes every
    /// selected cell or, when this fails, none.
    pub(crate) fn prepare_dirty_writes(
        &mut self,
        start: (usize, usize),
        end: (usize, usize),
        revision: u64,
        writes: impl Fn(&Self, usize, usize) -> bool,
    ) -> bool {
        self.changed();
        let Some(paged) = self.paged.as_ref().filter(|own| !own.to_come.is_empty()) else {
            return true;
        };

        let (mut additional, mut written) = (0usize, 0usize);
        for column in start.1..=end.1 {
            let written_rows = (start.0..=end.0)
                .filter(|&row| paged.to_come.contains(row, column) && writes(self, row, column));
            for row in written_rows {
                written += 1;
                additional += usize::from(!paged.is_dirty(row, column));
            }
        }

        self.reserve_unsaved(additional, written, revision)
    }

    /// Reserves room for `written` writes under `revision`, `additional` of them to
    /// cells that aren't unsaved yet. Once it succeeds, none of them can fail.
    pub(crate) fn reserve_unsaved(
        &mut self,
        additional: usize,
        written: usize,
        revision: u64,
    ) -> bool {
        self.paged
            .as_mut()
            .filter(|paged| !paged.to_come.is_empty())
            .is_none_or(|paged| paged.reserve_dirty(additional, written, revision))
    }

    pub(crate) fn prepare_dirty_cells(&mut self, cells: &[(usize, usize)], revision: u64) -> bool {
        self.changed();
        self.paged
            .as_mut()
            .is_none_or(|paged| paged.prepare_dirty_cells(cells, revision))
    }

    /// Replaces source storage and invalidates its calculated slot. A revisioned
    /// paged write must first reserve its overlay with `prepare_dirty_cells`,
    /// `prepare_dirty_rects` or `prepare_dirty_writes`.
    #[inline]
    pub(crate) fn write_cell(
        &mut self,
        row: usize,
        column: usize,
        cell: SourceCell,
        dirty_revision: Option<u64>,
    ) -> bool {
        self.changed();
        self.remove_source_calculation(row, column);

        if let Some(paged) = &mut self.paged {
            return paged.write(row, column, cell, dirty_revision);
        }

        let index = self.index(row, column);
        self.kind[index] = cell.kind;
        self.payload[index] = cell.payload;
        self.style[index] = cell.style;
        true
    }

    /// A style edit changes source formatting, not calculated cell identity.
    pub(crate) fn write_style(
        &mut self,
        row: usize,
        column: usize,
        style: u32,
        revision: Option<u64>,
    ) -> bool {
        self.changed();
        let index = self.index(row, column);
        let kind = self.source_kind_at(index);
        let payload = self.source_payload_at(index);

        if let Some(paged) = &mut self.paged {
            return paged.write(row, column, SourceCell::new(kind, payload, style), revision);
        }

        self.style[index] = style;
        true
    }

    pub(crate) fn hydrate_cell(&mut self, row: usize, column: usize, cell: SourceCell) -> bool {
        self.changed();
        if let Some(paged) = &mut self.paged {
            if !paged.hydrate(row, column, cell) {
                return false;
            }
            self.remove_source_calculation(row, column);
        } else {
            self.remove_source_calculation(row, column);
            let index = self.index(row, column);
            self.kind[index] = cell.kind;
            self.payload[index] = cell.payload;
            self.style[index] = cell.style;
        }

        true
    }

    /// A calculated slot may exist only over an empty or formula source, so every
    /// source replacement removes it. An edit that may be taken back has noted the
    /// result before its writes.
    #[inline]
    fn remove_source_calculation(&mut self, row: usize, column: usize) {
        self.drop_calculated(self.index(row, column));
    }

    pub(crate) fn is_loaded(&self, row: usize, column: usize) -> bool {
        self.paged
            .as_ref()
            .is_none_or(|paged| paged.read(row, column).loaded)
    }

    /// Whether a paged cell holds an unacknowledged edit. A check, not a read:
    /// it records no page access.
    pub(crate) fn is_cell_dirty(&self, row: usize, column: usize) -> bool {
        self.paged
            .as_ref()
            .is_some_and(|paged| paged.is_dirty(row, column))
    }

    /// How many unsaved cells a sheet with a data source can keep; `None` for a
    /// sheet without that limit.
    pub(crate) fn unsaved_cells_max(&self) -> Option<usize> {
        let paged = self.paged.as_ref()?;
        (!paged.to_come.is_empty()).then_some(paged.max_dirty_cells)
    }

    /// The cells that a data source hasn't saved yet, in no order.
    pub(crate) fn unsaved_cells(&self) -> Vec<UnsavedCell> {
        self.paged
            .as_ref()
            .map_or_else(Vec::new, |own| own.unsaved_cells())
    }

    /// The edit whose save the cell waits for.
    pub(crate) fn waits_for_save(&self, row: usize, column: usize) -> Option<u64> {
        self.paged.as_ref()?.waits_for_save(row, column)
    }

    /// The cells hold what they did, and now wait for the same saves as then.
    pub(crate) fn restore_marks(&mut self, before: &[((u32, u32), Option<u64>)]) {
        if let Some(own) = &mut self.paged {
            for &((row, column), revision) in before {
                own.restore_mark(usize_from_u32(row), usize_from_u32(column), revision);
            }
        }
    }

    pub(crate) fn restore_unsaved(&mut self, before: &[UnsavedCell]) {
        if let Some(own) = &mut self.paged {
            own.restore_unsaved(before);
        }
    }

    /// The cells that a data source hasn't saved yet, in no order.
    pub(crate) fn unsaved_places(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let paged = self.paged.iter();
        paged
            .flat_map(|own| own.unsaved_places())
            .map(|(row, column)| (u32_from_usize(row), u32_from_usize(column)))
    }

    /// Whether cells wait here to be saved in a data source.
    pub(crate) const fn has_unsaved_marks(&self) -> bool {
        self.paged.is_some()
    }

    pub(crate) fn has_unsaved_cells(&self) -> bool {
        self.paged.as_ref().is_some_and(|own| own.dirty_cells() > 0)
    }

    pub(crate) fn is_unsaved(&self, row: usize, column: usize) -> bool {
        let paged = self.paged.as_ref();
        paged.is_some_and(|own| own.is_dirty(row, column))
    }

    pub(crate) fn mark_saved(&mut self, places: impl IntoIterator<Item = (u32, u32)>) {
        self.changed();
        if let Some(paged) = &mut self.paged {
            for (row, column) in places {
                paged.mark_clean(usize_from_u32(row), usize_from_u32(column));
            }
        }
    }

    pub(crate) fn mark_range_clean(
        &mut self,
        start_row: usize,
        end_row: usize,
        start_col: usize,
        end_col: usize,
    ) {
        self.changed();
        let Some(paged) = &mut self.paged else {
            return;
        };
        for column in start_col..end_col {
            for row in start_row..end_row {
                paged.mark_clean(row, column);
            }
        }
    }

    pub(crate) fn unload_cell(&mut self, row: usize, column: usize) {
        self.remove_source_calculation(row, column);
        if let Some(paged) = &mut self.paged {
            paged.unload(row, column);
        }
    }

    pub(crate) fn acknowledge_revision(&mut self, revision: u64) {
        self.changed();
        if let Some(paged) = &mut self.paged {
            paged.acknowledge_revision(revision);
        }
    }

    pub(crate) fn pin_read_window(
        &mut self,
        start: usize,
        end: usize,
        rows: &[u32],
        columns: &[u32],
    ) {
        if let Some(paged) = &mut self.paged {
            paged.pin_read_window(start, end, rows, columns);
        }
    }

    pub(crate) fn pin_viewport_bands(&mut self, bands: &[u32]) {
        if let Some(paged) = &mut self.paged {
            paged.pin_viewport_bands(bands);
        }
    }

    pub(crate) fn paged_stats(&self) -> Option<PagedStats> {
        self.paged.as_ref().map(|paged| PagedStats {
            resident_chunks: paged.resident_chunks(),
            loaded_cells: paged.loaded_cells(),
            dirty_cells: paged.dirty_cells(),
            clean_bytes: paged.byte_len(),
            dirty_bytes: paged.dirty_byte_len(),
        })
    }

    pub(crate) fn is_fully_loaded(&self) -> bool {
        self.paged
            .as_ref()
            .is_none_or(|paged| paged.is_fully_loaded(self.row_count, self.n_cols))
    }

    pub(crate) fn range_fully_loaded(&self, r0: usize, c0: usize, r1: usize, c1: usize) -> bool {
        self.paged
            .as_ref()
            .is_none_or(|paged| paged.range_loaded(r0, c0, r1, c1))
    }

    #[inline]
    pub(crate) fn num_at(&self, i: usize) -> f64 {
        payload_num(self.resolved_payload_at(i))
    }

    #[inline]
    pub(crate) fn str_id_at(&self, i: usize) -> u32 {
        payload_str_id(self.resolved_payload_at(i))
    }

    #[inline]
    pub(crate) const fn contains_cell(&self, row: usize, column: usize) -> bool {
        row < self.row_count && column < self.n_cols
    }

    /// Whether the sheet has this cell, stored or not. One with a data source is as large
    /// as its source, and any other one as Excel's.
    pub(crate) fn is_inside(&self, row: usize, column: usize) -> bool {
        if self.is_datasource_paged() {
            self.contains_cell(row, column)
        } else {
            row < usize_from_u32(SHEET_ROWS) && column < usize_from_u32(SHEET_COLS)
        }
    }

    #[inline]
    pub(crate) const fn index(&self, row: usize, column: usize) -> usize {
        self.column_start(column) + row
    }

    /// The index of the column's first cell. Its other cells follow, row by row.
    #[inline]
    pub(crate) const fn column_start(&self, column: usize) -> usize {
        column * self.column_room
    }

    /// Shows the literal `kind` and `payload` in a dense cell for a trial
    /// read, leaving its formula, spill and dependents as they are, and
    /// returns what the slot held for [`Self::restore_dense_slot`]. A formula
    /// cell stays a formula whose stored result is the value, as formula
    /// reads expect; any other cell holds the value as its literal. `None`
    /// for paged storage or a cell outside the sheet, which stay unchanged.
    pub(crate) fn show_dense_trial(
        &mut self,
        row: usize,
        column: usize,
        kind: u8,
        payload: u64,
    ) -> Option<(u8, u64)> {
        self.changed();
        if self.paged.is_some() || !self.contains_cell(row, column) {
            return None;
        }
        let index = self.index(row, column);
        let slot_kind = self.kind.get_mut(index)?;
        let slot_payload = self.payload.get_mut(index)?;
        let saved = (*slot_kind, *slot_payload);
        if saved.0 & !CALCULATED == KIND_FORMULA {
            *slot_kind = KIND_FORMULA | CALCULATED;
            *slot_payload = encode_cell(kind, payload);
        } else {
            *slot_kind = kind;
            *slot_payload = payload;
        }
        Some(saved)
    }

    /// Puts back what [`Self::show_dense_trial`] returned.
    pub(crate) fn restore_dense_slot(&mut self, row: usize, column: usize, saved: (u8, u64)) {
        self.changed();
        if self.paged.is_some() || !self.contains_cell(row, column) {
            return;
        }
        let index = self.index(row, column);
        if let (Some(slot_kind), Some(slot_payload)) =
            (self.kind.get_mut(index), self.payload.get_mut(index))
        {
            (*slot_kind, *slot_payload) = saved;
        }
    }
}

/// Dense source slices spanning the whole grid. Literal reads never consult
/// calculated slots, so this view needs no chunk bounds or directory probes.
#[derive(Clone, Copy)]
pub(crate) struct DenseSourceRun<'a> {
    kinds: &'a [u8],
    payloads: &'a [u64],
}

impl<'a> DenseSourceRun<'a> {
    /// The raw kind bytes and payloads of the whole grid, of equal length. A
    /// literal's raw kind is its kind; a calculated slot carries the
    /// calculated bit, so a fold can classify a cell from its kind byte.
    #[inline]
    pub(crate) fn raw(&self) -> RawCells<'a> {
        RawCells {
            kinds: self.kinds,
            payloads: &self.payloads[..self.kinds.len()],
        }
    }

    /// The literal source at `index`, or `None` for empty and formula cells.
    /// Only empty and formula sources carry the calculated bit, so a literal
    /// kind is recognised from the raw byte without masking it first.
    #[inline]
    pub(crate) fn literal(&self, index: usize) -> Option<(u8, u64)> {
        let kind = self.kinds[index];
        matches!(kind, KIND_NUMBER | KIND_STRING | KIND_BOOL | KIND_ERROR)
            .then(|| (kind, self.payloads[index]))
    }
}

/// One dense column, indexed by row. A calculated value lives in its cell's
/// own slot, so the resolved view needs no second lookup.
#[derive(Clone, Copy)]
pub(crate) struct DenseColumn<'a> {
    kinds: &'a [u8],
    payloads: &'a [u64],
    styles: &'a [u32],
}

impl<'a> DenseColumn<'a> {
    #[inline]
    pub(crate) fn cell(&self, row: usize) -> StyledCell {
        let (kind, payload) = dense_resolved(self.kinds[row], self.payloads[row]);
        StyledCell {
            kind,
            payload,
            style: self.styles[row],
        }
    }

    /// Every row's source kind and literal payload, in order. A calculated slot
    /// reads as its formula or empty source, so scans can skip non-numeric
    /// literals before decoding a calculated value. Zipping the slices lets
    /// whole-column scans run without a bounds check per cell.
    #[inline]
    pub(crate) fn sources(&self) -> impl Iterator<Item = (u8, u64)> + '_ {
        self.kinds
            .iter()
            .zip(self.payloads)
            .map(|(&kind, &payload)| dense_source(kind, payload))
    }

    /// The raw kind bytes and payloads of the column, of equal length so a
    /// loop bounded by the kinds needs no bounds check on the payloads. A
    /// literal's raw kind is its kind; use [`source_kind`] for the others.
    #[inline]
    pub(crate) fn raw_slices(&self) -> RawCells<'a> {
        RawCells {
            kinds: self.kinds,
            payloads: &self.payloads[..self.kinds.len()],
        }
    }

    /// Style ids of `rows`, as one slice so scans hoist the bounds check.
    #[inline]
    pub(crate) fn styles(&self, rows: std::ops::RangeInclusive<usize>) -> &'a [u32] {
        &self.styles[rows]
    }
}

/// The source kind of a raw dense kind byte: drops the calculated bit that
/// formula and empty sources carry, without loading the payload.
#[inline]
pub(crate) const fn source_kind(raw: u8) -> u8 {
    raw & !CALCULATED
}

impl CellStorage {
    #[inline]
    pub(crate) const fn n_cols(&self) -> usize {
        self.n_cols
    }

    #[inline]
    pub(crate) const fn row_count(&self) -> usize {
        self.row_count
    }

    #[inline]
    fn changed(&self) {
        values_changed();
    }

    pub(crate) fn remove_calculated(&mut self, index: usize) {
        self.note_result(index);
        self.drop_calculated(index);
    }

    fn drop_calculated(&mut self, index: usize) {
        self.changed();
        let column_room = self.column_room;

        if let Some(paged) = &mut self.paged {
            paged.remove_calculated(index % column_room, index.div_euclid(column_room));
        } else if self.kind[index] & CALCULATED != 0 {
            self.kind[index] &= !CALCULATED;
            self.payload[index] = 0;
            self.dense_calculated_cells -= 1;
        }
    }

    /// Writes a `rows x columns` block of literal sources at `start`, dropping any
    /// calculated value each cell held. A datasource-paged sheet takes it only
    /// without a `revision` (a page load); a local sheet, which keeps no dirty
    /// overlay, takes any write. Paged columns go through the paged column
    /// writer, and a row with an unacknowledged edit has the edit's value
    /// replaced, as one unrevisioned cell write does. Returns `false` without
    /// writing for a revisioned write to a datasource-paged sheet, which needs
    /// dirty slots per cell.
    ///
    /// Bulk ingest runs here once per column: one bounds check per column
    /// instead of per-cell sheet lookups, and the calculated-count update is
    /// skipped entirely while the sheet holds no calculated values.
    ///
    /// `cell` comes by reference, so the loop calls the caller's closure
    /// itself, which its caller may mark `#[inline(always)]`. Through `&F`'s
    /// `Fn` forwarding, the call stays out of line whatever the closure says.
    pub(crate) fn write_literal_block(
        &mut self,
        start: (usize, usize),
        dimensions: (usize, usize),
        revision: Option<u64>,
        cell: &impl Fn(usize, usize) -> StyledCell,
    ) -> bool {
        self.changed();
        let (rows, columns) = dimensions;
        if let Some(paged) = &mut self.paged {
            return write_paged_block(paged, start, dimensions, revision, cell);
        }

        let has_calculated = self.dense_calculated_cells != 0;
        for col_offset in 0..columns {
            let base = self.index(start.0, start.1 + col_offset);
            let kinds = &mut self.kind[base..base + rows];
            let payloads = &mut self.payload[base..base + rows];
            let styles = &mut self.style[base..base + rows];
            for row_offset in 0..rows {
                let calculated = has_calculated && kinds[row_offset] & CALCULATED != 0;
                self.dense_calculated_cells -= usize::from(calculated);

                let StyledCell {
                    kind,
                    payload,
                    style,
                } = cell(row_offset, col_offset);
                kinds[row_offset] = kind;
                payloads[row_offset] = payload;
                styles[row_offset] = style;
            }
        }
        true
    }

    /// Writes validated rows of one column, leaving unlisted cells alone.
    /// Like `write_literal_block`, replaces sources and discards calculated slots.
    /// `cell(entry)` gives `(row, kind, payload, style)` for each of
    /// `entries`. Paged rows are unrevisioned writes; `dirty` decides rows
    /// with an edit.
    ///
    /// The dense loop walks `entries` directly. Going through the paged
    /// writer's per-index callback adds about 14 instructions per cell.
    pub(crate) fn write_column_cells(
        &mut self,
        column: usize,
        entries: &[u32],
        cell: impl Fn(usize) -> (usize, u8, u64, u32),
        dirty: DirtyRowWrite,
    ) {
        self.changed();
        debug_assert!(
            column < self.n_cols,
            "column writes need an in-bounds column"
        );
        if let Some(paged) = &mut self.paged {
            paged.write_column(
                column,
                entries.len(),
                &|index| cell(entries[index] as usize),
                dirty,
            );
            return;
        }
        let column_cells = self.index(0, column)..self.index(self.row_count, column);
        let kinds = &mut self.kind[column_cells.clone()];
        let payloads = &mut self.payload[column_cells.clone()];
        let styles = &mut self.style[column_cells];
        let has_calculated = self.dense_calculated_cells != 0;
        for &entry in entries {
            let (row, kind, payload, style) = cell(entry as usize);
            if has_calculated && kinds[row] & CALCULATED != 0 {
                self.dense_calculated_cells -= 1;
            }
            kinds[row] = kind;
            payloads[row] = payload;
            styles[row] = style;
        }
    }

    /// Releases the paged calculated blocks that hold no result.
    pub(crate) fn compact_calculated(&mut self) {
        self.changed();
        if let Some(paged) = &mut self.paged {
            paged.compact_calculated();
        }
    }

    /// The whole dense source grid; `None` for paged storage.
    pub(crate) fn dense_sources(&self) -> Option<DenseSourceRun<'_>> {
        self.paged.is_none().then_some(DenseSourceRun {
            kinds: &self.kind,
            payloads: &self.payload,
        })
    }

    /// One dense column's slices; `None` for paged storage or a missing column.
    /// Render loops index rows directly: a callback per cell measured ~25%
    /// slower on wasm32 than a plain loop over these slices.
    pub(crate) fn dense_column(&self, column: usize) -> Option<DenseColumn<'_>> {
        if self.paged.is_some() || column >= self.n_cols {
            return None;
        }

        let cells = self.index(0, column)..self.index(self.row_count, column);
        Some(DenseColumn {
            kinds: &self.kind[cells.clone()],
            payloads: &self.payload[cells.clone()],
            styles: &self.style[cells],
        })
    }

    /// Visits an explicit view-row list on paged storage, retaining a run until
    /// view order leaves its source page. Dense storage uses [`Self::dense_column`].
    pub(crate) fn visit_paged_rows(
        &self,
        rows: &[u32],
        column: usize,
        mut visit: impl FnMut(usize, usize, Option<StyledCell>),
    ) {
        debug_assert!(self.paged.is_some(), "the column's storage is paged");
        let base = self.column_start(column);
        let mut cached: Option<CellRun<'_>> = None;

        for (view_row, &row) in rows.iter().enumerate() {
            let sheet_row = row as usize;
            if sheet_row >= self.row_count {
                continue;
            }

            let index = base + sheet_row;
            let run = cached.get_or_insert_with(|| self.run(index, base + self.row_count));
            if !run.contains(index) {
                *run = self.run(index, base + self.row_count);
            }
            visit(view_row, sheet_row, run.paged_cell(index));
        }
    }

    /// The run from `start` to the first of `end`, the end of the column, or
    /// the end of a paged block. Reading a paged run counts as an access to
    /// its page.
    pub(crate) fn run(&self, start: usize, end: usize) -> CellRun<'_> {
        self.page_run(start, end, true)
    }

    /// Like [`Self::run`], but leaves the page's access order alone: a tile
    /// cursor records the access once per page with [`Self::touch_tile`].
    pub(crate) fn tile_run(&self, start: usize, end: usize) -> CellRun<'_> {
        self.page_run(start, end, false)
    }

    /// Records one access to each paged page holding `row` in `col_start..=col_end`.
    pub(crate) fn touch_tile(&self, row: usize, col_start: usize, col_end: usize) {
        let Some(paged) = &self.paged else {
            return;
        };

        let (page, _) = paged.split(row);
        for column in col_start..=col_end {
            paged.touch(paged.page_id(column, page));
        }
    }

    /// The first row of the next page after `row`; dense storage is one page.
    pub(crate) fn next_page_row(&self, row: usize) -> usize {
        self.paged.as_ref().map_or(usize::MAX, |paged| {
            let (page, _) = paged.split(row);
            (page + 1) * paged.chunk_rows
        })
    }

    fn page_run(&self, start: usize, end: usize, touch: bool) -> CellRun<'_> {
        debug_assert!(
            start < end && end <= self.column_start(self.n_cols),
            "a run spans at least one cell inside the storage"
        );
        let (row, column) = self.coordinates(start);
        let column_base = self.column_start(column);
        let run_end = end.min(column_base + self.column_room);

        let Some(paged) = &self.paged else {
            return CellRun {
                start,
                end: run_end,
                source_base: 0,
                dirty_base: 0,
                calculated_base: 0,
                kinds: &self.kind,
                payloads: &self.payload,
                styles: &self.style,
                loaded: None,
                is_dense: true,
                is_local: false,
                dirty: None,
                calculated: &[],
            };
        };

        let view = paged.run_view(row, column, touch);
        CellRun {
            start,
            end: run_end.min(column_base + view.end_row),
            source_base: column_base + view.source_first_row,
            dirty_base: column_base + view.dirty_first_row,
            calculated_base: column_base + view.calculated_first_row,
            kinds: view.kinds,
            payloads: view.payloads,
            styles: view.styles,
            loaded: view.loaded,
            is_dense: false,
            is_local: view.is_known,
            dirty: view.dirty,
            calculated: view.calculated,
        }
    }
}

#[cfg(test)]
mod calculated_slot_tests {
    use super::*;
    use crate::transfer::{Reader, Writer};

    /// Dense or paged storage of one 1536-row column with formulas in rows
    /// 0 and 512, and in row 1535 a spill child with an empty source and a
    /// style.
    fn hydrated_storage(paged: bool) -> CellStorage {
        let mut cells = if paged {
            CellStorage::new_paged(PagedShape {
                n_cols: 1,
                row_count: 1536,
                chunk_rows: 512,
                byte_budget: 0,
                max_dirty_cells: 100,
            })
            .unwrap()
        } else {
            CellStorage::try_new(1, 1536).unwrap()
        };
        for index in [0, 512, 1535] {
            assert!(cells.hydrate_cell(index, 0, SourceCell::new(KIND_FORMULA, 0, 7)));
        }
        assert!(cells.hydrate_cell(1535, 0, SourceCell::new(KIND_EMPTY, 0, 9)));
        cells
    }

    /// Calculates string id 3 in row 0, `#REF!` in row 512 and `TRUE` in
    /// row 1535.
    fn write_calculated_slots(cells: &mut CellStorage) {
        assert!(cells.reserve_derived(0, 0, 1535, 0));
        assert!(cells.set_derived(0, KIND_STRING, encode_str_id(3)));
        assert!(cells.set_derived(512, KIND_ERROR, FormulaError::Ref.slot() as u64));
        assert!(cells.set_derived(1535, KIND_BOOL, encode_num(1.0)));
    }

    /// `hydrated_storage` with its calculated slots, string id 3 remapped
    /// to 4, written to a transfer and read back.
    fn restored_storage(paged: bool) -> CellStorage {
        let mut cells = hydrated_storage(paged);
        write_calculated_slots(&mut cells);
        cells.remap_string_ids(&[0, 1, 2, 4]);
        let mut out = Writer::new(1);
        cells.write_transfer(&mut out);
        let mut input = Reader::new(&out.0, 1).unwrap();
        let restored = CellStorage::read_transfer(&mut input).unwrap();
        input.finish().unwrap();
        restored
    }

    // Presence must distinguish a calculated zero/blank from an absent slot,
    // and every source projection must hide calculated text from persistence.
    #[test]
    fn source_views_hide_calculated_slots() {
        for paged in [false, true] {
            let mut cells = hydrated_storage(paged);
            write_calculated_slots(&mut cells);
            for (index, kind) in [(0, KIND_FORMULA), (512, KIND_FORMULA), (1535, KIND_EMPTY)] {
                assert_eq!(cells.source_kind_at(index), kind);
                assert_eq!(cells.source_payload_at(index), 0);
                let run = cells.run(index, index + 1);
                assert_eq!(run.source(index), (kind, 0));
                let literal = cells
                    .dense_sources()
                    .and_then(|sources| sources.literal(index));
                assert_eq!(literal, None);
            }
            let mut visited = Vec::new();
            cells.visit_string_ids(|id| visited.push(id));
            assert_eq!(visited, vec![3]);
        }
    }

    #[test]
    fn calculated_slots_survive_transfer_apart_from_sources() {
        for paged in [false, true] {
            let restored = restored_storage(paged);
            assert_eq!(
                restored.calculated_cell_at(0),
                Some((KIND_STRING, encode_str_id(4)))
            );
            assert_eq!(restored.calculated_error_at(512), Some(FormulaError::Ref));
            assert_eq!(
                restored.calculated_cell_at(1535),
                Some((KIND_BOOL, encode_num(1.0)))
            );
            assert_eq!(restored.run(0, 1).source(0), (KIND_FORMULA, 0));
            assert_eq!(restored.run(1535, 1536).source(1535), (KIND_EMPTY, 0));
        }
    }

    #[test]
    fn a_style_write_keeps_and_a_source_write_replaces_a_calculated_slot() {
        for paged in [false, true] {
            let mut restored = restored_storage(paged);
            assert!(restored.write_style(0, 0, 12, None));
            assert_eq!(
                restored.calculated_cell_at(0),
                Some((KIND_STRING, encode_str_id(4)))
            );
            let eight = SourceCell::new(KIND_NUMBER, encode_num(8.0), 0);
            assert!(restored.write_cell(0, 0, eight, None));
            assert_eq!(restored.calculated_cell_at(0), None);
            assert_eq!(restored.num_at(0), 8.0);
        }
    }

    #[test]
    fn removed_and_invalidated_calculated_slots_leave_sources_in_place() {
        for paged in [false, true] {
            let mut restored = restored_storage(paged);
            restored.remove_calculated(1535);
            assert_eq!(restored.calculated_cell_at(1535), None);
            assert_eq!(restored.source_kind_at(1535), KIND_EMPTY);
            assert!(restored.set_derived(1535, KIND_NUMBER, encode_num(0.0)));
            assert_eq!(
                restored.calculated_cell_at(1535),
                Some((KIND_NUMBER, encode_num(0.0)))
            );
            restored.invalidate_derived();
            assert_eq!(restored.calculated_cell_at(512), None);
            assert_eq!(restored.calculated_cell_at(1535), None);
            assert_eq!(restored.source_payload_at(512), 0);
        }
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use crate::store::CellStore;

    #[test]
    fn string_pool_sweep_keeps_calculated_text_across_distant_rows() {
        let mut store = CellStore::new();
        let rows = 1536;
        let sheet = store.add_sheet(2, rows);
        store.set_string(sheet, 0, 1, "discarded pool entry", 0);
        store.set_number(sheet, 0, 1, 0.0, 0);
        let positions = [0, rows.div_euclid(3), rows - 1];
        for row in positions {
            store.set_formula(sheet, row, 0, "=\"retained\"&\" text\"", 0);
        }
        store.recompute(sheet);
        store.compact_string_storage();

        for row in positions {
            assert_eq!(
                store.get_cell(sheet, row, 0).string().as_deref(),
                Some("retained text")
            );
        }
    }
}

#[cfg(test)]
mod local_paged_tests {
    use super::{CellStorage, SourceCell, KIND_EMPTY, KIND_FORMULA, KIND_NUMBER, MAX_DENSE_CELLS};
    use crate::tests::support::xorshift as next;
    use crate::types::CellKey;

    fn assert_same(dense: &CellStorage, local: &CellStorage, context: &str) {
        assert_eq!(
            (dense.row_count(), dense.n_cols()),
            (local.row_count(), local.n_cols()),
            "{context}"
        );
        let positions = (0..dense.n_cols())
            .flat_map(|column| (0..dense.row_count()).map(move |row| (row, column)));
        for (row, column) in positions {
            let at = |cells: &CellStorage| {
                let index = cells.index(row, column);
                (
                    cells.is_loaded(row, column),
                    cells.kind_at(index),
                    cells.source_kind_at(index),
                    cells.source_payload_at(index),
                    cells.resolved_payload_at(index),
                    cells.style_at(index),
                    cells.calculated_cell_at(index),
                )
            };
            assert_eq!(at(dense), at(local), "{context}: row {row}, col {column}");
        }
        let sorted = |cells: &CellStorage| {
            let mut keys: Vec<CellKey> = cells.persisted_coordinates();
            keys.sort_unstable();
            keys
        };
        assert_eq!(sorted(dense), sorted(local), "{context}");
        for cells in [dense, local] {
            let (rows, columns) = (0..cells.row_count(), 0..cells.n_cols());
            let stored = cells.stored_cells(rows, columns);
            assert_eq!(stored, cells.persisted_coordinates().len(), "{context}");
        }
        assert!(local.is_fully_loaded(), "{context}");
        assert!(
            local.range_fully_loaded(0, 0, local.row_count() - 1, local.n_cols() - 1),
            "{context}"
        );
    }

    /// One random edit to apply to both sheets.
    #[derive(Clone, Copy)]
    enum Edit {
        Number(u64, u32),
        Style(u32),
        Calculated(u64),
        InsertRows(usize),
        DeleteRows(usize),
        InsertCol,
        DeleteCol,
        /// By rows and columns.
        Grow(usize, usize),
        Clear,
    }

    fn random_edit(seed: &mut u32, dense: &mut CellStorage, local: &mut CellStorage) {
        let (row_count, n_cols) = (dense.row_count(), dense.n_cols());
        let at = (next(seed, row_count), next(seed, n_cols));
        let revision = (next(seed, 2) == 0).then_some(7);
        let edit = match next(seed, 10) {
            0..=2 => Edit::Number(next(seed, 1000) as u64, next(seed, 3) as u32),
            3 => Edit::Style(next(seed, 3) as u32),
            4 => Edit::Calculated(next(seed, 1000) as u64),
            5 => Edit::InsertRows(1 + next(seed, 300)),
            6 if row_count > 1 => Edit::DeleteRows(1 + next(seed, row_count - 1)),
            7 => Edit::InsertCol,
            8 if n_cols > 1 => Edit::DeleteCol,
            9 => Edit::Grow(next(seed, 200), next(seed, 2)),
            _ => Edit::Clear,
        };
        for cells in [dense, local] {
            apply_edit(cells, at, revision, edit);
        }
    }

    fn apply_edit(
        cells: &mut CellStorage,
        (row, column): (usize, usize),
        revision: Option<u64>,
        edit: Edit,
    ) {
        match edit {
            Edit::Number(payload, style) => {
                let written = cells.write_cell(
                    row,
                    column,
                    SourceCell::new(KIND_NUMBER, payload, style),
                    revision,
                );
                assert!(written, "number write");
            }
            Edit::Style(style) => {
                assert!(
                    cells.write_style(row, column, style, revision),
                    "style write"
                )
            }
            Edit::Calculated(value) => {
                assert!(
                    cells.write_cell(row, column, SourceCell::new(KIND_FORMULA, 0, 0), None),
                    "formula write"
                );
                let index = cells.index(row, column);
                assert!(
                    cells.set_derived(index, KIND_NUMBER, value),
                    "calculated value"
                );
            }
            Edit::InsertRows(count) => {
                cells.invalidate_derived();
                cells.insert_rows(row, count).unwrap();
            }
            Edit::DeleteRows(count) => {
                cells.invalidate_derived();
                cells.delete_rows(row, count).unwrap();
            }
            Edit::InsertCol => {
                cells.invalidate_derived();
                cells.insert_cols(column, 1).unwrap();
            }
            Edit::DeleteCol => {
                cells.invalidate_derived();
                cells.delete_cols(column, 1).unwrap();
            }
            Edit::Grow(rows, columns) => cells
                .grow(
                    cells.row_count() + rows,
                    cells.n_cols() + columns,
                    MAX_DENSE_CELLS,
                )
                .unwrap(),
            Edit::Clear => assert!(
                cells.write_cell(row, column, SourceCell::new(KIND_EMPTY, 0, 0), revision),
                "clear"
            ),
        }
    }

    /// 400 random sheets: the same writes, styles, calculated values and row
    /// and column edits applied to a dense sheet and to a copy that converts
    /// to local pages part of the way through leave the same cells.
    #[test]
    fn local_sheets_hold_the_cells_of_the_dense_sheets_they_replace() {
        const SHEETS: u32 = 400;
        const STEPS: usize = 60;

        for sheet in 0..SHEETS {
            let mut seed = 0x51ed_270b ^ (sheet + 1).wrapping_mul(0x9e37_79b9);
            let columns = 1 + next(&mut seed, 4);
            let rows = 1 + next(&mut seed, 2 * 4096 + 10);
            let mut dense = CellStorage::try_new(columns, rows).unwrap();
            let mut local = CellStorage::try_new(columns, rows).unwrap();
            let convert_at = next(&mut seed, STEPS);

            for _ in 0..convert_at {
                random_edit(&mut seed, &mut dense, &mut local);
            }
            local.convert_to_local_paged().unwrap();
            assert!(local.is_local_paged() && !local.is_datasource_paged());
            assert_same(&dense, &local, &format!("sheet {sheet} after conversion"));
            for _ in convert_at..STEPS {
                random_edit(&mut seed, &mut dense, &mut local);
            }
            assert_same(&dense, &local, &format!("sheet {sheet}"));
            local.acknowledge_revision(7);
            assert_same(
                &dense,
                &local,
                &format!("sheet {sheet} after acknowledgement"),
            );

            local.convert_to_dense().unwrap();
            assert!(!local.is_paged());
            assert_same(&dense, &local, &format!("sheet {sheet} dense again"));
            for _ in 0..STEPS {
                random_edit(&mut seed, &mut dense, &mut local);
            }
            assert_same(
                &dense,
                &local,
                &format!("sheet {sheet} edited after it was dense again"),
            );
        }
    }
}
