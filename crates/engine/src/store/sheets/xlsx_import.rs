//! Experimental: an XLSX file's cells read straight into the store by the
//! `sheetwrite-xlsx` reader, inside the lazily loaded `xlsx` family, so no
//! JavaScript runs between the file's bytes and the cells. The shared
//! strings are interned once and text cells carry their pool ids; shared
//! formulas expand through the engine's copy rule; a sheet grows as cells
//! arrive past its size.
//!
//! Not read here, unlike today's TypeScript import: styles (a cell keeps the
//! file's style index), merges, column widths, defined names, tables and the
//! other parts of a workbook.

use super::*;
use crate::calc::translate_relative_refs;
use crate::cells::StyledCell;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::formula_rewrite::rewrite_references;
use crate::formula_xlsx::cell_formula_from_xlsx;
use sheetwrite_xlsx::{
    Cell, CellAddress, CellRange, ErrorKind, FormulaKind, Limits, SheetEvent, SheetSource,
    Value as FileValue, WorkbookReader,
};

/// Rows of one block written at once: a block's cells stay a few MiB for a
/// wide sheet, and the store's per-block checks are paid once per 1,024 rows.
const BLOCK_ROWS: usize = 1024;
/// The size a sheet starts at when its file declares none.
const INITIAL_COLUMNS: usize = 16;
/// Excel's sheet edges, which a sheet never grows past.
const ROWS_MAX: usize = 1_048_576;
const COLUMNS_MAX: usize = 16_384;

/// Why an import stopped: the reader's error code, or the store's refusal.
type ImportError = String;

#[wasm_bindgen]
impl CellStore {
    /// Experimental: reads every sheet of the XLSX `file` into new sheets of
    /// the store, named as in the file, and recalculates them.
    #[wasm_bindgen(js_name = importXlsxCells)]
    pub fn import_xlsx_cells(&mut self, file: &[u8]) -> Result<Vec<u32>, JsError> {
        self.import_xlsx(file).map_err(|error| JsError::new(&error))
    }
}

impl CellStore {
    fn import_xlsx(&mut self, file: &[u8]) -> Result<Vec<u32>, ImportError> {
        let code = |error: sheetwrite_xlsx::Error| failure_code(error.kind()).to_owned();
        let limits = Limits {
            cells_max: u64::MAX,
            ..Limits::DEFAULT
        };
        let mut reader = WorkbookReader::open(file, limits).map_err(code)?;
        let table = reader.shared_strings().map_err(code)?;
        let text = table.text();
        let mut start = 0;
        let mut pool_ids = Vec::with_capacity(table.ends().len());
        for &end in table.ends() {
            let piece = text.get(start..usize_from_u32(end)).unwrap_or_default();
            pool_ids.push(self.intern(piece));
            start = usize_from_u32(end);
        }
        // Every sheet is named before any formula is read, so a reference to a later sheet binds.
        let mut handles = Vec::with_capacity(reader.workbook().sheets.len());
        for info in &reader.workbook().sheets {
            let handle = self.try_add_sheet(INITIAL_COLUMNS, BLOCK_ROWS)?;
            self.name_imported_sheet(handle, &info.name)?;
            handles.push(handle);
        }
        for (index, &handle) in handles.iter().enumerate() {
            let Some(mut source) = reader.sheet(u32_from_usize(index)).map_err(code)? else {
                continue;
            };
            let mut sink = StoreSink::new(self, handle, &pool_ids);
            while let Some(event) = source.next_event().map_err(code)? {
                sink.event(&event)?;
            }
            sink.flush()?;
        }
        for &handle in &handles {
            self.recompute(handle.raw());
        }
        Ok(handles.iter().map(|handle| handle.raw()).collect())
    }

    /// Names a sheet the import added, as `setSheetName` does for a new sheet
    /// with no formula waiting for its name. Its own code, not a call to the
    /// export: a second caller would keep the export's inlined helpers out of
    /// line in the primary module, which first load downloads.
    fn name_imported_sheet(&mut self, sheet: SheetHandle, name: &str) -> Result<(), ImportError> {
        let refused = || "xlsx-import-sheet-name".to_owned();
        let key = self
            .admitted_sheet_name_key(sheet, name)
            .ok_or_else(refused)?;
        if self.sheet_ids.contains_key(name) {
            return Err(refused());
        }
        self.sheet_names[sheet] = name.to_owned();
        self.sheet_ids.insert(name.to_owned(), sheet);
        self.sheet_lookup.insert(key, sheet);
        Ok(())
    }

    /// Grows `sheet` to hold `rows` rows and `columns` columns, doubling each
    /// edge it must move so a sheet that grows cell by cell is copied a few
    /// times only. Rows and columns are added past the sheet's end, where no
    /// formula sits and from where no reference moves (a formula already read
    /// may name a cell beyond the old end, which `addRows` would shift), so
    /// only the cell storage grows.
    fn grow_sheet(
        &mut self,
        sheet: SheetHandle,
        rows: usize,
        columns: usize,
    ) -> Result<(), ImportError> {
        let (have_rows, have_columns) = {
            let cells = &self.sheets[sheet].cells;
            (cells.row_count(), cells.n_cols())
        };
        let target_rows = grown_edge(have_rows, rows, ROWS_MAX);
        let target_columns = grown_edge(have_columns, columns, COLUMNS_MAX);
        if target_rows == have_rows && target_columns == have_columns {
            return Ok(());
        }
        let refused = || "xlsx-import-sheet-size".to_owned();
        if !self.begin_structural_edit(sheet, target_rows, target_columns) {
            return Err(refused());
        }
        let grown = self.finish_cell_edit(sheet, |data, _, _| {
            data.cells.insert_rows(have_rows, target_rows - have_rows)?;
            data.cells
                .insert_cols(have_columns, target_columns - have_columns)
        });
        self.graph.invalidate();
        if grown {
            Ok(())
        } else {
            Err(refused())
        }
    }
}

/// The master of a shared formula group: its cell, its text in editor
/// spelling and its entry, which its members copy.
struct SharedMaster {
    at: CellAddress,
    text: String,
    entry: FormulaEntry,
}

/// Fills one sheet a block of rows at a time through the store's range writer.
struct StoreSink<'a> {
    store: &'a mut CellStore,
    sheet: SheetHandle,
    pool_ids: &'a [u32],
    /// The block's first row, its rows in use and its width: the sheet's columns.
    start_row: usize,
    rows_used: usize,
    columns: usize,
    cells: Vec<StyledCell>,
    formulas: FxHashMap<CellKey, FormulaEntry>,
    /// The style a row gives its cells without one.
    row_style: Option<u32>,
    shared: Vec<Option<SharedMaster>>,
    spills: SpillAreas,
}

/// The areas of the dynamic arrays read so far that reach the row being
/// read. Excel saves the values a dynamic array spilled in the cells it
/// covers; read as values, they would block the spill.
///
/// The active areas sit in a vector sorted by first column: areas that reach
/// one row never share a column, so a cell finds the only candidate by
/// binary search. A map and a heap cost the lazily loaded family 4 KB Brotli.
#[derive(Default)]
struct SpillAreas {
    active: Vec<CellRange>,
    /// The row the areas were last dropped for.
    expired_for: u32,
}

impl SpillAreas {
    /// Drops the areas that end above `row`, once per row.
    fn expire(&mut self, row: u32) {
        if row != self.expired_for {
            self.active.retain(|area| area.last.row >= row);
            self.expired_for = row;
        }
    }

    /// The index of the first active area that starts after `column`.
    fn after(&self, column: u32) -> usize {
        self.active
            .partition_point(|area| area.first.column <= column)
    }

    /// Whether an area covers `at`, other than its formula's own cell.
    fn covers(&mut self, at: CellAddress) -> bool {
        if self.active.is_empty() {
            return false;
        }
        self.expire(at.row);
        let index = self.after(at.column);
        index
            .checked_sub(1)
            .and_then(|left| self.active.get(left))
            .is_some_and(|area| {
                at.column <= area.last.column && at.row >= area.first.row && at != area.first
            })
    }

    /// Adds the area of a dynamic array whose formula is at its first cell,
    /// unless it overlaps an active area, which then keeps its cells.
    fn add(&mut self, area: CellRange) {
        self.expire(area.first.row);
        let index = self.after(area.first.column);
        let left = index.checked_sub(1).and_then(|left| self.active.get(left));
        let overlaps = left.is_some_and(|other| other.last.column >= area.first.column)
            || self
                .active
                .get(index)
                .is_some_and(|right| right.first.column <= area.last.column);
        if !overlaps {
            self.active.insert(index, area);
        }
    }
}

impl<'a> StoreSink<'a> {
    fn new(store: &'a mut CellStore, sheet: SheetHandle, pool_ids: &'a [u32]) -> Self {
        let columns = store.sheets[sheet].cells.n_cols();
        Self {
            store,
            sheet,
            pool_ids,
            start_row: 0,
            rows_used: 0,
            columns,
            cells: vec![StyledCell::EMPTY; BLOCK_ROWS * columns],
            formulas: FxHashMap::default(),
            row_style: None,
            shared: Vec::new(),
            spills: SpillAreas::default(),
        }
    }

    fn event(&mut self, event: &SheetEvent<'_>) -> Result<(), ImportError> {
        match event {
            SheetEvent::Dimension(range) => {
                let rows = usize_from_u32(range.last.row) + 1;
                let columns = usize_from_u32(range.last.column) + 1;
                self.reshape(rows, columns)
            }
            SheetEvent::Row(row) => {
                self.row_style = row.style.filter(|_| row.custom_format);
                Ok(())
            }
            SheetEvent::Cell(cell) => self.cell(cell),
        }
    }

    /// Grows the sheet to `rows` by `columns`. A wider sheet takes a wider
    /// block, with the rows read so far moved over: flushing them instead
    /// would let the next flush of the same rows, written from column 0,
    /// empty the cells the first one wrote.
    fn reshape(&mut self, rows: usize, columns: usize) -> Result<(), ImportError> {
        self.store.grow_sheet(self.sheet, rows, columns)?;
        let width = self.store.sheets[self.sheet].cells.n_cols();
        if width != self.columns {
            let mut wider = vec![StyledCell::EMPTY; BLOCK_ROWS * width];
            let old = self.columns;
            for (from, to) in self.cells[..self.rows_used * old]
                .chunks_exact(old)
                .zip(wider.chunks_exact_mut(width))
            {
                to[..old].copy_from_slice(from);
            }
            self.columns = width;
            self.cells = wider;
        }
        Ok(())
    }

    fn cell(&mut self, cell: &Cell<'_>) -> Result<(), ImportError> {
        let row = usize_from_u32(cell.address.row);
        let column = usize_from_u32(cell.address.column);
        let rows = self.store.sheets[self.sheet].cells.row_count();
        if column >= self.columns || row >= rows {
            self.reshape(row + 1, column + 1)?;
        }
        if self.rows_used == 0 || row >= self.start_row + BLOCK_ROWS || row < self.start_row {
            self.flush()?;
            self.start_row = row;
        }
        self.rows_used = self.rows_used.max(row - self.start_row + 1);
        let offset = (row - self.start_row) * self.columns + column;
        let style = cell.style.or(self.row_style).unwrap_or(0);
        let formula = match &cell.formula {
            Some(formula) => self.formula(cell, formula.kind, formula.text, style),
            None => None,
        };
        let written = match formula {
            Some(formula_cell) => formula_cell,
            None if self.spills.covers(cell.address) => StyledCell {
                style,
                ..StyledCell::EMPTY
            },
            None => self.literal(cell.value, style),
        };
        self.cells[offset] = written;
        Ok(())
    }

    /// Records the formula of `cell` and gives its formula cell, or `None`
    /// for a cell that keeps its saved value: a data table, a type this
    /// reader does not know, a shared formula whose master is missing.
    fn formula(
        &mut self,
        cell: &Cell<'_>,
        kind: FormulaKind,
        text: &str,
        style: u32,
    ) -> Option<StyledCell> {
        let at = cell.address;
        let dynamic_array = kind == FormulaKind::Array && cell.cell_metadata > 0;
        if let Some(area) = cell.formula.as_ref().and_then(|formula| formula.range) {
            if dynamic_array && area.first == at {
                self.spills.add(area);
            }
        }
        let entry = match kind {
            FormulaKind::Normal | FormulaKind::Array => {
                self.parse(&editor_spelling(text, dynamic_array), at)
            }
            FormulaKind::Shared(group) if text.is_empty() => self.member(group, at)?,
            FormulaKind::Shared(group) => {
                let spelled = editor_spelling(text, false);
                let entry = self.parse(&spelled, at);
                let index = usize_from_u32(group);
                if self.shared.len() <= index {
                    self.shared.resize_with(index + 1, || None);
                }
                self.shared[index] = Some(SharedMaster {
                    at,
                    text: spelled,
                    entry: entry.clone(),
                });
                entry
            }
            FormulaKind::DataTable | FormulaKind::Unknown => return None,
        };
        self.formulas.insert((at.row, at.column), entry);
        Some(StyledCell::formula(style))
    }

    fn parse(&self, source: &str, at: CellAddress) -> FormulaEntry {
        self.store
            .parse_formula_entry(source, self.sheet, at.row, at.column)
    }

    /// The entry of a member of shared formula `group` at `at`: the master's
    /// tree moved, which costs no parse; where that could differ from Excel,
    /// the master's text with its references moved, parsed.
    fn member(&self, group: u32, at: CellAddress) -> Option<FormulaEntry> {
        let master = self.shared.get(usize_from_u32(group))?.as_ref()?;
        let row_delta = i64::from(at.row) - i64::from(master.at.row);
        let column_delta = i64::from(at.column) - i64::from(master.at.column);
        let names = self.store.name_scope(self.sheet);
        if let Some(moved) = master.entry.translated(names, row_delta, column_delta) {
            return Some(moved);
        }
        let source = rewrite_references(&master.text, |reference, _| {
            translate_relative_refs(reference, row_delta, column_delta);
        });
        Some(self.parse(&source, at))
    }

    fn literal(&mut self, value: FileValue<'_>, style: u32) -> StyledCell {
        let (kind, payload) = match value {
            FileValue::Blank => (KIND_EMPTY, 0),
            FileValue::Number(number) => (KIND_NUMBER, encode_num(number)),
            FileValue::Boolean(truth) => (KIND_BOOL, encode_num(f64::from(u8::from(truth)))),
            FileValue::SharedString(index) => match self.pool_ids.get(usize_from_u32(index)) {
                Some(&id) => (KIND_STRING, encode_str_id(id)),
                None => (KIND_EMPTY, 0),
            },
            FileValue::Error(text) => error_literal(text),
            FileValue::InlineString(text) | FileValue::Text(text) | FileValue::Date(text) => {
                (KIND_STRING, encode_str_id(self.store.intern(text)))
            }
        };
        StyledCell {
            kind,
            payload,
            style,
        }
    }

    /// Writes the block's rows in use through the store's range writer.
    fn flush(&mut self) -> Result<(), ImportError> {
        if self.rows_used == 0 {
            return Ok(());
        }
        let (rows, columns) = (self.rows_used, self.columns);
        let revision = self.store.local_dirty_revision();
        if let (Some(dirty_revision), Some(rect)) = (
            revision,
            DirtyRect::of_block(self.start_row, 0, rows, columns),
        ) {
            if !self.store.sheets[self.sheet]
                .cells
                .prepare_dirty_rect(rect, dirty_revision)
            {
                return Err("xlsx-import-dirty-capacity".to_owned());
            }
        }
        let at = RangeWriteAt {
            sheet: self.sheet,
            start: (self.start_row, 0),
            revision,
        };
        let cells = &self.cells;
        let written = self.store.replace_range_sources(
            at,
            (rows, columns),
            std::mem::take(&mut self.formulas),
            |row, column| cells[row * columns + column],
        );
        self.cells[..rows * columns].fill(StyledCell::EMPTY);
        self.rows_used = 0;
        if written {
            Ok(())
        } else {
            Err("xlsx-import-resource-limit".to_owned())
        }
    }
}

/// The class of a reader failure. Not the reader's own codes: their table
/// of words and hints would join the data that the primary module carries.
const fn failure_code(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Io(_) => "xlsx-io",
        ErrorKind::Zip(_) => "xlsx-zip",
        ErrorKind::Xml(_) => "xlsx-xml",
        ErrorKind::Format(_) => "xlsx-format",
        ErrorKind::Limit(_) => "xlsx-limit",
    }
}

/// The size of an edge that holds `needed` cells: `have` when it does, else
/// at least double, at most `max`.
fn grown_edge(have: usize, needed: usize, max: usize) -> usize {
    if needed <= have {
        have
    } else {
        needed.max(have.saturating_mul(2)).min(max).max(needed)
    }
}

/// `=` and the editor spelling of an XLSX formula's text.
fn editor_spelling(text: &str, dynamic_array: bool) -> String {
    let spelled = cell_formula_from_xlsx(text, dynamic_array);
    format!("={}", spelled.as_deref().unwrap_or(text))
}

/// The error value an error cell's text names, or the text when it names none.
fn error_literal(text: &str) -> (u8, u64) {
    let slots = 0..u64::try_from(FormulaError::COUNT).unwrap_or(0);
    slots
        .filter_map(|slot| FormulaError::from_slot(slot).map(|error| (slot, error)))
        .find(|(_, error)| error.sentinel() == text)
        .map_or((KIND_EMPTY, 0), |(slot, _)| (KIND_ERROR, slot))
}
