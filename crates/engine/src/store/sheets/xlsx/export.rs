//! The store's sheets written as an XLSX file. Each cell goes from the store
//! to the worksheet's XML with no JavaScript copy: its value, or its formula
//! with the result the store calculated.
//!
//! The store's link sheets go out as the file's links to other workbooks,
//! with their values, and formulas name a linked book by its number.

use super::*;
use crate::calc::is_external_sheet;
use crate::eval::always_calculated_formulas;
use crate::float_text::{shortest_digits, NumberText};
use crate::formula_slots::FormulaWork;
use crate::formula_xlsx::{cell_formula_to_xlsx, changed_books};
use sheetwrite_xlsx::{
    Cell, CellAddress, CopiedPart, ExternalBook, ExternalCell, ExternalSheet, ExternalValue,
    Formula, FormulaKind, SheetEvent, SheetInfo, SheetSink, StringTable, Value as FileValue,
    Visibility, WorkbookWriter, WriteOptions, DYNAMIC_ARRAY_CELL_METADATA,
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
    /// Experimental: writes the sheets of `workbook` as an XLSX file: the
    /// store's values, formulas and results, and what `workbook` keeps
    /// besides them. `level` is the deflate level, 0 to 10; any other value
    /// takes the default.
    #[wasm_bindgen(js_name = exportXlsx)]
    pub fn export_xlsx_file(
        &mut self,
        workbook: &XlsxWorkbook,
        level: u8,
    ) -> Result<Vec<u8>, JsError> {
        let compression_level = if level <= 10 { level } else { LEVEL_DEFAULT };
        let options = WriteOptions {
            compression_level,
            number_text,
        };
        self.export_xlsx(workbook, options)
            .map_err(|error| JsError::new(failure_code(&error)))
    }
}

impl CellStore {
    fn export_xlsx(
        &mut self,
        file: &XlsxWorkbook,
        options: WriteOptions,
    ) -> Result<Vec<u8>, sheetwrite_xlsx::Error> {
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let always = always_calculated_formulas(&self.sheets, &self.formula_slots, index);
        let mut writer = WorkbookWriter::new(Vec::new(), &options);
        let mut shared = SharedText {
            table: StringTable::default(),
            by_pool_id: vec![UNSHARED; self.strings.len()],
            formula: String::new(),
            dynamic_arrays: false,
            links: self.linked_books(),
            spellings: FxHashMap::default(),
            always,
        };
        let properties = file.workbook.properties.clone();
        writer.properties(file.workbook.namespaces.clone(), properties);
        let mut written = Vec::with_capacity(file.sheets.len());
        for (index, sheet) in file.sheets.iter().enumerate() {
            let handle = SheetHandle::from_raw(sheet.handle);
            let Some(data) = self.sheets.get(handle.index()) else {
                continue;
            };
            let saved = file.workbook.sheets.get(index);
            let info = SheetInfo {
                name: self.sheet_names[handle].clone(),
                visibility: saved.map_or(Visibility::Visible, |known| known.visibility),
            };
            let mut sink = writer.sheet(info)?;
            sink.describe(sheet.worksheet.clone());
            let from = WrittenSheet {
                data,
                styled: file.styles.is_some(),
            };
            if let Some(range) = used_range(from, sheet.dimension) {
                sink.event(&SheetEvent::Dimension(range))?;
            }
            self.write_sheet_rows(from, &sheet.rows, &mut shared, &mut sink)?;
            sink.finish()?;
            written.push(handle);
        }
        writer.shared_strings(shared.table.strings())?;
        if let Some(styles) = &file.styles {
            writer.styles(styles)?;
        }
        if let Some(theme) = &file.theme {
            writer.copy_part(CopiedPart::Theme, &mut theme.as_slice())?;
        }
        for name in self.exported_names(file, &written, &mut shared.links) {
            writer.defined_name(name);
        }
        if shared.dynamic_arrays {
            writer.dynamic_array_metadata()?;
        }
        for book in &shared.links.books {
            writer.external_link(&self.external_book(book))?;
        }
        writer.finish()
    }

    /// The books of the store's link sheets, each with its sheets, in the
    /// order the sheets were added.
    fn linked_books(&self) -> LinkedBooks {
        let mut links = LinkedBooks::default();
        for (handle, _) in SheetHandle::enumerate(self.sheets.iter()) {
            let name = &self.sheet_names[handle];
            if !self.sheet_alive[handle] || !is_external_sheet(name) {
                continue;
            }
            if let Some((book, sheet)) =
                name.strip_prefix('[').and_then(|rest| rest.split_once(']'))
            {
                let (index, at) = links.place(book, sheet);
                links.books[index].sheets[at].handle = Some(handle);
            }
        }
        links
    }

    /// A linked book as the file saves it: its sheets with their values.
    fn external_book(&self, book: &LinkedBook) -> ExternalBook {
        let sheets = book.sheets.iter().map(|linked| ExternalSheet {
            name: linked.name.clone(),
            cells: linked
                .handle
                .and_then(|sheet| self.sheets.get(sheet.index()))
                .map(|data| self.external_cells(data))
                .unwrap_or_default(),
        });
        ExternalBook {
            target: book.name.clone(),
            sheets: sheets.collect(),
        }
    }

    /// The values of a link sheet, row by row.
    fn external_cells(&self, data: &SheetData) -> Vec<ExternalCell> {
        let mut cells = Vec::new();
        for row in 0..data.cells.row_count() {
            for column in 0..data.cells.n_cols() {
                let (kind, payload) = data.cells.source_at(data.cells.index(row, column));
                let value = match kind {
                    KIND_NUMBER => ExternalValue::Number(payload_num(payload)),
                    KIND_BOOL => ExternalValue::Boolean(payload_num(payload) != 0.0),
                    KIND_STRING => match self.strings.get(payload_str_id(payload)) {
                        Some(text) => ExternalValue::Text(text.to_owned()),
                        None => continue,
                    },
                    KIND_ERROR => match FormulaError::from_slot(payload) {
                        Some(error) => ExternalValue::Error(error.sentinel().to_owned()),
                        None => continue,
                    },
                    _ => continue,
                };
                let address = CellAddress {
                    row: u32_from_usize(row),
                    column: u32_from_usize(column),
                };
                cells.push(ExternalCell { address, value });
            }
        }
        cells
    }

    /// Every row of `rows`, and every cell of `data` with a value, a formula
    /// or, when `styled`, a format, row by row.
    fn write_sheet_rows(
        &self,
        from: WrittenSheet<'_>,
        rows: &[Row],
        shared: &mut SharedText,
        sink: &mut impl SheetSink,
    ) -> Result<(), sheetwrite_xlsx::Error> {
        let mut described = rows.iter().peekable();
        let data = from.data;
        for row in 0..data.cells.row_count() {
            let index = u32_from_usize(row);
            if let Some(attributes) = described.next_if(|next| next.index == index) {
                sink.event(&SheetEvent::Row(*attributes))?;
            }
            for column in 0..data.cells.n_cols() {
                self.write_cell(from, (row, column), shared, sink)?;
            }
        }
        described.try_for_each(|row| sink.event(&SheetEvent::Row(*row)))
    }

    /// The cell at `at`, unless it holds no value, no formula and, when
    /// `styled`, no format. A cell a spill covers holds the spilled value, as
    /// Excel saves it.
    fn write_cell(
        &self,
        WrittenSheet { data, styled }: WrittenSheet<'_>,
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
        let style = Some(data.cells.style_at(index)).filter(|&style| styled && style != 0);
        let mut cell_metadata = 0;
        let (value, formula) = match (kind, cell_key(row, column)) {
            (KIND_FORMULA, None) => return Ok(()),
            (KIND_EMPTY, key) => {
                let spilled = key.and_then(|cell| data.spill.owner(cell)).is_some();
                match data.cells.calculated_cell_at(index).filter(|_| spilled) {
                    Some((kind, payload)) => {
                        let strings = (&mut shared.table, &mut shared.by_pool_id);
                        let value = self.literal_value(kind, payload, strings.0, strings.1);
                        (value, None)
                    }
                    None if style.is_some() => (FileValue::Blank, None),
                    None => return Ok(()),
                }
            }
            (KIND_FORMULA, Some(key)) => {
                let id = data.formulas.id(key);
                let always = id.is_some_and(|formula| shared.always.contains(formula));
                let Some((text, dynamic)) = self.xlsx_formula(data, key, shared) else {
                    return Ok(());
                };
                // A blocked spill covers only its anchor: a range over the
                // cells that block it would drop their values on reading.
                let spill = data.spill.installed(key);
                let blocked = data.spill.attempt(key).is_some();
                let formula = if dynamic || blocked {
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
                        always,
                    }
                } else {
                    Formula {
                        text,
                        kind: FormulaKind::Normal,
                        range: None,
                        always,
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
            style,
            value,
            formula,
            cell_metadata,
            value_metadata: 0,
        };
        sink.event(&SheetEvent::Cell(cell))?;
        shared.dynamic_arrays |= cell_metadata == DYNAMIC_ARRAY_CELL_METADATA;
        Ok(())
    }

    /// The formula of the cell at `key` in the file's spelling, without its
    /// `=`, left in `shared.formula`, and whether Excel must read it as a
    /// dynamic array; `None` for a cell whose entry holds no formula. A
    /// linked book it names that `shared.links` lacks joins them.
    fn xlsx_formula<'t>(
        &self,
        data: &SheetData,
        key: CellKey,
        shared: &'t mut SharedText,
    ) -> Option<(&'t str, bool)> {
        let entry = data.formulas.get(key, &self.formula_slots)?;
        if !entry.is_formula() {
            return None;
        }
        let source = entry.source(&self.written_names());
        let known = shared.spellings.get(entry.template()).copied();
        let (changed, dynamic) = match known {
            Some(Some(dynamic)) => (None, dynamic),
            Some(None) => cell_formula_to_xlsx(&source),
            None => {
                let spelling = cell_formula_to_xlsx(&source);
                if shared.spellings.len() >= SPELLINGS_MAX {
                    shared.spellings.clear();
                }
                let kept = spelling.0.is_none().then_some(spelling.1);
                shared.spellings.insert(entry.template().to_owned(), kept);
                spelling
            }
        };
        let spelled = changed.as_deref().unwrap_or(&source);
        let numbered = numbered_books(spelled, &mut shared.links);
        let text = &mut shared.formula;
        text.clear();
        text.push_str(numbered.as_deref().unwrap_or(spelled));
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

/// `source` with each linked book it names by its number in `links`, `None` when it names none.
fn numbered_books(source: &str, links: &mut LinkedBooks) -> Option<String> {
    changed_books(source, |book, sheet| {
        let (index, _) = links.place(book, sheet);
        Some((index + 1).to_string())
    })
}

/// A name's formula as the file writes it, without its `=`.
pub(super) fn file_spelling(source: &str, links: &mut LinkedBooks) -> String {
    let (changed, _) = cell_formula_to_xlsx(source);
    let spelled = changed.as_deref().unwrap_or(source);
    let numbered = numbered_books(spelled, links);
    let text = numbered.as_deref().unwrap_or(spelled);
    text.strip_prefix('=').unwrap_or(text).to_owned()
}

/// The cells of the sheet being written.
#[derive(Clone, Copy)]
struct WrittenSheet<'a> {
    data: &'a SheetData,
    /// Whether the file has the styles that the cells name.
    styled: bool,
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
    links: LinkedBooks,
    /// By formula template ([`FormulaEntry::template`]): `Some(dynamic)`
    /// when the file spells the formula as the editor does, `None` when the
    /// spelling changes it. The members of a shared formula, which share a
    /// template, are then neither lexed nor read for their shape again:
    /// that took a third of the export of the 1,000,000-cell workbook.
    spellings: FxHashMap<String, Option<bool>>,
    /// The formulas Excel calculates always.
    always: FormulaWork,
}

/// Templates [`SharedText::spellings`] holds before it starts again.
const SPELLINGS_MAX: usize = 4096;

/// The workbooks the file links to; a formula names one by its place here, plus one.
#[derive(Default)]
pub(super) struct LinkedBooks {
    books: Vec<LinkedBook>,
}

/// A linked workbook: its file name and its sheets.
struct LinkedBook {
    name: String,
    sheets: Vec<LinkedSheet>,
}

/// A sheet of a linked workbook, with the store's link sheet that holds its
/// values: `None` for a sheet a formula names that the store lacks.
struct LinkedSheet {
    name: String,
    handle: Option<SheetHandle>,
}

impl LinkedBooks {
    /// The places of `book` and of its `sheet`, both added when missing.
    /// Excel compares both names without case.
    fn place(&mut self, book: &str, sheet: &str) -> (usize, usize) {
        let same = |known: &str, name: &str| known.to_lowercase() == name.to_lowercase();
        let found = self.books.iter().position(|known| same(&known.name, book));
        let index = found.unwrap_or_else(|| {
            self.books.push(LinkedBook {
                name: book.to_owned(),
                sheets: Vec::new(),
            });
            self.books.len() - 1
        });
        let sheets = &mut self.books[index].sheets;
        let at = sheets
            .iter()
            .position(|known| same(&known.name, sheet))
            .unwrap_or_else(|| {
                sheets.push(LinkedSheet {
                    name: sheet.to_owned(),
                    handle: None,
                });
                sheets.len() - 1
            });
        (index, at)
    }
}

/// Excel's spelling of numbers below and from these magnitudes has an exponent.
const EXPONENT_BELOW: f64 = 1e-7;
const EXPONENT_FROM: f64 = 1e21;

/// The writer's text of a number that is not whole, from the engine's own
/// digits: the writer's default spells it with `core`'s float formatting,
/// which would land in the always-loaded module (21 KB). As `f64::to_string`
/// writes it inside `[1e-7, 1e21)`, with an exponent outside.
fn number_text(number: f64, target: &mut Vec<u8>) -> bool {
    if !number.is_finite() {
        return false;
    }
    let magnitude = number.abs();
    if (EXPONENT_BELOW..EXPONENT_FROM).contains(&magnitude) {
        target.extend_from_slice(NumberText::of(number).as_str().as_bytes());
        return true;
    }
    if number.is_sign_negative() {
        target.push(b'-');
    }
    let digits = shortest_digits(magnitude);
    let mut text = Vec::with_capacity(20);
    let mut rest = digits.digits;
    while rest > 0 || text.is_empty() {
        text.push(b'0' + u8::try_from(rest % 10).unwrap_or(0));
        rest /= 10;
    }
    text.reverse();
    target.push(text[0]);
    if text.len() > 1 {
        target.push(b'.');
        target.extend_from_slice(&text[1..]);
    }
    target.push(b'E');
    target.extend_from_slice(digits.exponent.to_string().as_bytes());
    true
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

/// The smallest range that holds `known` and every cell that is written;
/// `None` for a sheet with neither.
fn used_range(
    WrittenSheet { data, styled }: WrittenSheet<'_>,
    known: Option<CellRange>,
) -> Option<CellRange> {
    let used = |row: usize, column: usize| {
        let index = data.cells.index(row, column);
        let shown = || data.cells.calculated_cell_at(index);
        data.cells.source_at(index).0 != KIND_EMPTY
            || (styled && data.cells.style_at(index) != 0)
            || shown().is_some_and(|(kind, _)| kind != KIND_EMPTY)
    };
    let columns = data.cells.n_cols();
    let mut range = known;
    for row in 0..data.cells.row_count() {
        let Some(first) = (0..columns).position(|column| used(row, column)) else {
            continue;
        };
        let last = (first..columns).rfind(|&column| used(row, column));
        let index = u32_from_usize(row);
        let (left, right) = (u32_from_usize(first), u32_from_usize(last.unwrap_or(first)));
        let have = range.unwrap_or(CellRange {
            first: CellAddress {
                row: index,
                column: left,
            },
            last: CellAddress {
                row: index,
                column: right,
            },
        });
        range = Some(CellRange {
            first: CellAddress {
                row: have.first.row.min(index),
                column: have.first.column.min(left),
            },
            last: CellAddress {
                row: have.last.row.max(index),
                column: have.last.column.max(right),
            },
        });
    }
    range
}
