//! Block writes: sparse mixed blocks and packed row- or column-major blocks,
//! checked before any cell changes.

use super::*;
use crate::cells::StyledCell;

pub(crate) const BLOCK_OK: u32 = 0;
pub(crate) const BLOCK_INVALID: u32 = 1;
const BLOCK_SOURCE_INVALID: u32 = 2;
pub(crate) const BLOCK_RESOURCE_LIMIT: u32 = 3;

/// The source a packed entry writes: a number or boolean carries its number,
/// text the pool id `string_id` gives, and an error its `FormulaError` slot as
/// its number. Any other entry, and an error number that names no error,
/// writes an empty cell. Blocks without text keep no ids, so only text reads one.
fn packed_literal(kind: u8, number: f64, string_id: impl FnOnce() -> u32) -> (u8, u64) {
    match kind {
        KIND_NUMBER | KIND_BOOL => (kind, encode_num(number)),
        KIND_STRING => (KIND_STRING, encode_str_id(string_id())),
        KIND_ERROR => packed_error(number),
        _ => (KIND_EMPTY, 0),
    }
}

/// The source of a packed error entry: the error whose `FormulaError` slot is
/// `number`, or an empty cell. Out of line, so the error search stays out of
/// the column loops that write numbers and text: inlined, it made their
/// per-cell closure too large to inline, and each cell paid for a call.
#[cold]
#[inline(never)]
fn packed_error(number: f64) -> (u8, u64) {
    (0..FormulaError::COUNT as u64)
        .find(|&slot| slot as f64 == number)
        .map_or((KIND_EMPTY, 0), |slot| (KIND_ERROR, slot))
}

/// Entry indexes of a sparse block grouped by block column: column `c` owns
/// `entries[starts[c]..starts[c + 1]]`, in caller entry order.
struct SparseColumns {
    starts: Vec<u32>,
    entries: Vec<u32>,
}

/// Validated literal entries of a sparse block, in caller entry order.
struct SparseLiteralBlock<'a> {
    start: (usize, usize),
    dimensions: (usize, usize),
    offsets: &'a [u32],
    kinds: &'a [u8],
    numbers: &'a [f64],
    styles: &'a [u32],
    string_ids: Vec<u32>,
}

/// Counts each of `columns` columns' `offsets` into `starts[column + 1]`,
/// failing on an offset past `cells` or a repeat. Repeats are marked in a
/// bitset of `cells` bits.
#[inline]
fn count_distinct_offsets(
    offsets: &[u32],
    cells: usize,
    columns: usize,
    starts: &mut [u32],
) -> Option<()> {
    let mut seen = vec![0u64; cells.div_ceil(u64::BITS as usize)];
    for &offset in offsets {
        let offset_index = offset as usize;
        if offset_index >= cells {
            return None;
        }
        let word = &mut seen[offset_index.div_euclid(u64::BITS as usize)];
        let bit = 1u64 << (offset_index % u64::BITS as usize);
        if *word & bit != 0 {
            return None;
        }
        *word |= bit;
        starts[offset_index % columns + 1] += 1;
    }
    Some(())
}

/// [`count_distinct_offsets`] without the repeat check, which the caller
/// makes after sorting each column's offsets.
#[inline]
fn count_offsets(offsets: &[u32], cells: usize, columns: usize, starts: &mut [u32]) -> Option<()> {
    for &offset in offsets {
        let offset_index = offset as usize;
        if offset_index >= cells {
            return None;
        }
        starts[offset_index % columns + 1] += 1;
    }
    Some(())
}

impl SparseLiteralBlock<'_> {
    /// Counting-sort entry indexes by column while rejecting invalid or
    /// repeated offsets. Repeats are found with an offset bitset when it has
    /// no more words than there are entries, else by sorting each column's
    /// offsets, so a sparse paged block never allocates by its cell count.
    fn column_entries(&self) -> Option<SparseColumns> {
        let (rows, columns) = self.dimensions;
        let cells = rows * columns;
        let words = cells.div_ceil(u64::BITS as usize);
        let bitset = words <= self.offsets.len();
        let mut starts = vec![0u32; columns + 1];
        // Two loops, so the bitset loop indexes a bitset of known length. A
        // shared loop needs a `get_mut` per offset, which adds about three
        // instructions per cell to a dense load.
        if bitset {
            count_distinct_offsets(self.offsets, cells, columns, &mut starts)?;
        } else {
            count_offsets(self.offsets, cells, columns, &mut starts)?;
        }
        for column in 0..columns {
            starts[column + 1] += starts[column];
        }
        let mut entries = vec![0u32; self.offsets.len()];
        for (index, &offset) in self.offsets.iter().enumerate() {
            let column = offset as usize % columns;
            entries[starts[column] as usize] = index as u32;
            starts[column] += 1;
        }
        starts.rotate_right(1);
        starts[0] = 0;
        let sparse = SparseColumns { starts, entries };
        (bitset || self.columns_have_distinct_offsets(&sparse)).then_some(sparse)
    }

    /// Whether no column lists an offset twice, by sorting each column's offsets.
    fn columns_have_distinct_offsets(&self, columns: &SparseColumns) -> bool {
        let mut column_offsets = Vec::new();
        columns.starts.windows(2).all(|bounds| {
            column_offsets.clear();
            column_offsets.extend(
                columns.entries[bounds[0] as usize..bounds[1] as usize]
                    .iter()
                    .map(|&index| self.offsets[index as usize]),
            );
            column_offsets.sort_unstable();
            column_offsets.windows(2).all(|pair| pair[0] != pair[1])
        })
    }

    fn cell(&self, index: usize) -> (usize, u8, u64, u32) {
        let (kind, payload) = packed_literal(self.kinds[index], self.numbers[index], || {
            self.string_ids[index]
        });
        (
            self.start.0 + (self.offsets[index] as usize).div_euclid(self.dimensions.1),
            kind,
            payload,
            self.styles[index],
        )
    }
}

/// Cell order of the flat input arrays of a packed block write.
///
/// The store itself is column-major; the two orders exist because a document
/// block arrives row-major while a columnar import arrives column-major straight
/// from its source columns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockInputOrder {
    /// Cell `(row, column)` sits at `row * columns + column`.
    RowMajor,
    /// Cell `(row, column)` sits at `column * rows + row`.
    ColumnMajor,
}

/// The packed text of a block write: `buf` holds the UTF-8 bytes of every
/// `KIND_STRING` entry in entry order, and the n-th owns
/// `offsets[n]..offsets[n + 1]`. A block without strings passes an empty
/// buffer and `&[0]`.
#[derive(Clone, Copy)]
struct BlockText<'a> {
    buf: &'a [u8],
    offsets: &'a [u32],
}

impl<'a> BlockText<'a> {
    /// Whether the offsets run from 0 to the end of the buffer, ascending.
    fn offsets_fit(self) -> bool {
        self.offsets.first() == Some(&0)
            && self.offsets.last() == Some(&(self.buf.len() as u32))
            && self.offsets.windows(2).all(|bounds| bounds[0] <= bounds[1])
    }

    /// The text, when the buffer is UTF-8.
    fn utf8(self) -> Option<BlockStrings<'a>> {
        let text = std::str::from_utf8(self.buf).ok()?;
        Some(BlockStrings {
            text,
            bounds: self.offsets,
        })
    }
}

/// The UTF-8 text of a block write with the bounds of its strings, as in
/// [`BlockText`].
#[derive(Clone, Copy)]
struct BlockStrings<'a> {
    text: &'a str,
    bounds: &'a [u32],
}

impl<'a> BlockStrings<'a> {
    /// Whether there is one string for each of `strings` entries, each
    /// starting and ending on a character boundary.
    fn slices_fit(self, strings: usize) -> bool {
        self.bounds.len() == strings + 1
            && self
                .bounds
                .iter()
                .all(|&bound| self.text.is_char_boundary(bound as usize))
    }

    /// Each string, in entry order. The bounds were checked.
    fn slices(self) -> impl Iterator<Item = &'a str> {
        self.bounds
            .windows(2)
            .map(move |bounds| &self.text[bounds[0] as usize..bounds[1] as usize])
    }
}

/// The formula and reference cells of a block write. Each offset names an
/// entry of a sparse block, or a cell of a packed block in its input order.
#[derive(Clone, Copy)]
struct BlockSources<'a> {
    formula_offsets: &'a [u32],
    formula_sources: &'a [String],
    reference_offsets: &'a [u32],
    /// The sheet, row and column of each reference's target.
    reference_targets: &'a [u32],
}

impl<'a> BlockSources<'a> {
    /// Whether each formula has its source and each reference its target.
    const fn shape_fits(&self) -> bool {
        self.formula_offsets.len() == self.formula_sources.len()
            && self.reference_targets.len() == self.reference_offsets.len().saturating_mul(3)
    }

    const fn is_empty(&self) -> bool {
        self.formula_offsets.is_empty() && self.reference_offsets.is_empty()
    }

    const fn len(&self) -> usize {
        self.formula_offsets
            .len()
            .saturating_add(self.reference_offsets.len())
    }

    /// Each reference's offset with its target.
    fn references(&self) -> impl Iterator<Item = (u32, AbsCellKey)> + 'a {
        let targets = self.reference_targets.as_chunks::<3>().0;
        self.reference_offsets
            .iter()
            .zip(targets)
            .map(|(&offset, &[sheet, row, column])| {
                (
                    offset,
                    AbsCellKey::new(SheetHandle::from_raw(sheet), row, column),
                )
            })
    }

    /// The offsets of every formula and reference, or `None` when one is
    /// repeated or `listed` refuses it.
    fn distinct_offsets(&self, listed: impl Fn(u32) -> bool) -> Option<FxHashSet<u32>> {
        let mut seen = FxHashSet::with_capacity_and_hasher(self.len(), FxBuildHasher);
        for &offset in self.formula_offsets.iter().chain(self.reference_offsets) {
            if !listed(offset) || !seen.insert(offset) {
                return None;
            }
        }
        Some(seen)
    }
}

/// Whether the `rows` by `columns` block from `(start_row, start_col)` lies on
/// `sheet`, with at most `u32::MAX` cells and every coordinate within `u32`.
fn block_fits(
    sheet: &SheetData,
    start_row: usize,
    start_col: usize,
    rows: usize,
    columns: usize,
) -> bool {
    rows != 0
        && columns != 0
        && rows
            .checked_mul(columns)
            .is_some_and(|cells| u32::try_from(cells).is_ok())
        && start_row
            .checked_add(rows)
            .is_some_and(|end| end <= sheet.cells.row_count())
        && u32::try_from(start_row).is_ok()
        && rows - 1 <= u32::MAX as usize - start_row
        && start_col
            .checked_add(columns)
            .is_some_and(|end| end <= sheet.cells.n_cols())
        && u32::try_from(start_col).is_ok()
        && columns - 1 <= u32::MAX as usize - start_col
}

/// Flat input arrays of one sparse block write, as documented on
/// [`CellStore::set_sparse_block`].
struct SparseBlock<'a> {
    sheet: SheetHandle,
    start_row: usize,
    start_col: usize,
    rows: usize,
    columns: usize,
    offsets: &'a [u32],
    kinds: &'a [u8],
    numbers: &'a [f64],
    text: BlockText<'a>,
    styles: &'a [u32],
    sources: BlockSources<'a>,
}

/// The cells a sparse block writes, in entry order, and its entry offsets.
struct SparseDestinations {
    cells: Vec<(usize, usize)>,
    offsets: FxHashSet<u32>,
}

impl SparseBlock<'_> {
    /// Whether the block lies on `sheet`, every entry has its kind, number
    /// and style, and the text bounds and sources have their shape.
    fn shape_fits(&self, sheet: &SheetData) -> bool {
        let entries = self.offsets.len();
        block_fits(
            sheet,
            self.start_row,
            self.start_col,
            self.rows,
            self.columns,
        ) && self.kinds.len() == entries
            && self.numbers.len() == entries
            && self.styles.len() == entries
            && self.text.offsets_fit()
            && self.sources.shape_fits()
    }

    /// The sheet cell of the block cell at `offset`, row-major.
    const fn cell(&self, offset: u32) -> (usize, usize) {
        let index = offset as usize;
        (
            self.start_row + index.div_euclid(self.columns),
            self.start_col + index % self.columns,
        )
    }

    /// The cells of the entries; `None` when an offset lies outside the
    /// block or repeats.
    fn destinations(&self) -> Option<SparseDestinations> {
        let cell_count = self.rows * self.columns;
        let mut cells = Vec::with_capacity(self.offsets.len());
        let mut offsets = FxHashSet::with_capacity_and_hasher(self.offsets.len(), FxBuildHasher);
        for &offset in self.offsets {
            if offset as usize >= cell_count || !offsets.insert(offset) {
                return None;
            }
            cells.push(self.cell(offset));
        }
        Some(SparseDestinations { cells, offsets })
    }
}

/// Flat input arrays of one packed block write, as documented on
/// [`CellStore::set_block_packed`].
struct PackedBlock<'a> {
    order: BlockInputOrder,
    sheet: SheetHandle,
    start_row: usize,
    start_col: usize,
    rows: usize,
    columns: usize,
    kinds: &'a [u8],
    numbers: &'a [f64],
    text: BlockText<'a>,
    styles: &'a [u32],
    sources: BlockSources<'a>,
}

impl PackedBlock<'_> {
    /// Whether the block lies on `sheet`, every cell has its kind, number
    /// and style, and the text bounds and sources have their shape.
    fn shape_fits(&self, sheet: &SheetData) -> bool {
        let cell_count = self.rows.saturating_mul(self.columns);
        block_fits(
            sheet,
            self.start_row,
            self.start_col,
            self.rows,
            self.columns,
        ) && self.kinds.len() == cell_count
            && self.numbers.len() == cell_count
            && self.styles.len() == cell_count
            && self.text.offsets_fit()
            && self.sources.shape_fits()
    }

    /// The key of the sheet cell at input `offset`.
    fn cell_key(&self, offset: u32) -> Option<CellKey> {
        let (row, column) = self
            .order
            .coordinates(offset as usize, self.rows, self.columns);
        cell_key(self.start_row + row, self.start_col + column)
    }
}

/// The formula and reference cells of a checked packed block.
struct PackedSources {
    /// The source kind of each cell, 1 for a formula and 2 for a reference;
    /// empty for a block without sources.
    kinds: Vec<u8>,
    /// The entry each source cell writes, by cell.
    entries: FxHashMap<CellKey, FormulaEntry>,
}

/// The source kind of each cell of a packed block, as [`PackedSources`]
/// keeps it; `None` when an offset lies outside the block or repeats.
fn packed_source_kinds(sources: BlockSources<'_>, cell_count: usize) -> Option<Vec<u8>> {
    sources.distinct_offsets(|offset| (offset as usize) < cell_count)?;
    // A block without formulas or references, such as a columnar import,
    // needs no per-cell source kinds; reads treat a missing entry as a
    // literal.
    if sources.is_empty() {
        return Some(Vec::new());
    }
    let mut kinds = vec![0u8; cell_count];
    for &offset in sources.formula_offsets {
        kinds[offset as usize] = 1;
    }
    for &offset in sources.reference_offsets {
        kinds[offset as usize] = 2;
    }
    Some(kinds)
}

impl BlockInputOrder {
    #[inline]
    const fn index(
        self,
        row_offset: usize,
        col_offset: usize,
        rows: usize,
        columns: usize,
    ) -> usize {
        match self {
            Self::RowMajor => row_offset * columns + col_offset,
            Self::ColumnMajor => col_offset * rows + row_offset,
        }
    }

    #[inline]
    const fn coordinates(self, offset: usize, rows: usize, columns: usize) -> (usize, usize) {
        match self {
            Self::RowMajor => (offset.div_euclid(columns), offset % columns),
            Self::ColumnMajor => (offset % rows, offset.div_euclid(rows)),
        }
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Write one sparse mixed transaction/page/snapshot block without
    /// allocating by logical rectangle size on paged sheets. A literal-only
    /// block finds repeated offsets with a compact bitset when the bitset is
    /// no larger than the entry list. Inside `beginPageLoad`, dirty paged
    /// cells are skipped; otherwise the whole sparse write is preflighted.
    /// The status codes are those of [`Self::set_block_packed`].
    ///
    /// Text arrives packed, as in [`Self::set_block_packed`]: `text_buf` holds
    /// the UTF-8 bytes of every `KIND_STRING` entry in entry order, and the
    /// n-th string entry owns `text_offsets[n]..text_offsets[n + 1]`. A block
    /// without strings passes an empty buffer and `&[0]`.
    #[wasm_bindgen(js_name = setSparseBlock)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_sparse_block(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        rows: usize,
        columns: usize,
        offsets: &[u32],
        kinds: &[u8],
        numbers: &[f64],
        text_buf: &[u8],
        text_offsets: &[u32],
        styles: &[u32],
        formula_offsets: &[u32],
        formula_sources: Vec<String>,
        reference_offsets: &[u32],
        reference_targets: &[u32],
    ) -> u32 {
        self.write_sparse_block(&SparseBlock {
            sheet: SheetHandle::from_raw(sheet),
            start_row,
            start_col,
            rows,
            columns,
            offsets,
            kinds,
            numbers,
            text: BlockText {
                buf: text_buf,
                offsets: text_offsets,
            },
            styles,
            sources: BlockSources {
                formula_offsets,
                formula_sources: &formula_sources,
                reference_offsets,
                reference_targets,
            },
        })
    }

    /// Atomically write one row-major mixed literal/formula/reference block
    /// whose text payload arrives packed instead of once per cell.
    ///
    /// `text_buf` holds the UTF-8 bytes of every `KIND_STRING` cell of `kinds`
    /// in cell-offset order. `text_offsets` carries their byte boundaries: the
    /// n-th string cell owns `text_offsets[n]..text_offsets[n + 1]`, and the
    /// last entry equals the buffer length, so a block without strings passes an
    /// empty buffer and `&[0]`. Literal strings are interned in cell-offset order;
    /// source-owned text slots are consumed without interning. The compact
    /// status is `0` success, `1` invalid shape/bounds, `2` invalid or duplicate
    /// source metadata, and `3` paged dirty-capacity rejection.
    #[wasm_bindgen(js_name = setBlockPacked)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_block_packed(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        rows: usize,
        columns: usize,
        kinds: &[u8],
        numbers: &[f64],
        text_buf: &[u8],
        text_offsets: &[u32],
        styles: &[u32],
        formula_offsets: &[u32],
        formula_sources: Vec<String>,
        reference_offsets: &[u32],
        reference_targets: &[u32],
    ) -> u32 {
        self.write_packed_block(&PackedBlock {
            order: BlockInputOrder::RowMajor,
            sheet: SheetHandle::from_raw(sheet),
            start_row,
            start_col,
            rows,
            columns,
            kinds,
            numbers,
            text: BlockText {
                buf: text_buf,
                offsets: text_offsets,
            },
            styles,
            sources: BlockSources {
                formula_offsets,
                formula_sources: &formula_sources,
                reference_offsets,
                reference_targets,
            },
        })
    }

    /// Atomically write one column-major mixed literal/formula/reference block
    /// whose text payload arrives packed.
    ///
    /// This is [`Self::set_block_packed`] with the flat input arrays in the
    /// store's own column-major order: cell `(row, column)` sits at
    /// `column * rows + row`, so a columnar import can fill them column by column.
    /// Text packing, source metadata and every status code behave exactly as in
    /// [`Self::set_block_packed`].
    #[wasm_bindgen(js_name = setColumnBlockPacked)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_column_block_packed(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        rows: usize,
        columns: usize,
        kinds: &[u8],
        numbers: &[f64],
        text_buf: &[u8],
        text_offsets: &[u32],
        styles: &[u32],
        formula_offsets: &[u32],
        formula_sources: Vec<String>,
        reference_offsets: &[u32],
        reference_targets: &[u32],
    ) -> u32 {
        self.write_packed_block(&PackedBlock {
            order: BlockInputOrder::ColumnMajor,
            sheet: SheetHandle::from_raw(sheet),
            start_row,
            start_col,
            rows,
            columns,
            kinds,
            numbers,
            text: BlockText {
                buf: text_buf,
                offsets: text_offsets,
            },
            styles,
            sources: BlockSources {
                formula_offsets,
                formula_sources: &formula_sources,
                reference_offsets,
                reference_targets,
            },
        })
    }
}

impl CellStore {
    /// Body of [`Self::set_sparse_block`]: checks the block's shape and
    /// text, then writes a literal-only block column by column and any other
    /// block entry by entry.
    fn write_sparse_block(&mut self, block: &SparseBlock<'_>) -> u32 {
        let hydrating = self.loading_page > 0;
        let dirty_revision = if hydrating {
            None
        } else {
            self.local_dirty_revision()
        };
        let Some(existing) = self.sheets.get(block.sheet.index()) else {
            return BLOCK_INVALID;
        };
        if !block.shape_fits(existing) {
            return BLOCK_INVALID;
        }
        let string_entries = block
            .kinds
            .iter()
            .fold(0, |count, &kind| count + usize::from(kind == KIND_STRING));
        let Some(strings) = block
            .text
            .utf8()
            .filter(|strings| strings.slices_fit(string_entries))
        else {
            return BLOCK_SOURCE_INVALID;
        };

        // Literal-only blocks take the column-by-column path. Formulas and
        // references need per-cell sources, spills need per-cell detachment,
        // and an edit of a datasource-paged sheet needs the dirty-overlay
        // preflight. A page load needs no preflight: it leaves edited cells
        // alone.
        if !block.offsets.is_empty()
            && block.sources.is_empty()
            && (hydrating || !existing.cells.is_datasource_paged())
            && existing.spill.is_empty()
        {
            return self.write_sparse_literals(block, strings, string_entries);
        }
        self.write_sparse_entries(block, strings, dirty_revision)
    }

    /// Writes a checked literal-only sparse block column by column.
    fn write_sparse_literals(
        &mut self,
        block: &SparseBlock<'_>,
        strings: BlockStrings<'_>,
        string_entries: usize,
    ) -> u32 {
        let mut literals = SparseLiteralBlock {
            start: (block.start_row, block.start_col),
            dimensions: (block.rows, block.columns),
            offsets: block.offsets,
            kinds: block.kinds,
            numbers: block.numbers,
            styles: block.styles,
            string_ids: Vec::new(),
        };
        let Some(columns) = literals.column_entries() else {
            return BLOCK_INVALID;
        };
        if string_entries != 0 {
            let mut string_ids = vec![NO_STRING; block.offsets.len()];
            if !self.intern_block_text(block.kinds, strings, &mut string_ids, |_| false) {
                return BLOCK_SOURCE_INVALID;
            }
            literals.string_ids = string_ids;
        }
        let hydrating = self.loading_page > 0;
        self.write_sparse_columns(block.sheet, &literals, &columns, hydrating);
        BLOCK_OK
    }

    /// Writes a checked sparse block entry by entry: checks every offset and
    /// source, reserves dirty capacity, then writes each entry through
    /// [`Self::replace_cell_source`].
    fn write_sparse_entries(
        &mut self,
        block: &SparseBlock<'_>,
        strings: BlockStrings<'_>,
        dirty_revision: Option<u64>,
    ) -> u32 {
        let Some(destinations) = block.destinations() else {
            return BLOCK_INVALID;
        };
        let Some(source_offsets) = block
            .sources
            .distinct_offsets(|offset| destinations.offsets.contains(&offset))
        else {
            return BLOCK_SOURCE_INVALID;
        };
        let Some(prepared_sources) = self.prepare_sparse_sources(block, source_offsets.len())
        else {
            return BLOCK_SOURCE_INVALID;
        };

        if let Some(revision) = dirty_revision {
            if !self.sheets[block.sheet]
                .cells
                .prepare_dirty_cells(&destinations.cells, revision)
            {
                return BLOCK_RESOURCE_LIMIT;
            }
        }

        let mut string_ids = vec![NO_STRING; block.offsets.len()];
        // A formula's text entry is the value a loaded file saved for it.
        if !self.intern_block_text(block.kinds, strings, &mut string_ids, |_| false) {
            return BLOCK_SOURCE_INVALID;
        }
        self.write_sparse_cells(block, &string_ids, prepared_sources, dirty_revision)
    }

    /// The entries the formula and reference entries of `block` write, by
    /// entry offset; `None` when a formula's cell has no key or a
    /// reference's target is gone.
    fn prepare_sparse_sources(
        &self,
        block: &SparseBlock<'_>,
        count: usize,
    ) -> Option<FxHashMap<u32, FormulaEntry>> {
        let sources = block.sources;
        let mut prepared = FxHashMap::with_capacity_and_hasher(count, FxBuildHasher);
        for (&offset, source) in sources.formula_offsets.iter().zip(sources.formula_sources) {
            let (row, column) = block.cell(offset);
            let key = cell_key(row, column)?;
            prepared.insert(
                offset,
                self.parse_formula_entry(source, block.sheet, key.0, key.1),
            );
        }
        for (offset, target) in sources.references() {
            prepared.insert(offset, self.reference_entry(target)?);
        }
        Some(prepared)
    }

    /// Writes each entry of a checked sparse block: its prepared source, or
    /// its literal. A page load skips a cell it cannot write; an edit stops
    /// there.
    fn write_sparse_cells(
        &mut self,
        block: &SparseBlock<'_>,
        string_ids: &[u32],
        mut prepared_sources: FxHashMap<u32, FormulaEntry>,
        revision: Option<u64>,
    ) -> u32 {
        let hydrating = self.loading_page > 0;
        for (index, &offset) in block.offsets.iter().enumerate() {
            let (row, column) = block.cell(offset);
            let source = if prepared_sources.is_empty() {
                None
            } else {
                prepared_sources.remove(&offset)
            };

            let string_id = || string_ids[index];
            let literal = packed_literal(block.kinds[index], block.numbers[index], string_id);
            let saved = source.is_some() && literal.0 != KIND_EMPTY;
            let (kind, payload) = if source.is_some() {
                (KIND_FORMULA, 0)
            } else {
                literal
            };

            let accepted = self.replace_cell_source(CellSourceWrite {
                sheet: block.sheet,
                row,
                column,
                kind,
                payload,
                style: block.styles[index],
                source,
                revision,
                hydrating,
            });
            if !accepted && !hydrating {
                return BLOCK_RESOURCE_LIMIT;
            }
            if accepted && saved && hydrating && !self.remote_load {
                self.show_saved_value(block.sheet, (row, column), literal);
            }
        }
        BLOCK_OK
    }

    /// Shows the value a loaded file saved for the formula at `cell` until
    /// the load's pass calculates it. A circular formula keeps it, as in
    /// Excel, which calculates no circular reference when it opens a file.
    fn show_saved_value(
        &mut self,
        sheet: SheetHandle,
        (row, column): (usize, usize),
        saved: (u8, u64),
    ) {
        let cells = &mut self.sheets[sheet].cells;
        let index = cells.index(row, column);
        cells.set_derived(index, saved.0, saved.1);
    }

    /// The entry of a reference to `target`, or `None` when its sheet was
    /// deleted or the cell lies past that sheet's edge.
    pub(super) fn reference_entry(&self, target: AbsCellKey) -> Option<FormulaEntry> {
        let live = self.is_live(target.sheet)
            && self.sheets[target.sheet]
                .cells
                .contains_cell(target.row as usize, target.column as usize);
        live.then(|| FormulaEntry::reference(target))
    }

    /// Interns the text of each string entry of `kinds` that a source does
    /// not own (`owned` of its index), into `ids` at that index. `false` when
    /// the text runs out of strings, which a checked block never does.
    fn intern_block_text(
        &mut self,
        kinds: &[u8],
        strings: BlockStrings<'_>,
        ids: &mut [u32],
        owned: impl Fn(usize) -> bool,
    ) -> bool {
        let mut slices = strings.slices();
        for (index, &kind) in kinds.iter().enumerate() {
            if kind != KIND_STRING {
                continue;
            }
            let Some(text) = slices.next() else {
                return false;
            };
            if !owned(index) {
                ids[index] = self.intern(text);
            }
        }
        true
    }

    /// Shared body of [`Self::set_block_packed`] and
    /// [`Self::set_column_block_packed`].
    fn write_packed_block(&mut self, block: &PackedBlock<'_>) -> u32 {
        let Some(cell_count) = block.rows.checked_mul(block.columns) else {
            return BLOCK_INVALID;
        };
        let dirty_revision = self.local_dirty_revision();
        let Some(existing) = self.sheets.get(block.sheet.index()) else {
            return BLOCK_INVALID;
        };
        if !block.shape_fits(existing) {
            return BLOCK_INVALID;
        }
        let Some(strings) = block.text.utf8() else {
            return BLOCK_SOURCE_INVALID;
        };
        if dirty_revision.is_some()
            && !existing.cells.can_dirty_rect(
                block.start_row,
                block.start_col,
                block.rows,
                block.columns,
            )
        {
            return BLOCK_RESOURCE_LIMIT;
        }
        let Some(sources) = self.prepare_packed_sources(block, cell_count) else {
            return BLOCK_SOURCE_INVALID;
        };

        // Check every text slice before reserving dirty capacity or interning,
        // so a rejected block adds no strings to the append-only pool.
        #[expect(
            clippy::naive_bytecount,
            reason = "one count per block; the engine takes no `bytecount` dependency for it"
        )]
        let string_cells = block
            .kinds
            .iter()
            .filter(|&&kind| kind == KIND_STRING)
            .count();
        if !strings.slices_fit(string_cells) {
            return BLOCK_SOURCE_INVALID;
        }

        let block_rect =
            DirtyRect::of_block(block.start_row, block.start_col, block.rows, block.columns);
        if let (Some(revision), Some(rect)) = (dirty_revision, block_rect) {
            if !self.sheets[block.sheet]
                .cells
                .prepare_dirty_rect(rect, revision)
            {
                return BLOCK_RESOURCE_LIMIT;
            }
        }
        self.write_packed_cells(block, strings, sources, dirty_revision)
    }

    /// Writes a checked packed block whose dirty capacity is reserved:
    /// interns its literal text, then replaces every cell's source.
    fn write_packed_cells(
        &mut self,
        block: &PackedBlock<'_>,
        strings: BlockStrings<'_>,
        sources: PackedSources,
        revision: Option<u64>,
    ) -> u32 {
        let PackedSources {
            kinds: source_kinds,
            entries,
        } = sources;
        // Only string cells read their pool ids, so a block without text,
        // such as an all-number import, allocates none.
        let mut string_ids = if strings.bounds.len() == 1 {
            Vec::new()
        } else {
            vec![NO_STRING; block.rows * block.columns]
        };
        let owned = |offset: usize| source_kinds.get(offset).is_some_and(|&source| source != 0);
        if !self.intern_block_text(block.kinds, strings, &mut string_ids, owned) {
            return BLOCK_SOURCE_INVALID;
        }

        let at = RangeWriteAt {
            sheet: block.sheet,
            start: (block.start_row, block.start_col),
            revision,
        };
        let PackedBlock {
            order,
            rows,
            columns,
            kinds,
            numbers,
            styles,
            ..
        } = *block;
        // Every cell of the block runs this closure. Called instead of inlined
        // into the column loops, it costs each number cell about 40 more
        // instructions (a third of a numeric import). LLVM does not inline it
        // on its own: several monomorphs of the range writer call it.
        let written = self.replace_range_sources(
            at,
            (rows, columns),
            entries,
            #[inline(always)]
            |row, column| {
                let offset = order.index(row, column, rows, columns);
                if source_kinds.get(offset).is_some_and(|&source| source != 0) {
                    return StyledCell::formula(styles[offset]);
                }
                let (kind, payload) =
                    packed_literal(kinds[offset], numbers[offset], || string_ids[offset]);
                StyledCell {
                    kind,
                    payload,
                    style: styles[offset],
                }
            },
        );
        if written {
            BLOCK_OK
        } else {
            BLOCK_RESOURCE_LIMIT
        }
    }

    /// The sources of `block`'s `cell_count` cells; `None` when an offset
    /// lies outside the block or repeats, a cell has no key, or a
    /// reference's target is gone.
    fn prepare_packed_sources(
        &self,
        block: &PackedBlock<'_>,
        cell_count: usize,
    ) -> Option<PackedSources> {
        let sources = block.sources;
        let kinds = packed_source_kinds(sources, cell_count)?;
        let mut entries = FxHashMap::with_capacity_and_hasher(sources.len(), FxBuildHasher);
        for (&offset, source) in sources.formula_offsets.iter().zip(sources.formula_sources) {
            let key = block.cell_key(offset)?;
            entries.insert(
                key,
                self.parse_formula_entry(source, block.sheet, key.0, key.1),
            );
        }
        for (offset, target) in sources.references() {
            let entry = self.reference_entry(target)?;
            entries.insert(block.cell_key(offset)?, entry);
        }
        Some(PackedSources { kinds, entries })
    }
}

impl CellStore {
    /// Writes a validated, spill-free literal block column by column: a block
    /// on a dense or local sheet, or a page load into a datasource-paged sheet.
    /// Formula retirement and dirty seeds still describe only listed cells,
    /// and a page load leaves cells with an unacknowledged edit, and their
    /// formulas, alone.
    #[inline(never)]
    fn write_sparse_columns(
        &mut self,
        sheet: SheetHandle,
        block: &SparseLiteralBlock<'_>,
        columns: &SparseColumns,
        hydrating: bool,
    ) {
        let sheet_data = &mut self.sheets[sheet];
        for (column, bounds) in columns.starts.windows(2).enumerate() {
            let entries = &columns.entries[bounds[0] as usize..bounds[1] as usize];
            sheet_data.cells.write_column_cells(
                block.start.1 + column,
                entries,
                |index| block.cell(index),
                DirtyRowWrite::Keep,
            );
        }
        let keys = || {
            block.offsets.iter().filter_map(|&offset| {
                let offset_index = offset as usize;
                cell_key(
                    block.start.0 + offset_index.div_euclid(block.dimensions.1),
                    block.start.1 + offset_index % block.dimensions.1,
                )
            })
        };
        if !sheet_data.formulas.is_empty() {
            let cells = &sheet_data.cells;
            for key in
                keys().filter(|&(row, column)| !cells.is_cell_dirty(row as usize, column as usize))
            {
                self.graph.replace_entry(
                    &mut sheet_data.formulas,
                    &mut self.formula_slots,
                    AbsCellKey::from_local(sheet, key),
                    None,
                );
            }
        }
        // As in `replace_cell_source`: a snapshot or datasource page load
        // marks the whole sheet dirty. A remote edit seeds each of its cells,
        // never a rectangle, so a large batch of remote edits can fall back to
        // recalculating the sheet. A local edit seeds the block rectangle when
        // it lists every cell, else each listed cell.
        if hydrating && !self.remote_load {
            sheet_data.formulas.mark_all_dirty();
        } else if hydrating {
            sheet_data.formulas.mark_remote_cells_dirty(keys());
        } else if block.offsets.len() == block.dimensions.0 * block.dimensions.1 {
            if let Some(rect) = DirtyRect::new(
                block.start.0,
                block.start.1,
                block.start.0 + block.dimensions.0 - 1,
                block.start.1 + block.dimensions.1 - 1,
            ) {
                sheet_data.formulas.mark_dirty_rect(rect);
            }
        } else {
            sheet_data.formulas.mark_cells_dirty(keys());
        }

        if !hydrating {
            sheet_data.written.add_cells(keys());
        }
    }
}
