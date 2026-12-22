//! A CSV or TSV file into the cells of a new sheet, as its bytes arrive.

use sheetwrite_delimited::{
    Dialect, Encoding, EncodingSource, Field, FileSink, Place, Problems, ReadError, ReadOptions,
    Reader, RecordSink, Sample,
};

use super::column::{Column, ColumnRequest};
use super::field::{convert, convert_typed, is_identifier, Convert, FieldValue};
use crate::cells::{encode_num, StyledCell};
use crate::eval::text_entry::{Conventions, EntryFormat};
use crate::formula_tokens::check_formula_syntax;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadRefusal, RowBlock, SheetLoad};
use crate::store::CellStore;
use crate::types::{KIND_BOOL, KIND_ERROR, KIND_NUMBER, KIND_STRING};

/// What quotes around a field say about its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuotedFields {
    /// The field is text, and `""` an empty one.
    Text,
    /// Nothing, as in Excel: the field converts and `""` is a blank.
    Convert,
    /// The field is text when its characters don't need the quotes, unless
    /// the file quotes every value. Sheetwrite and many databases mark text
    /// this way, while `"1,234.50"` has quotes only for its comma.
    TextWhereNeedless,
}

#[derive(Clone, Debug)]
pub(crate) struct ImportOptions {
    pub(crate) read: ReadOptions,
    pub(crate) convert: Convert,
    pub(crate) conventions: Conventions,
    /// By the file's columns; later ones are [`ColumnRequest::Unset`].
    pub(crate) columns: Vec<ColumnRequest>,
    pub(crate) quoted_fields: QuotedFields,
    /// The first records to keep as written, for a preview.
    pub(crate) first_rows_max: usize,
    pub(crate) cells_max: usize,
}

pub(crate) type ImportError = ReadError<LoadRefusal>;

pub(crate) struct Import {
    reader: Reader,
    cells: CellSink,
}

impl Import {
    pub(crate) fn new(options: ImportOptions) -> Self {
        Self {
            reader: Reader::new(options.read),
            cells: CellSink::new(options),
        }
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<(), ImportError> {
        self.reader.push(bytes, &mut self.cells)
    }

    pub(crate) fn finish(&mut self) -> Result<(), ImportError> {
        self.reader.finish(&mut self.cells)?;
        self.cells.flush().map_err(ReadError::Refused)
    }

    /// Rows and columns of the sheet, without the columns skipped.
    pub(crate) fn size(&self) -> (usize, usize) {
        (self.cells.load.rows(), self.cells.load.columns())
    }

    pub(crate) const fn rows_read(&self) -> usize {
        self.reader.rows()
    }

    pub(crate) const fn encoding(&self) -> (Encoding, EncodingSource) {
        self.reader.encoding()
    }

    /// How the file is read; `None` before the sample is complete.
    pub(crate) const fn dialect(&self) -> Option<Dialect> {
        self.cells.dialect
    }

    pub(crate) const fn problems(&self) -> Option<&Problems> {
        self.reader.problems()
    }

    pub(crate) fn columns(&self) -> &[Column] {
        &self.cells.columns
    }

    /// Whether any cell has each [`EntryFormat`], one bit each.
    pub(crate) const fn used_formats(&self) -> u32 {
        self.cells.used_formats
    }

    pub(crate) fn first_rows(&self) -> &[Vec<String>] {
        &self.cells.first_rows
    }

    /// Gives the cells to `sheet`, a sheet of `store` that holds nothing yet,
    /// and enters the formulas. `styles` has the store's style of each
    /// [`EntryFormat`].
    pub(crate) fn attach(
        self,
        store: &mut CellStore,
        sheet: SheetHandle,
        styles: &[u32],
    ) -> Result<(), LoadRefusal> {
        let CellSink { load, formulas, .. } = self.cells;
        load.attach(store, sheet, styles)?;
        for formula in formulas {
            store.enter_file_formula(sheet, formula);
        }
        Ok(())
    }
}

/// A field that Excel enters as a formula, at its cell.
pub(crate) struct FileFormula {
    row: usize,
    column: usize,
    /// The field after `=`.
    source: String,
}

impl CellStore {
    /// Replaces a loaded text with its formula, unless it is no valid one.
    fn enter_file_formula(&mut self, sheet: SheetHandle, formula: FileFormula) {
        if check_formula_syntax(&formula.source).is_none() {
            self.set_formula(sheet.raw(), formula.row, formula.column, &formula.source, 0);
        }
    }
}

struct CellSink {
    load: SheetLoad,
    block: RowBlock,
    columns: Vec<Column>,
    formulas: Vec<FileFormula>,
    first_rows: Vec<Vec<String>>,
    dialect: Option<Dialect>,
    /// The sample or a field so far is a value without quotes.
    has_unquoted: bool,
    /// One bit for each [`EntryFormat`].
    used_formats: u32,
    /// The field that comes next.
    place: Place,
    /// Columns of the sheet so far in this record.
    cells_in_row: usize,
    options: ImportOptions,
}

impl CellSink {
    fn new(options: ImportOptions) -> Self {
        Self {
            load: SheetLoad::new(options.cells_max),
            block: RowBlock::default(),
            columns: Vec::new(),
            formulas: Vec::new(),
            first_rows: Vec::new(),
            dialect: None,
            has_unquoted: false,
            used_formats: 0,
            place: Place::default(),
            cells_in_row: 0,
            options,
        }
    }

    fn flush(&mut self) -> Result<(), LoadRefusal> {
        self.load.append(std::mem::take(&mut self.block))
    }

    fn column(&mut self, index: usize) -> &mut Column {
        while self.columns.len() <= index {
            let request = self.options.columns.get(self.columns.len());
            let column = Column::new(request.copied().unwrap_or(ColumnRequest::Unset));
            self.columns.push(column);
        }
        &mut self.columns[index]
    }

    fn value(&self, field: Field<'_>, is_text: bool) -> FieldValue {
        let column = &self.columns[self.place.column];
        let options = &self.options;
        match column.request {
            ColumnRequest::Typed(column_type) => {
                convert_typed(field.text, column_type, &options.conventions)
                    .unwrap_or(FieldValue::Text)
            }
            ColumnRequest::Skip => FieldValue::Text,
            ColumnRequest::Unset if is_text || column.holds_identifiers => FieldValue::Text,
            ColumnRequest::Unset => convert(field.text, options.convert, &options.conventions),
        }
    }

    /// Whether the quotes of `field` make it a text.
    fn is_marked_text(&self, field: Field<'_>) -> bool {
        field.is_quoted
            && match self.options.quoted_fields {
                QuotedFields::Text => true,
                QuotedFields::Convert => false,
                QuotedFields::TextWhereNeedless => {
                    self.has_unquoted && !self.needs_quotes(field.text)
                }
            }
    }

    fn needs_quotes(&self, text: &str) -> bool {
        let delimiter = self.dialect.map(|dialect| dialect.delimiter);
        text.bytes()
            .any(|byte| Some(byte) == delimiter || matches!(byte, b'"' | b'\r' | b'\n'))
    }

    fn cell(&mut self, value: FieldValue, text: &str) -> StyledCell {
        let plain = |kind, payload| StyledCell {
            kind,
            payload,
            style: 0,
        };
        match value {
            FieldValue::Text => plain(KIND_STRING, self.load.text(text)),
            FieldValue::Entry(entry) => {
                let style = entry.format as u32;
                self.used_formats |= 1 << style;
                StyledCell {
                    kind: KIND_NUMBER,
                    payload: encode_num(entry.number),
                    style,
                }
            }
            FieldValue::Boolean(value) => plain(KIND_BOOL, encode_num(f64::from(value))),
            FieldValue::Error(error) => plain(KIND_ERROR, error.slot() as u64),
            FieldValue::Formula => {
                self.formulas.push(FileFormula {
                    row: self.place.row,
                    column: self.cells_in_row,
                    source: text.strip_prefix(['=', '@']).unwrap_or(text).to_owned(),
                });
                plain(KIND_STRING, self.load.text(text))
            }
        }
    }

    fn keep_first_row(&mut self, text: &str) {
        if self.place.row >= self.options.first_rows_max {
            return;
        }
        while self.first_rows.len() <= self.place.row {
            self.first_rows.push(Vec::new());
        }
        self.first_rows[self.place.row].push(text.to_owned());
    }
}

impl RecordSink for CellSink {
    type Refusal = LoadRefusal;

    fn field(&mut self, field: Field<'_>) -> Result<(), LoadRefusal> {
        self.keep_first_row(field.text);
        self.has_unquoted |= !field.is_quoted && !field.text.is_empty();
        let place = self.place;
        if self.column(place.column).request != ColumnRequest::Skip {
            let is_text = self.is_marked_text(field);
            let cell = if field.text.is_empty() && !is_text {
                StyledCell::EMPTY
            } else {
                let value = self.value(field, is_text);
                self.columns[place.column].note(value, place);
                self.cell(value, field.text)
            };
            self.block.push_cell(cell);
            self.cells_in_row += 1;
        }
        self.place.column += 1;
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), LoadRefusal> {
        self.block.end_row();
        self.place = Place {
            row: self.place.row + 1,
            column: 0,
        };
        self.cells_in_row = 0;
        if self.block.is_full() {
            self.flush()?;
        }
        Ok(())
    }
}

impl FileSink for CellSink {
    fn start(&mut self, sample: &Sample<'_>) -> Result<(), LoadRefusal> {
        self.dialect = Some(sample.dialect);
        let mut survey = Survey {
            conventions: &self.options.conventions,
            unquoted_identifiers: Vec::new(),
            quoted_identifiers: Vec::new(),
            has_unquoted: false,
            column: 0,
        };
        // A sample that passes a limit stops the read itself, with the place.
        let _past_a_limit = sample.read(self.options.read.limits, &mut survey);
        let Survey {
            mut unquoted_identifiers,
            quoted_identifiers,
            has_unquoted,
            ..
        } = survey;
        self.has_unquoted = has_unquoted;
        // Identifiers never need quotes, so quotes make them text.
        let quotes_convert = match self.options.quoted_fields {
            QuotedFields::Text => false,
            QuotedFields::Convert => true,
            QuotedFields::TextWhereNeedless => !has_unquoted,
        };
        if quotes_convert {
            unquoted_identifiers.extend(quoted_identifiers);
        }
        if self.options.convert == Convert::Safe {
            for index in unquoted_identifiers {
                self.column(index).holds_identifiers = true;
            }
        }
        Ok(())
    }
}

/// What the sample says about the whole file.
struct Survey<'a> {
    conventions: &'a Conventions,
    /// The columns with an identifier.
    unquoted_identifiers: Vec<usize>,
    quoted_identifiers: Vec<usize>,
    has_unquoted: bool,
    column: usize,
}

impl RecordSink for Survey<'_> {
    type Refusal = LoadRefusal;

    fn field(&mut self, field: Field<'_>) -> Result<(), LoadRefusal> {
        self.has_unquoted |= !field.is_quoted && !field.text.is_empty();
        let columns = if field.is_quoted {
            &mut self.quoted_identifiers
        } else {
            &mut self.unquoted_identifiers
        };
        if is_identifier(field.text, self.conventions) && !columns.contains(&self.column) {
            columns.push(self.column);
        }
        self.column += 1;
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), LoadRefusal> {
        self.column = 0;
        Ok(())
    }
}

/// One bit per format needs no more formats than bits.
const _: () = assert!(EntryFormat::ALL.len() <= 32);
