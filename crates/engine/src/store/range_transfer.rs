use super::*;
use crate::cells::StyledCell;
use crate::transfer::Writer;
#[cfg(any(target_arch = "wasm32", test))]
use crate::transfer::{Reader, TransferInput, TransferResult};

const RANGE_TAG: u32 = 0x32484d53;

#[wasm_bindgen]
impl RangeSnapshot {
    /// Transfer packed scalars and the local dictionary, never JS cell patches.
    #[wasm_bindgen(js_name = exportMemoryState)]
    #[must_use]
    pub fn export_memory_state(&self, sheet: u32) -> Vec<u8> {
        let handle = SheetHandle::from_raw(sheet);
        let mut out = Writer::new(RANGE_TAG);

        out.usize(self.rows);
        out.usize(self.columns);
        out.bytes(&self.kind);
        out.words(&self.payload);
        out.ints(&self.style);
        out.strings(&self.strings);
        out.usize(self.formulas.len());

        for SnapshotFormula { row, column, entry } in &self.formulas {
            out.u32(*row);
            out.u32(*column);
            // Captured entries hold written text, so no names are needed.
            transfer::write_formula(&mut out, entry, handle, &WrittenNames::NONE);
        }

        out.0
    }
}

/// Check each cell's source kind, and that each string payload names a
/// string of the range's own pool, before any cell reaches the store.
#[cfg(any(target_arch = "wasm32", test))]
fn check_range_cells(kind: &[u8], payload: &[u64], strings: usize) -> TransferResult<()> {
    let kinds_valid = kind
        .iter()
        .all(|&cell_kind| crate::types::is_source_kind(cell_kind));
    let strings_valid = payload.iter().all(|&cell_payload| {
        let id = payload_str_id(cell_payload);
        id == NO_STRING || (id as usize) < strings
    });
    if !kinds_valid || !strings_valid {
        return Err("invalid transferred history cells".into());
    }

    Ok(())
}

#[cfg(any(target_arch = "wasm32", test))]
impl CellStore {
    fn read_range_memory(
        &self,
        bytes: TransferInput<'_>,
        sheet: SheetHandle,
        row_start: u32,
        col_start: u32,
    ) -> TransferResult<RangeSnapshot> {
        let mut input = Reader::new(bytes, RANGE_TAG)?;
        let rows = input.usize()?;
        let columns = input.usize()?;
        let kind = input.bytes()?;
        let payload = input.words()?;
        let style = input.ints()?;

        // `capture_range` never writes an empty range, and restoring one would
        // take its last row or column as one before its first.
        if rows == 0
            || columns == 0
            || rows.checked_mul(columns) != Some(kind.len())
            || kind.len() != payload.len()
            || kind.len() != style.len()
        {
            return Err("invalid transferred history dimensions".into());
        }

        let strings = input.strings()?;
        check_range_cells(&kind, &payload, strings.len())?;
        let mut formulas = Vec::new();

        for _ in 0..input.count()? {
            let row = input.u32()?;
            let column = input.u32()?;
            if row as usize >= rows || column as usize >= columns {
                return Err("invalid transferred history formula cell".into());
            }

            let entry = self.read_transfer_formula(
                &mut input,
                sheet,
                row_start.checked_add(row).ok_or("history row overflow")?,
                col_start
                    .checked_add(column)
                    .ok_or("history column overflow")?,
            )?;

            formulas.push(SnapshotFormula { row, column, entry });
        }

        input.finish()?;

        Ok(RangeSnapshot {
            rows,
            columns,
            kind,
            payload,
            style,
            formulas,
            strings,
        })
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Rebuilds a range snapshot from the bytes `exportMemoryState` wrote, for
    /// the range that starts at row `row_start`, column `col_start` of `sheet`.
    /// Throws when the bytes are not a valid range transfer.
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = importRangeMemoryState)]
    pub fn import_range_memory_state(
        &self,
        bytes: js_sys::Uint8Array,
        sheet: u32,
        row_start: u32,
        col_start: u32,
    ) -> RangeSnapshot {
        let handle = SheetHandle::from_raw(sheet);
        self.read_range_memory(bytes, handle, row_start, col_start)
            .unwrap_or_else(|error| wasm_bindgen::throw_str(&error))
    }
}

/// Compact serializable projection of persisted derived-cell sources and spill
/// identity in one range. Offsets are row-major and sorted; reference targets
/// are packed `[sheet_handle, row, column]` triples.
#[wasm_bindgen]
pub struct SourceSnapshot {
    formula_offsets: Vec<u32>,
    formula_sources: Vec<String>,
    reference_offsets: Vec<u32>,
    reference_targets: Vec<u32>,
    spill_derived: Vec<u8>,
}

/// A summary: the lists hold one entry per captured cell.
impl std::fmt::Debug for SourceSnapshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SourceSnapshot")
            .field("formulas", &self.formula_offsets.len())
            .field("references", &self.reference_offsets.len())
            .field("spill_derived", &self.spill_derived.len())
            .finish_non_exhaustive()
    }
}

#[wasm_bindgen]
impl SourceSnapshot {
    /// Row-major offset, among the captured cells, of each cell with formula
    /// text, ascending; [`Self::formula_sources`] holds the matching text.
    #[wasm_bindgen(js_name = formulaOffsets)]
    #[must_use]
    pub fn formula_offsets(&self) -> Vec<u32> {
        self.formula_offsets.clone()
    }

    /// The formula text of each cell in [`Self::formula_offsets`], in order.
    #[wasm_bindgen(js_name = formulaSources)]
    #[must_use]
    pub fn formula_sources(&self) -> Vec<String> {
        self.formula_sources.clone()
    }

    /// Row-major offset of each cell that refers to one other cell by
    /// position instead of by formula text, ascending.
    #[wasm_bindgen(js_name = referenceOffsets)]
    #[must_use]
    pub fn reference_offsets(&self) -> Vec<u32> {
        self.reference_offsets.clone()
    }

    /// The cell each of [`Self::reference_offsets`] refers to, as packed
    /// `[sheet_handle, row, column]` triples in the same order.
    #[wasm_bindgen(js_name = referenceTargets)]
    #[must_use]
    pub fn reference_targets(&self) -> Vec<u32> {
        self.reference_targets.clone()
    }

    /// One byte per captured cell, row-major: 1 where another cell's spill
    /// fills it. Empty when no captured cell is spill-filled.
    #[wasm_bindgen(js_name = spillDerived)]
    #[must_use]
    pub fn spill_derived(&self) -> Vec<u8> {
        self.spill_derived.clone()
    }
}

/// Opaque, store-local history payload for one dense rectangular cell block.
///
/// The host may retain this object in undo history, but it is deliberately not
/// part of the serialized document protocol. A deduplicated local dictionary
/// owns captured text independently of the store's pool epoch. Formula text
/// is materialized at capture, so history needs no sheet-name registry.
#[wasm_bindgen]
pub struct RangeSnapshot {
    rows: usize,
    columns: usize,
    pub(super) kind: Vec<u8>,
    pub(super) payload: Vec<u64>,
    style: Vec<u32>,
    formulas: Vec<SnapshotFormula>,
    pub(super) strings: StringStorage,
}

/// One formula cell of a [`RangeSnapshot`], at a row and column from the
/// range's first cell.
pub(super) struct SnapshotFormula {
    row: u32,
    column: u32,
    entry: FormulaEntry,
}

/// A summary: the snapshot holds every cell of the block.
impl std::fmt::Debug for RangeSnapshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RangeSnapshot")
            .field("rows", &self.rows)
            .field("cols", &self.columns)
            .field("formulas", &self.formulas.len())
            .finish_non_exhaustive()
    }
}

#[wasm_bindgen]
impl RangeSnapshot {
    /// Packed `[row, column]` pairs, relative to the range's first cell, of the
    /// cells with formula text; [`Self::formula_sources`] holds the text.
    #[wasm_bindgen(js_name = formulaOffsets)]
    #[must_use]
    pub fn formula_offsets(&self) -> Vec<u32> {
        let mut offsets = Vec::new();

        for SnapshotFormula { row, column, entry } in &self.formulas {
            if entry.is_formula() {
                offsets.push(*row);
                offsets.push(*column);
            }
        }

        offsets
    }

    /// Packed `[row, column]` pairs, relative to the range's first cell, of the
    /// cells that refer to one other cell by position instead of by formula text.
    #[wasm_bindgen(js_name = referenceOffsets)]
    #[must_use]
    pub fn reference_offsets(&self) -> Vec<u32> {
        let mut offsets = Vec::new();

        for SnapshotFormula { row, column, entry } in &self.formulas {
            if entry.is_reference() {
                offsets.push(*row);
                offsets.push(*column);
            }
        }

        offsets
    }

    /// The cell each of [`Self::reference_offsets`] refers to, as packed
    /// `[sheet_handle, row, column]` triples in the same order.
    #[wasm_bindgen(js_name = referenceTargets)]
    #[must_use]
    pub fn reference_targets(&self) -> Vec<u32> {
        let mut targets = Vec::new();

        for SnapshotFormula { entry, .. } in &self.formulas {
            if let Some(target) = entry.reference_target(SheetHandle::from_raw(0)) {
                targets.push(target.sheet.raw());
                targets.push(target.row);
                targets.push(target.column);
            }
        }

        targets
    }

    /// The kind of each cell's stored value (`KIND_*`), one byte per cell,
    /// column by column.
    #[wasm_bindgen(js_name = kinds)]
    #[must_use]
    pub fn kinds(&self) -> Vec<u8> {
        self.kind.clone()
    }

    /// The style id of each cell, column by column, as in [`Self::kinds`].
    #[wasm_bindgen(js_name = styleIds)]
    #[must_use]
    pub fn style_ids(&self) -> Vec<u32> {
        self.style.clone()
    }

    /// Bytes the snapshot holds: cell data, its text and formulas. History
    /// counts it against its memory budget.
    #[wasm_bindgen(js_name = byteLength)]
    #[must_use]
    pub fn byte_length(&self) -> usize {
        self.kind.len()
            + self.payload.len() * size_of::<u64>()
            + self.style.len() * size_of::<u32>()
            + self.strings.retained_bytes()
            + self.strings.index_memory_stats().logical_bytes
            + self
                .formulas
                .iter()
                .map(|SnapshotFormula { entry, .. }| {
                    size_of::<(u32, u32)>()
                        + if entry.is_formula() {
                            entry.captured_source().len()
                        } else {
                            size_of::<AbsCellKey>()
                        }
                })
                .sum::<usize>()
    }

    /// The formula text of each cell in [`Self::formula_offsets`], in order.
    #[wasm_bindgen(js_name = formulaSources)]
    #[must_use]
    pub fn formula_sources(&self) -> Vec<String> {
        self.formulas
            .iter()
            .filter(|formula| formula.entry.is_formula())
            .map(|formula| formula.entry.captured_source().to_owned())
            .collect()
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Capture only persisted formula/reference sources in a rectangle. The
    /// returned opaque object is compact in source cardinality, not cell count.
    #[wasm_bindgen(js_name = captureSources)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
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
        let mut references = Vec::new();
        for ((row, column), entry) in data.formulas.iter(&self.formula_slots) {
            let sheet_row = row as usize;
            let sheet_col = column as usize;
            if sheet_row < r0
                || sheet_row >= r0 + rows
                || sheet_col < c0
                || sheet_col >= c0 + columns
            {
                continue;
            }
            let offset = ((sheet_row - r0) * columns + sheet_col - c0) as u32;
            if entry.is_formula() {
                formulas.push((offset, entry.source(&self.written_names()).into_owned()));
            } else if let Some(target) = entry.reference_target(handle) {
                references.push((offset, target));
            } else {
                // A literal cell has no source to keep.
            }
        }
        sort_by_key96(&mut formulas, |(offset, _)| u128::from(*offset));
        sort_by_key96(&mut references, |(offset, _)| u128::from(*offset));

        let mut formula_offsets = Vec::with_capacity(formulas.len());
        let mut formula_sources = Vec::with_capacity(formulas.len());
        for (offset, source) in formulas {
            formula_offsets.push(offset);
            formula_sources.push(source);
        }
        let mut reference_offsets = Vec::with_capacity(references.len());
        let mut reference_targets = Vec::with_capacity(references.len() * 3);
        for (offset, target) in references {
            reference_offsets.push(offset);
            reference_targets.extend_from_slice(&[target.sheet.raw(), target.row, target.column]);
        }
        Some(SourceSnapshot {
            formula_offsets,
            formula_sources,
            reference_offsets,
            reference_targets,
            spill_derived: Vec::new(),
        })
    }

    /// Capture persisted formula/reference sources and derived-spill identity
    /// for arbitrary row/column coordinates in one boundary crossing. Offsets
    /// follow the caller's row-major coordinate order.
    #[wasm_bindgen(js_name = captureSourcesForRows)]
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
        let mut reference_offsets = Vec::new();
        let mut reference_targets = Vec::new();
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
            if entry.is_formula() {
                formula_offsets.push(offset as u32);
                formula_sources.push(entry.source(&self.written_names()).into_owned());
                continue;
            }
            // A literal cell has no source to keep.
            let Some(target) = entry.reference_target(handle) else {
                continue;
            };
            reference_offsets.push(offset as u32);
            reference_targets.extend_from_slice(&[target.sheet.raw(), target.row, target.column]);
        }
        if formula_offsets.is_empty() && reference_offsets.is_empty() && spill_derived.is_empty() {
            return None;
        }

        Some(SourceSnapshot {
            formula_offsets,
            formula_sources,
            reference_offsets,
            reference_targets,
            spill_derived,
        })
    }

    /// Capture only persisted references for one sheet. The explicit entry cap
    /// bounds allocation for host-side structural admission simulation.
    #[wasm_bindgen(js_name = captureReferences)]
    pub fn capture_references(&self, sheet: u32, max_entries: usize) -> Option<SourceSnapshot> {
        let handle = SheetHandle::from_raw(sheet);
        let data = self.sheets.get(handle.index())?;
        let cell_count = data.cells.row_count().checked_mul(data.cells.n_cols())?;
        if cell_count > u32::MAX as usize {
            return None;
        }
        let mut references = Vec::new();
        for ((row, column), entry) in data.formulas.iter(&self.formula_slots) {
            let Some(target) = entry.reference_target(handle) else {
                continue;
            };
            if references.len() >= max_entries {
                return None;
            }
            let offset = (row as usize)
                .checked_mul(data.cells.n_cols())?
                .checked_add(column as usize)?;
            references.push((offset as u32, target));
        }
        sort_by_key96(&mut references, |(offset, _)| u128::from(*offset));
        let mut reference_offsets = Vec::with_capacity(references.len());
        let mut reference_targets = Vec::with_capacity(references.len().saturating_mul(3));
        for (offset, target) in references {
            reference_offsets.push(offset);
            reference_targets.extend_from_slice(&[target.sheet.raw(), target.row, target.column]);
        }
        Some(SourceSnapshot {
            formula_offsets: Vec::new(),
            formula_sources: Vec::new(),
            reference_offsets,
            reference_targets,
            spill_derived: Vec::new(),
        })
    }

    /// Sparse persisted-cell records. Each record starts with
    /// `[row, column, kind, number, style, string_id, source_kind, source_length]`;
    /// a typed error's number is its error slot.
    /// Formula UTF-8 is packed into little-endian u32 words; references append
    /// one `[sheet, row, column]` triple. The allocation scales with serialized
    /// cells and source bytes, never the logical sheet rectangle.
    #[wasm_bindgen(js_name = persistedCellData)]
    pub fn persisted_cell_data(&self, sheet: u32) -> Vec<f64> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        let persisted = data.persisted_coordinates();
        let mut cells = Vec::with_capacity(persisted.len().saturating_mul(8));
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
            let source = data.formulas.get(key, &self.formula_slots);
            let text = source
                .filter(|entry| entry.is_formula())
                .map(|entry| entry.source(&self.written_names()));
            let reference_target = source
                .filter(|entry| entry.is_reference())
                .and_then(|entry| entry.reference_target(handle));
            let source_kind = if text.is_some() {
                1
            } else if reference_target.is_some() {
                2
            } else {
                0
            };
            let source_length = if source_kind == 1 {
                text.as_ref().map_or(0, |formula_text| formula_text.len())
            } else if source_kind == 2 {
                3
            } else {
                0
            };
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
                f64::from(source_kind),
                source_length as f64,
            ]);
            if let Some(formula_text) = &text {
                push_text_words(&mut cells, formula_text);
            } else if let Some(target) = reference_target {
                cells.extend_from_slice(&[
                    f64::from(target.sheet.raw()),
                    f64::from(target.row),
                    f64::from(target.column),
                ]);
            } else {
                // A literal cell has no source to keep.
            }
        }
        cells
    }

    /// Capture a dense rectangle into an opaque store-local history resource.
    #[wasm_bindgen(js_name = captureRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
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
        let data = self.sheets.get(handle.index())?;
        if rows == 0
            || columns == 0
            || r0
                .checked_add(rows)
                .is_none_or(|end| end > data.cells.row_count())
            || c0
                .checked_add(columns)
                .is_none_or(|end| end > data.cells.n_cols())
        {
            return None;
        }
        let cell_count = rows.checked_mul(columns)?;
        let mut kind = Vec::with_capacity(cell_count);
        let mut payload = Vec::with_capacity(cell_count);
        let mut style = Vec::with_capacity(cell_count);
        let mut strings = StringStorage::new();
        for col_offset in 0..columns {
            let column = c0 + col_offset;
            for row_offset in 0..rows {
                let row = r0 + row_offset;
                let index = data.cells.index(row, column);
                kind.push(data.cells.source_kind_at(index));
                payload.push(
                    self.captured_payload(data.cells.source_payload_at(index), &mut strings)?,
                );
                style.push(data.cells.style_at(index));
            }
        }
        let formulas = data
            .formulas
            .iter(&self.formula_slots)
            .filter_map(|((row, column), entry)| {
                let sheet_row = row as usize;
                let sheet_col = column as usize;
                (sheet_row >= r0
                    && sheet_row < r0 + rows
                    && sheet_col >= c0
                    && sheet_col < c0 + columns)
                    .then(|| SnapshotFormula {
                        row: (sheet_row - r0) as u32,
                        column: (sheet_col - c0) as u32,
                        entry: entry.captured(&self.written_names()),
                    })
            })
            .collect();
        Some(RangeSnapshot {
            rows,
            columns,
            kind,
            payload,
            style,
            formulas,
            strings,
        })
    }

    /// Restore a captured block at a destination of the same dimensions.
    #[wasm_bindgen(js_name = restoreRange)]
    pub fn restore_range(
        &mut self,
        sheet: u32,
        r0: usize,
        c0: usize,
        snapshot: &RangeSnapshot,
    ) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let Some(existing) = self.sheets.get(handle.index()) else {
            return false;
        };
        if r0
            .checked_add(snapshot.rows)
            .is_none_or(|end| end > existing.cells.row_count())
            || c0
                .checked_add(snapshot.columns)
                .is_none_or(|end| end > existing.cells.n_cols())
        {
            return false;
        }

        let Some(sources) = self.restored_sources(snapshot, handle, r0, c0) else {
            return false;
        };

        let revision = self.local_dirty_revision();
        let snapshot_rect = DirtyRect::of_block(r0, c0, snapshot.rows, snapshot.columns);
        if let (Some(dirty_revision), Some(rect)) = (revision, snapshot_rect) {
            if !self.sheets[handle]
                .cells
                .prepare_dirty_rect(rect, dirty_revision)
            {
                return false;
            }
        }

        // Every id below the pool's length has text, so the default never shows.
        let string_ids: Vec<u32> = (0..snapshot.strings.len())
            .map(|id| {
                self.strings
                    .intern(snapshot.strings.get(id as u32).unwrap_or_default())
            })
            .collect();

        let at = RangeWriteAt {
            sheet: handle,
            start: (r0, c0),
            revision,
        };
        self.replace_range_sources(
            at,
            (snapshot.rows, snapshot.columns),
            sources,
            |row, column| {
                let offset = column * snapshot.rows + row;
                let payload = snapshot.payload[offset];
                let id = payload_str_id(payload);
                StyledCell {
                    kind: snapshot.kind[offset],
                    payload: if id == NO_STRING {
                        payload
                    } else {
                        encode_str_id(string_ids[id as usize])
                    },
                    style: snapshot.style[offset],
                }
            },
        )
    }

    /// The entries the formula and reference cells of `snapshot` get when it
    /// is restored on `sheet` from the cell `(r0, c0)`: formulas parsed again
    /// there, and references kept. `None` when a cell falls outside the grid
    /// or a reference names a deleted sheet or a cell past its edge.
    fn restored_sources(
        &self,
        snapshot: &RangeSnapshot,
        sheet: SheetHandle,
        r0: usize,
        c0: usize,
    ) -> Option<FxHashMap<CellKey, FormulaEntry>> {
        let mut sources =
            FxHashMap::with_capacity_and_hasher(snapshot.formulas.len(), FxBuildHasher);
        for SnapshotFormula { row, column, entry } in &snapshot.formulas {
            let key = cell_key(r0 + *row as usize, c0 + *column as usize)?;
            let source = if entry.is_formula() {
                self.parse_formula_entry(entry.captured_source(), sheet, key.0, key.1)
            } else {
                self.reference_entry(entry.reference_target(sheet)?)?
            };
            sources.insert(key, source);
        }
        Some(sources)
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
            if !self.replace_prepared_cell_source(CellSourceWrite {
                sheet,
                row,
                column,
                kind,
                payload,
                style,
                source,
                revision,
                hydrating: false,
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

    /// A captured cell's payload: a string moves into the snapshot's own pool.
    fn captured_payload(&self, source_payload: u64, strings: &mut StringStorage) -> Option<u64> {
        let source_string = payload_str_id(source_payload);
        if source_string == NO_STRING {
            return Some(source_payload);
        }
        Some(encode_str_id(
            strings.intern(self.strings.get(source_string)?),
        ))
    }
}

/// Append `text`'s UTF-8 bytes as little-endian 32-bit words, one per `f64`.
fn push_text_words(cells: &mut Vec<f64>, text: &str) {
    for chunk in text.as_bytes().chunks(4) {
        let mut word = 0u32;
        for (shift, byte) in chunk.iter().enumerate() {
            word |= u32::from(*byte) << (shift * 8);
        }
        cells.push(f64::from(word));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-cell range transfer with no formulas.
    fn one_cell_range(kind: u8, payload: u64) -> Vec<u8> {
        let mut out = Writer::new(RANGE_TAG);
        out.usize(1);
        out.usize(1);
        out.bytes(&[kind]);
        out.words(&[payload]);
        out.ints(&[0]);
        out.strings(&StringStorage::new());
        out.usize(0);
        out.0
    }

    #[test]
    fn range_transfer_rejects_string_ids_outside_its_pool_and_unknown_kinds() {
        let mut store = CellStore::new();
        store.add_sheet(1, 1);

        let empty = one_cell_range(KIND_EMPTY, 0);
        assert!(store
            .read_range_memory(&empty, SheetHandle::from_raw(0), 0, 0)
            .is_ok());

        let missing_string = one_cell_range(KIND_STRING, encode_str_id(5));
        assert!(store
            .read_range_memory(&missing_string, SheetHandle::from_raw(0), 0, 0)
            .is_err());

        let unknown_kind = one_cell_range(KIND_FORMULA + 1, 0);
        assert!(store
            .read_range_memory(&unknown_kind, SheetHandle::from_raw(0), 0, 0)
            .is_err());
    }

    #[test]
    fn range_transfer_rejects_formulas_outside_the_range() {
        let mut store = CellStore::new();
        store.add_sheet(2, 2);
        store.set_formula(0, 0, 0, "=1+1", 0);
        let snapshot = store.capture_range(0, 0, 0, 1, 1).expect("captured range");
        let mut bytes = snapshot.export_memory_state(0);
        assert!(store
            .read_range_memory(&bytes, SheetHandle::from_raw(0), 0, 0)
            .is_ok());

        // The formula's row follows the cells, the strings and the formula count.
        let mut prefix = Writer::new(RANGE_TAG);
        prefix.usize(snapshot.rows);
        prefix.usize(snapshot.columns);
        prefix.bytes(&snapshot.kind);
        prefix.words(&snapshot.payload);
        prefix.ints(&snapshot.style);
        prefix.strings(&snapshot.strings);
        prefix.usize(snapshot.formulas.len());
        let row = prefix.0.len();
        bytes[row..row + 4].copy_from_slice(&1u32.to_le_bytes());

        assert!(store
            .read_range_memory(&bytes, SheetHandle::from_raw(0), 0, 0)
            .is_err());
    }

    #[test]
    fn range_transfer_rejects_a_range_without_rows_or_columns() {
        let mut store = CellStore::new();
        store.add_sheet(2, 2);

        for (rows, columns) in [(0, 2), (2, 0), (0, 0)] {
            let mut out = Writer::new(RANGE_TAG);
            out.usize(rows);
            out.usize(columns);
            out.bytes(&[]);
            out.words(&[]);
            out.ints(&[]);
            out.strings(&StringStorage::new());
            out.usize(0);
            assert!(
                store
                    .read_range_memory(&out.0, SheetHandle::from_raw(0), 0, 0)
                    .is_err(),
                "{rows} by {columns}"
            );
        }
    }
}
