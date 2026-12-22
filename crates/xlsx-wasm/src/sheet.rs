//! A worksheet read in the module and handed over in flat batches of rows
//! and cells: a few typed arrays and one text per batch, never one
//! JavaScript object per cell.

use std::mem;

use sheetwrite_xlsx::{
    Cell, Formula, FormulaKind, Problem, ProblemCode, Row, SheetEvent, SheetReader, SheetSource,
    Value,
};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::{part_input, reader_limits, utf16_units, PartInput, ReadFailure};

/// Numbers per row in [`WorksheetBatches::take_rows`]: the row's index, its
/// style or -1, its height in points or NaN, its flags, and where its cells
/// end in the batch's cell arrays.
const ROW_FIELDS: usize = 5;
const ROW_CELLS_END: usize = 4;
/// Bits of a row's flags; the outline level is the flags divided by 16.
const ROW_CUSTOM_HEIGHT: u8 = 1;
const ROW_CUSTOM_FORMAT: u8 = 2;
const ROW_HIDDEN: u8 = 4;
const ROW_COLLAPSED: u8 = 8;
const ROW_OUTLINE_UNIT: u8 = 16;

/// A cell's kind: the value's type in the low three bits, then flags.
const VALUE_BLANK: u8 = 0;
const VALUE_NUMBER: u8 = 1;
const VALUE_BOOLEAN: u8 = 2;
const VALUE_SHARED_STRING: u8 = 3;
const VALUE_INLINE_STRING: u8 = 4;
const VALUE_TEXT: u8 = 5;
const VALUE_ERROR: u8 = 6;
const VALUE_DATE: u8 = 7;
const CELL_FORMULA: u8 = 8;
const CELL_RICH_TEXT: u8 = 16;
const CELL_PHONETIC_TEXT: u8 = 32;

/// A formula's kind.
const FORMULA_NORMAL: u8 = 0;
const FORMULA_ARRAY: u8 = 1;
const FORMULA_SHARED: u8 = 2;
const FORMULA_DATA_TABLE: u8 = 3;
const FORMULA_UNKNOWN: u8 = 4;
/// Set beside the kind of a formula Excel calculates always.
const FORMULA_ALWAYS: u8 = 8;
/// Where a formula has no range, in place of each of its four corners.
const NO_RANGE: u32 = u32::MAX;

/// No style index: the host reads it as absent.
const NO_STYLE: f64 = -1.0;

/// One worksheet part, read a batch at a time. The batch's arrays are
/// moved out by the `take` methods, so each crosses to JavaScript once.
///
/// Texts follow cell order: a cell whose value is text (inline string,
/// formula text result, error, date) has one, then a formula cell has its
/// formula's; [`Self::take_text_ends`] gives where each ends.
#[wasm_bindgen]
#[derive(Debug)]
pub struct WorksheetBatches {
    reader: SheetReader<PartInput>,
    /// A row read past the end of the last batch, which starts the next.
    next_row: Option<Row>,
    batch: Batch,
}

#[wasm_bindgen]
impl WorksheetBatches {
    /// Reads the worksheet whose compressed bytes are `data`, as the host's
    /// ZIP directory describes it in `entry` (method, CRC-32, inflated size),
    /// within `limits`; `part` names it in errors. The part's bytes outside
    /// its rows are kept for [`Self::frame_head`] and [`Self::take_frame`].
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(data: Box<[u8]>, entry: &[u32], part: &str, limits: &[u32]) -> Self {
        let reader = SheetReader::new(part_input(data, entry), part, &reader_limits(limits));
        Self {
            reader: reader.keep_frame(),
            next_row: None,
            batch: Batch::default(),
        }
    }

    /// Reads up to the first row; true when the sheet has one. The frame
    /// head is then the part before its rows.
    ///
    /// # Errors
    ///
    /// The reader's failure when the part cannot be inflated or read.
    pub fn start(&mut self) -> Result<bool, ReadFailure> {
        while let Some(event) = self.reader.next_event()? {
            match event {
                SheetEvent::Dimension(_) | SheetEvent::Cell(_) => {}
                SheetEvent::Row(row) => {
                    self.next_row = Some(row);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Reads the next batch: whole rows until at least `cells_min` cells
    /// are read or the part ends. True while rows are left for another batch.
    ///
    /// # Errors
    ///
    /// The reader's failure when the part cannot be inflated or read.
    pub fn read(&mut self, cells_min: u32) -> Result<bool, ReadFailure> {
        self.batch.clear();
        let Some(first) = self.next_row.take() else {
            return Ok(false);
        };
        self.batch.open_row(&first);
        let cells_min_count = usize_from_u32(cells_min);
        loop {
            let Some(event) = self.reader.next_event()? else {
                self.batch.close_row();
                return Ok(false);
            };
            match event {
                SheetEvent::Dimension(_) => {}
                SheetEvent::Row(row) if self.batch.columns.len() >= cells_min_count => {
                    self.batch.close_row();
                    self.next_row = Some(row);
                    return Ok(true);
                }
                SheetEvent::Row(row) => {
                    self.batch.close_row();
                    self.batch.open_row(&row);
                }
                SheetEvent::Cell(cell) => {
                    self.batch.push_cell(&cell);
                    self.batch.mark_text_problems(&self.reader.take_problems());
                }
            }
        }
    }

    /// The worksheet so far as a whole part, before its rows when called
    /// after [`Self::start`]: what a host reads columns and views from.
    #[wasm_bindgen(js_name = frameHead)]
    pub fn frame_head(&mut self) -> Vec<u8> {
        self.reader.frame_head()
    }

    /// The worksheet without its rows, once the last batch is read.
    #[wasm_bindgen(js_name = takeFrame)]
    pub fn take_frame(&mut self) -> Vec<u8> {
        self.reader.take_frame()
    }

    /// The batch's rows, five numbers each.
    #[wasm_bindgen(js_name = takeRows)]
    pub fn take_rows(&mut self) -> Vec<f64> {
        mem::take(&mut self.batch.rows)
    }

    /// Each cell's column.
    #[wasm_bindgen(js_name = takeColumns)]
    pub fn take_columns(&mut self) -> Vec<u32> {
        mem::take(&mut self.batch.columns)
    }

    /// Each cell's own style index, or -1.
    #[wasm_bindgen(js_name = takeStyles)]
    pub fn take_styles(&mut self) -> Vec<f64> {
        mem::take(&mut self.batch.styles)
    }

    /// Each cell's kind: value type and flags.
    #[wasm_bindgen(js_name = takeKinds)]
    pub fn take_kinds(&mut self) -> Vec<u8> {
        mem::take(&mut self.batch.kinds)
    }

    /// Each cell's number, boolean (0 or 1) or shared string index; 0 for other values.
    #[wasm_bindgen(js_name = takeNumbers)]
    pub fn take_numbers(&mut self) -> Vec<f64> {
        mem::take(&mut self.batch.numbers)
    }

    /// Each cell's cell metadata and value metadata records, two numbers per cell.
    #[wasm_bindgen(js_name = takeMetadata)]
    pub fn take_metadata(&mut self) -> Vec<u32> {
        mem::take(&mut self.batch.metadata)
    }

    /// Each formula's kind, with a flag for one Excel calculates always.
    #[wasm_bindgen(js_name = takeFormulaKinds)]
    pub fn take_formula_kinds(&mut self) -> Vec<u8> {
        mem::take(&mut self.batch.formula_kinds)
    }

    /// Each formula's shared group, then its range's corners or `u32::MAX`
    /// four times: five numbers per formula.
    #[wasm_bindgen(js_name = takeFormulaFields)]
    pub fn take_formula_fields(&mut self) -> Vec<u32> {
        mem::take(&mut self.batch.formula_fields)
    }

    /// The batch's texts, back to back.
    #[wasm_bindgen(js_name = takeText)]
    pub fn take_text(&mut self) -> String {
        mem::take(&mut self.batch.text)
    }

    /// Where each text ends, in UTF-16 code units.
    #[wasm_bindgen(js_name = takeTextEnds)]
    pub fn take_text_ends(&mut self) -> Vec<u32> {
        mem::take(&mut self.batch.text_ends)
    }
}

/// The rows and cells of one batch, in the arrays the host takes.
#[derive(Debug, Default)]
struct Batch {
    rows: Vec<f64>,
    columns: Vec<u32>,
    styles: Vec<f64>,
    kinds: Vec<u8>,
    numbers: Vec<f64>,
    /// Each cell's cell metadata and value metadata records, 0 without one.
    metadata: Vec<u32>,
    formula_kinds: Vec<u8>,
    formula_fields: Vec<u32>,
    text: String,
    text_ends: Vec<u32>,
    /// The UTF-16 length of `text`.
    text_units: usize,
}

impl Batch {
    fn clear(&mut self) {
        self.rows.clear();
        self.columns.clear();
        self.styles.clear();
        self.kinds.clear();
        self.numbers.clear();
        self.metadata.clear();
        self.formula_kinds.clear();
        self.formula_fields.clear();
        self.text.clear();
        self.text_ends.clear();
        self.text_units = 0;
    }

    fn open_row(&mut self, row: &Row) {
        let mut flags = row.outline_level.saturating_mul(ROW_OUTLINE_UNIT);
        for (set, bit) in [
            (row.custom_height, ROW_CUSTOM_HEIGHT),
            (row.custom_format, ROW_CUSTOM_FORMAT),
            (row.hidden, ROW_HIDDEN),
            (row.collapsed, ROW_COLLAPSED),
        ] {
            if set {
                flags |= bit;
            }
        }
        self.rows.extend_from_slice(&[
            f64::from(row.index),
            row.style.map_or(NO_STYLE, f64::from),
            row.height.unwrap_or(f64::NAN),
            f64::from(flags),
            0.0,
        ]);
    }

    /// Records where the row opened last ends in the cell arrays.
    fn close_row(&mut self) {
        let end = f64::from(u32_from_usize(self.columns.len()));
        let last_row = self.rows.len().checked_sub(ROW_FIELDS);
        if let Some(field) = last_row.and_then(|start| self.rows.get_mut(start + ROW_CELLS_END)) {
            *field = end;
        }
    }

    fn push_text(&mut self, piece: &str) {
        self.text.push_str(piece);
        self.text_units += utf16_units(piece);
        self.text_ends.push(u32_from_usize(self.text_units));
    }

    fn push_cell(&mut self, cell: &Cell<'_>) {
        let (value_kind, number, text) = match cell.value {
            Value::Blank => (VALUE_BLANK, 0.0, None),
            Value::Number(number) => (VALUE_NUMBER, number, None),
            Value::Boolean(value) => (VALUE_BOOLEAN, f64::from(u8::from(value)), None),
            Value::SharedString(index) => (VALUE_SHARED_STRING, f64::from(index), None),
            Value::InlineString(text) => (VALUE_INLINE_STRING, 0.0, Some(text)),
            Value::Text(text) => (VALUE_TEXT, 0.0, Some(text)),
            Value::Error(text) => (VALUE_ERROR, 0.0, Some(text)),
            Value::Date(text) => (VALUE_DATE, 0.0, Some(text)),
        };
        self.columns.push(cell.address.column);
        self.styles.push(cell.style.map_or(NO_STYLE, f64::from));
        self.numbers.push(number);
        self.metadata
            .extend_from_slice(&[cell.cell_metadata, cell.value_metadata]);
        if let Some(piece) = text {
            self.push_text(piece);
        }
        if let Some(formula) = &cell.formula {
            self.kinds.push(value_kind | CELL_FORMULA);
            self.push_formula(formula);
        } else {
            self.kinds.push(value_kind);
        }
    }

    fn push_formula(&mut self, formula: &Formula<'_>) {
        let (kind, shared_group) = match formula.kind {
            FormulaKind::Normal => (FORMULA_NORMAL, 0),
            FormulaKind::Array => (FORMULA_ARRAY, 0),
            FormulaKind::Shared(group) => (FORMULA_SHARED, group),
            FormulaKind::DataTable => (FORMULA_DATA_TABLE, 0),
            FormulaKind::Unknown => (FORMULA_UNKNOWN, 0),
        };
        let corners = formula.range.map_or([NO_RANGE; 4], |range| {
            [
                range.first.row,
                range.first.column,
                range.last.row,
                range.last.column,
            ]
        });
        let always = if formula.always { FORMULA_ALWAYS } else { 0 };
        self.formula_kinds.push(kind | always);
        self.formula_fields.push(shared_group);
        self.formula_fields.extend_from_slice(&corners);
        self.push_text(formula.text);
    }

    /// Flags the cell read last with the text the reader did not keep as the file had it.
    fn mark_text_problems(&mut self, problems: &[Problem]) {
        let Some(kind) = self.kinds.last_mut() else {
            return;
        };
        for problem in problems {
            *kind |= match problem.code {
                ProblemCode::RichTextFlattened => CELL_RICH_TEXT,
                ProblemCode::PhoneticTextDropped => CELL_PHONETIC_TEXT,
            };
        }
    }
}
