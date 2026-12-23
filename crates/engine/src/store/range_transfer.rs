use sheetwrite_base::CellKind;
use sheetwrite_document::{BlockContent, BlockFormula, BlockSize, CellBlock};

use super::*;
use crate::cells::StyledCell;
use crate::convert::usize_from_u32;

/// The saved formulas and spill anchors of one range, in a compact form you
/// can serialize. Offsets are row-major and sorted.
pub struct SourceSnapshot {
    formula_offsets: Vec<u32>,
    formula_sources: Vec<String>,
    spill_derived: Vec<u8>,
}

/// A summary: the lists hold one entry per captured cell.
impl std::fmt::Debug for SourceSnapshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SourceSnapshot")
            .field("formulas", &self.formula_offsets.len())
            .field("spill_derived", &self.spill_derived.len())
            .finish_non_exhaustive()
    }
}

impl SourceSnapshot {
    #[must_use]
    pub fn formula_offsets(&self) -> Vec<u32> {
        self.formula_offsets.clone()
    }

    #[must_use]
    pub fn formula_sources(&self) -> Vec<String> {
        self.formula_sources.clone()
    }

    #[must_use]
    pub fn spill_derived(&self) -> Vec<u8> {
        self.spill_derived.clone()
    }
}

/// A copy of one rectangle of cells, to put back or to compare. It isn't part of
/// the saved document. Its texts and formulas are its own, so later changes of
/// the store don't change it.
pub struct RangeSnapshot(CellBlock);

/// A summary: the snapshot holds every cell of the block.
impl std::fmt::Debug for RangeSnapshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RangeSnapshot")
            .field("size", &self.0.size())
            .finish_non_exhaustive()
    }
}

/// Lists have an entry for each cell, column by column.
impl RangeSnapshot {
    /// For another copy of this module, or for the comparison of versions.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.to_bytes()
    }

    /// `None` when the bytes don't come from [`Self::to_bytes`].
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let block = CellBlock::from_bytes(bytes, BlockSize::CELLS_MAX).ok()?;
        (block.content().is_some() && block.styles().is_some()).then_some(Self(block))
    }

    /// A cell that wasn't loaded reads as an empty one.
    #[must_use]
    pub fn kinds(&self) -> Vec<u8> {
        let byte = |kind: Option<CellKind>| kind.map_or(KIND_EMPTY, CellKind::byte);
        let content = self.0.content();
        content.map_or_else(Vec::new, |all| all.kinds().map(byte).collect())
    }

    /// The number of a number, 0 or 1 of a boolean, the slot of an error, and 0
    /// for the others.
    #[must_use]
    pub fn numbers(&self) -> Vec<f64> {
        let content = self.0.content();
        content.map_or_else(Vec::new, |all| all.numbers().collect())
    }

    /// Empty for a cell without a typed text.
    #[must_use]
    pub fn texts(&self) -> Vec<String> {
        let content = self.0.content();
        content.map_or_else(Vec::new, |all| all.texts().map(str::to_owned).collect())
    }

    #[must_use]
    pub fn style_ids(&self) -> Vec<u32> {
        let mut style_ids = Vec::new();
        if let Some(styles) = self.0.styles() {
            for column in styles.columns() {
                style_ids.extend_from_slice(column);
            }
        }

        style_ids
    }

    /// Row and column of each formula in the range; [`Self::formula_sources`] has
    /// their texts.
    #[must_use]
    pub fn formula_offsets(&self) -> Vec<u32> {
        let row_count = self.0.size().rows.get();
        let mut offsets = Vec::new();
        for (position, _) in self.formulas() {
            offsets.push(position % row_count);
            offsets.push(position.div_euclid(row_count));
        }

        offsets
    }

    #[must_use]
    pub fn formula_sources(&self) -> Vec<String> {
        let texts = self
            .formulas()
            .map(|(_, formula)| formula.text().to_owned());
        texts.collect()
    }

    fn formulas(&self) -> impl Iterator<Item = (u32, BlockFormula<'_>)> {
        let content = self.0.content().into_iter();
        content.flat_map(BlockContent::formulas)
    }

    #[must_use]
    pub const fn byte_length(&self) -> usize {
        self.0.byte_length()
    }
}

impl CellStore {
    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn capture_sources(
        &self,
        sheet: u32,
        r0: usize,
        c0: usize,
        rows: usize,
        columns: usize,
    ) -> Option<SourceSnapshot> {
        let handle = SheetHandle::from_raw(sheet);
        let data = self.sheets.get(handle.index())?;
        let cell_count = rows.checked_mul(columns)?;
        if rows == 0
            || columns == 0
            || cell_count > u32::MAX as usize
            || r0
                .checked_add(rows)
                .is_none_or(|end| end > data.cells.row_count())
            || c0
                .checked_add(columns)
                .is_none_or(|end| end > data.cells.n_cols())
        {
            return None;
        }

        let mut formulas = Vec::new();
        let captured = DirtyRect::of_block(r0, c0, rows, columns)?;
        for ((row, column), entry) in data.formulas.iter_in(captured, &self.formula_slots) {
            let offset = ((row as usize - r0) * columns + column as usize - c0) as u32;
            formulas.push((offset, entry.source(&self.written_names()).into_owned()));
        }
        sort_by_key96(&mut formulas, |(offset, _)| u128::from(*offset));

        let (formula_offsets, formula_sources) = formulas.into_iter().unzip();
        Some(SourceSnapshot {
            formula_offsets,
            formula_sources,
            spill_derived: Vec::new(),
        })
    }

    pub fn capture_sources_for_rows(
        &self,
        sheet: u32,
        rows: &[u32],
        columns: &[u32],
    ) -> Option<SourceSnapshot> {
        let handle = SheetHandle::from_raw(sheet);
        let data = self.sheets.get(handle.index())?;
        let cell_count = rows.len().checked_mul(columns.len())?;
        if rows.is_empty()
            || columns.is_empty()
            || cell_count > u32::MAX as usize
            || rows
                .iter()
                .any(|&row| row as usize >= data.cells.row_count())
            || columns
                .iter()
                .any(|&column| column as usize >= data.cells.n_cols())
        {
            return None;
        }

        let mut formula_offsets = Vec::new();
        let mut formula_sources = Vec::new();
        let mut spill_derived = Vec::new();
        // Row-major, so the position in this sequence is the caller's offset.
        let cells = rows
            .iter()
            .flat_map(|&row| columns.iter().map(move |&column| (row, column)));
        for (offset, cell) in cells.enumerate() {
            if data.spill.owner(cell).is_some_and(|anchor| anchor != cell) {
                // Sized on the first derived cell; later calls leave it as it is.
                spill_derived.resize(cell_count, 0);
                spill_derived[offset] = 1;
            }
            let Some(entry) = data.formulas.get(cell, &self.formula_slots) else {
                continue;
            };
            formula_offsets.push(offset as u32);
            formula_sources.push(entry.source(&self.written_names()).into_owned());
        }
        if formula_offsets.is_empty() && spill_derived.is_empty() {
            return None;
        }

        Some(SourceSnapshot {
            formula_offsets,
            formula_sources,
            spill_derived,
        })
    }

    pub fn persisted_cell_data(&self, sheet: u32) -> Vec<f64> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        let persisted = data.persisted_coordinates();
        let mut cells = Vec::with_capacity(persisted.len().saturating_mul(7));
        for &(row, column) in &persisted {
            let key = (row, column);
            let index = data.cells.index(row as usize, column as usize);
            let kind = data.cells.source_kind_at(index);
            let source_payload = data.cells.source_payload_at(index);
            let source_string = payload_str_id(source_payload);
            let string_id = if source_string == NO_STRING {
                -1.0
            } else {
                f64::from(source_string)
            };
            let text = data
                .formulas
                .get(key, &self.formula_slots)
                .map(|entry| entry.source(&self.written_names()));
            cells.extend_from_slice(&[
                f64::from(row),
                f64::from(column),
                f64::from(kind),
                if kind == KIND_ERROR {
                    source_payload as f64
                } else {
                    payload_num(source_payload)
                },
                f64::from(data.cells.style_at(index)),
                string_id,
                text.as_ref().map_or(0, |formula| formula.len()) as f64,
            ]);
            if let Some(formula) = &text {
                push_text_words(&mut cells, formula);
            }
        }
        cells
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn capture_range(
        &self,
        sheet: u32,
        r0: usize,
        c0: usize,
        rows: usize,
        columns: usize,
    ) -> Option<RangeSnapshot> {
        let handle = SheetHandle::from_raw(sheet);
        let last = (
            r0.checked_add(rows.checked_sub(1)?)?,
            c0.checked_add(columns.checked_sub(1)?)?,
        );
        let area = self.area_in_sheet(handle, (r0, c0), last)?;
        let block = self.block_before(handle, area, BlockParts::ContentAndStyles);
        block.ok().map(RangeSnapshot)
    }

    pub fn restore_range(
        &mut self,
        sheet: u32,
        r0: usize,
        c0: usize,
        snapshot: &RangeSnapshot,
    ) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let size = snapshot.0.size();
        let last = (
            r0.saturating_add(usize_from_u32(size.rows.get() - 1)),
            c0.saturating_add(usize_from_u32(size.columns.get() - 1)),
        );
        let Some(area) = self.area_in_sheet(handle, (r0, c0), last) else {
            return false;
        };

        let mode = self.edit.block_mode();
        let parts = BlockParts::ContentAndStyles;
        if self
            .prepare_edit(handle, EditedCells::Area(area), parts, mode)
            .is_err()
        {
            return false;
        }
        self.write_block(handle, area, &snapshot.0);
        true
    }

    /// Packed writes and history restores share source replacement so a local
    /// native undo has the same result as its serialized replay on another peer.
    /// `cell(row_offset, col_offset)` gives each cell's kind, payload and
    /// style, so the reader that already chose formula or literal for a cell
    /// is not asked again. The literal-only loop is chosen once per range, so
    /// a numeric or text import does not test the source map for every cell.
    ///
    /// [`prepare_rect_write`] dirties the rectangle and detaches its spills
    /// once, so the per-cell writes skip both the spill scan and the dirty mark.
    pub(crate) fn replace_range_sources(
        &mut self,
        at: RangeWriteAt,
        dimensions: (usize, usize),
        sources: FxHashMap<CellKey, FormulaEntry>,
        cell: impl Fn(usize, usize) -> StyledCell,
    ) -> bool {
        if let Some(rect) = DirtyRect::of_block(at.start.0, at.start.1, dimensions.0, dimensions.1)
        {
            prepare_rect_write(&mut self.sheets[at.sheet], rect);
        }

        if sources.is_empty() {
            self.write_range_sources::<false>(at, dimensions, sources, cell)
        } else {
            self.write_range_sources::<true>(at, dimensions, sources, cell)
        }
    }

    fn write_range_sources<const HAS_SOURCES: bool>(
        &mut self,
        at: RangeWriteAt,
        dimensions: (usize, usize),
        mut sources: FxHashMap<CellKey, FormulaEntry>,
        cell: impl Fn(usize, usize) -> StyledCell,
    ) -> bool {
        let RangeWriteAt {
            sheet,
            start,
            revision,
        } = at;
        // A literal-only block needs no per-cell source decision when the
        // storage takes it whole: write storage column by column, then retire
        // any formulas the block covered. A cell past `u32` coordinates has no
        // key and holds no formula, so skipping it retires nothing.
        if !HAS_SOURCES
            && self.sheets[sheet]
                .cells
                .write_literal_block(start, dimensions, revision, &cell)
        {
            self.retire_block_formulas(sheet, start, dimensions);
            return true;
        }

        // Column by column, as the storage lays cells out.
        let offsets = (0..dimensions.1).flat_map(|col_offset| {
            (0..dimensions.0).map(move |row_offset| (row_offset, col_offset))
        });
        for (row_offset, col_offset) in offsets {
            let (row, column) = (start.0 + row_offset, start.1 + col_offset);
            let Some(key) = cell_key(row, column) else {
                return false;
            };
            let source = if HAS_SOURCES && !sources.is_empty() {
                sources.remove(&key)
            } else {
                None
            };
            let StyledCell {
                kind,
                payload,
                style,
            } = cell(row_offset, col_offset);
            if !self.replace_cell_source(CellSourceWrite {
                sheet,
                row,
                column,
                kind,
                payload,
                style,
                source,
                mode: WriteMode::RangeEdit { revision },
            }) {
                return false;
            }
        }
        true
    }

    /// Retire the formulas of a block that literal storage now holds whole.
    fn retire_block_formulas(
        &mut self,
        sheet: SheetHandle,
        start: (usize, usize),
        dimensions: (usize, usize),
    ) {
        let sheet_data = &mut self.sheets[sheet];
        if sheet_data.formulas.is_empty() {
            return;
        }
        let keys = (start.1..start.1 + dimensions.1).flat_map(|column| {
            (start.0..start.0 + dimensions.0).filter_map(move |row| cell_key(row, column))
        });
        for key in keys {
            self.graph.replace_entry(
                &mut sheet_data.formulas,
                &mut self.formula_slots,
                AbsCellKey::from_local(sheet, key),
                None,
            );
        }
    }
}

fn push_text_words(cells: &mut Vec<f64>, text: &str) {
    for chunk in text.as_bytes().chunks(4) {
        let mut word = 0u32;
        for (shift, byte) in chunk.iter().enumerate() {
            word |= u32::from(*byte) << (shift * 8);
        }
        cells.push(f64::from(word));
    }
}
