//! Experimental: the store's sheets written as an XLSX file by the
//! `sheetwrite-xlsx` writer, inside the lazily loaded `xlsx` family. Each
//! cell goes from the store to the worksheet's XML with no JavaScript copy:
//! its value, or its formula with the result the store calculated.
//!
//! Not written yet: styles, column widths, merges, names and the other
//! parts of a workbook.

use super::*;
use crate::convert::u32_from_usize;
use crate::formula_xlsx::cell_formula_to_xlsx;
use sheetwrite_xlsx::{
    Cell, CellAddress, CellRange, Formula, FormulaKind, SheetEvent, SheetInfo, SheetSink,
    StringTable, Value as FileValue, Visibility, WorkbookWriter, WriteOptions,
    DYNAMIC_ARRAY_CELL_METADATA,
};

/// The deflate level when the caller asks for none.
const LEVEL_DEFAULT: u8 = WriteOptions::DEFAULT.compression_level;
/// A pool id with no shared string index yet.
const UNSHARED: u32 = u32::MAX;
/// Excel's last row and column: a blocked spill's range can run past them.
const LAST_ROW: u32 = 1_048_575;
const LAST_COLUMN: u32 = 16_383;

#[wasm_bindgen]
impl CellStore {
    /// Experimental: writes `sheets`, in that order, as an XLSX file:
    /// values, formulas and their results. `level` is the deflate level, 0
    /// to 10; any other value takes the default.
    #[wasm_bindgen(js_name = exportXlsxCells)]
    pub fn export_xlsx_cells(&self, sheets: &[u32], level: u8) -> Result<Vec<u8>, JsError> {
        let compression_level = if level <= 10 { level } else { LEVEL_DEFAULT };
        self.export_xlsx(sheets, WriteOptions { compression_level })
            .map_err(|error| JsError::new(failure_code(&error)))
    }
}

impl CellStore {
    fn export_xlsx(
        &self,
        sheets: &[u32],
        options: WriteOptions,
    ) -> Result<Vec<u8>, sheetwrite_xlsx::Error> {
        let mut writer = WorkbookWriter::new(Vec::new(), &options);
        let mut shared = SharedText {
            table: StringTable::default(),
            by_pool_id: vec![UNSHARED; self.strings.len()],
            formula: String::new(),
            dynamic_arrays: false,
        };
        for &raw in sheets {
            let handle = SheetHandle::from_raw(raw);
            let Some(data) = self.sheets.get(handle.index()) else {
                continue;
            };
            let info = SheetInfo {
                name: self.sheet_names[handle].clone(),
                visibility: Visibility::Visible,
            };
            let mut sink = writer.sheet(info)?;
            self.write_sheet_cells(data, &mut shared, &mut sink)?;
            sink.finish()?;
        }
        writer.shared_strings(shared.table.strings())?;
        if shared.dynamic_arrays {
            writer.dynamic_array_metadata()?;
        }
        writer.finish()
    }

    /// Every cell of `data` with a value or a formula, row by row.
    fn write_sheet_cells(
        &self,
        data: &SheetData,
        shared: &mut SharedText,
        sink: &mut impl SheetSink,
    ) -> Result<(), sheetwrite_xlsx::Error> {
        for row in 0..data.cells.row_count() {
            for column in 0..data.cells.n_cols() {
                self.write_cell(data, (row, column), shared, sink)?;
            }
        }
        Ok(())
    }

    /// The cell at `at`, unless it holds neither a value nor a formula. A
    /// cell a spill covers holds the spilled value, as Excel saves it.
    fn write_cell(
        &self,
        data: &SheetData,
        (row, column): (usize, usize),
        shared: &mut SharedText,
        sink: &mut impl SheetSink,
    ) -> Result<(), sheetwrite_xlsx::Error> {
        let index = data.cells.index(row, column);
        let address = CellAddress {
            row: u32_from_usize(row),
            column: u32_from_usize(column),
        };
        let (kind, payload) = data.cells.source_at(index);
        let mut cell_metadata = 0;
        let (value, formula) = match (kind, cell_key(row, column)) {
            (KIND_FORMULA, None) => return Ok(()),
            (KIND_EMPTY, key) => {
                let spilled = key.and_then(|cell| data.spill.owner(cell)).is_some();
                let Some((kind, payload)) =
                    data.cells.calculated_cell_at(index).filter(|_| spilled)
                else {
                    return Ok(());
                };
                let value =
                    self.literal_value(kind, payload, &mut shared.table, &mut shared.by_pool_id);
                (value, None)
            }
            (KIND_FORMULA, Some(key)) => {
                let Some((text, dynamic)) = self.xlsx_formula(data, key, &mut shared.formula)
                else {
                    return Ok(());
                };
                // A blocked spill covers only its anchor: a range over the
                // cells that block it would drop their values on reading.
                let spill = data.spill.installed(key);
                let blocked = data.spill.attempt(key).is_some();
                let formula = if dynamic || blocked {
                    shared.dynamic_arrays = true;
                    cell_metadata = DYNAMIC_ARRAY_CELL_METADATA;
                    let last = spill.map_or(address, |range| CellAddress {
                        row: range.row_end.min(LAST_ROW),
                        column: range.col_end.min(LAST_COLUMN),
                    });
                    Formula {
                        text,
                        kind: FormulaKind::Array,
                        range: Some(CellRange {
                            first: address,
                            last,
                        }),
                    }
                } else {
                    Formula {
                        text,
                        kind: FormulaKind::Normal,
                        range: None,
                    }
                };
                (self.formula_result(data, key, index), Some(formula))
            }
            _ => (
                self.literal_value(kind, payload, &mut shared.table, &mut shared.by_pool_id),
                None,
            ),
        };
        let cell = Cell {
            address,
            style: None,
            value,
            formula,
            cell_metadata,
            value_metadata: 0,
        };
        sink.event(&SheetEvent::Cell(cell))
    }

    /// The formula of the cell at `key` in the file's spelling, without its
    /// `=`, left in `text`, and whether Excel must read it as a dynamic
    /// array; `None` for a cell whose entry holds no formula.
    fn xlsx_formula<'t>(
        &self,
        data: &SheetData,
        key: CellKey,
        text: &'t mut String,
    ) -> Option<(&'t str, bool)> {
        let entry = data.formulas.get(key, &self.formula_slots)?;
        if !entry.is_formula() {
            return None;
        }
        let source = entry.source(&self.written_names());
        let (changed, dynamic) = cell_formula_to_xlsx(&source);
        text.clear();
        text.push_str(changed.as_deref().unwrap_or(&source));
        Some((text.strip_prefix('=').unwrap_or(text), dynamic))
    }

    /// The result the store calculated for the formula at `key`, as the file saves it.
    fn formula_result(&self, data: &SheetData, key: CellKey, index: usize) -> FileValue<'_> {
        if let Some(error) = formula_error_at(data, key, &self.formula_slots) {
            return FileValue::Error(error.sentinel());
        }
        match data.cells.calculated_cell_at(index) {
            Some((KIND_NUMBER, payload)) => FileValue::Number(payload_num(payload)),
            Some((KIND_BOOL, payload)) => FileValue::Boolean(payload_num(payload) != 0.0),
            Some((KIND_STRING, payload)) => self
                .strings
                .get(payload_str_id(payload))
                .map_or(FileValue::Blank, FileValue::Text),
            Some((KIND_ERROR, payload)) => FormulaError::from_slot(payload)
                .map_or(FileValue::Blank, |error| FileValue::Error(error.sentinel())),
            Some(_) | None => FileValue::Blank,
        }
    }

    /// A cell's own value as the file saves it; text goes into the shared strings.
    fn literal_value(
        &self,
        kind: u8,
        payload: u64,
        table: &mut StringTable,
        by_pool_id: &mut [u32],
    ) -> FileValue<'static> {
        match kind {
            KIND_NUMBER => FileValue::Number(payload_num(payload)),
            KIND_BOOL => FileValue::Boolean(payload_num(payload) != 0.0),
            KIND_STRING => {
                let id = payload_str_id(payload);
                self.strings.get(id).map_or(FileValue::Blank, |text| {
                    FileValue::SharedString(shared_index(table, by_pool_id, id, text))
                })
            }
            KIND_ERROR => FormulaError::from_slot(payload)
                .map_or(FileValue::Blank, |error| FileValue::Error(error.sentinel())),
            _ => FileValue::Blank,
        }
    }
}

/// The shared strings being written, the index each pool string got, and
/// the formula text of the cell being written.
struct SharedText {
    table: StringTable,
    /// By the store's pool id: the string's index in `table`, or [`UNSHARED`].
    /// A pool id is looked up, not the text hashed, for every text cell.
    by_pool_id: Vec<u32>,
    formula: String,
    /// Whether a dynamic array was written, so the file needs its metadata.
    dynamic_arrays: bool,
}

/// The shared string index of pool string `id`, whose text is `text`.
fn shared_index(table: &mut StringTable, by_pool_id: &mut [u32], id: u32, text: &str) -> u32 {
    let slot = usize::try_from(id)
        .ok()
        .and_then(|at| by_pool_id.get_mut(at));
    match slot {
        Some(&mut index) if index != UNSHARED => index,
        Some(place) => {
            *place = table.intern(text);
            *place
        }
        None => table.intern(text),
    }
}

/// The class of a writer failure, as the import reports its own.
fn failure_code(error: &sheetwrite_xlsx::Error) -> &'static str {
    match error.kind() {
        sheetwrite_xlsx::ErrorKind::Io(_) => "xlsx-io",
        sheetwrite_xlsx::ErrorKind::Zip(_) => "xlsx-zip",
        sheetwrite_xlsx::ErrorKind::Xml(_) => "xlsx-xml",
        sheetwrite_xlsx::ErrorKind::Format(_) => "xlsx-format",
        sheetwrite_xlsx::ErrorKind::Limit(_) => "xlsx-limit",
    }
}
