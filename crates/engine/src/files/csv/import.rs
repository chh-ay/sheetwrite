use sheetwrite_delimited::{
    Dialect, Encoding, EncodingSource, Field, FileSink, Limit, Occurrences, Place, Problems,
    ReadError, ReadOptions, Reader, RecordSink, Sample,
};

use sheetwrite_document::cells::CellText;
use sheetwrite_document::record::is_within;

use super::column::{Column, ColumnRequest};
use super::field::{convert, convert_typed, is_identifier, Convert, FieldValue};
use crate::calculate::text_entry::Conventions;
use crate::calculate::text_entry::EntryFormat;
use crate::formula_help::check_formula_syntax;
use crate::host::clock::ChosenClock;
use crate::sheet::cells::encode_num;
use crate::sheet::cells::StyledCell;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadRefusal, RowBlock, SheetLoad};
use crate::store::CellStore;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotedFields {
    /// Also `""`, an empty text.
    KeepText,

    /// As in Excel, which ignores them.
    Infer,

    /// Text if its characters need no quotes: `"00123"` is marked as text,
    /// `"1,234.50"` has quotes for its comma. A file whose sample quotes every
    /// value is read as with [`Self::Infer`].
    KeepTextWhereNeedless,
}

/// Excel quotes a comma between tabs too.
fn needs_quotes(text: &str, delimiter: u8) -> bool {
    text.bytes()
        .any(|byte| byte == delimiter || matches!(byte, b',' | b'"' | b'\r' | b'\n'))
}

#[derive(Clone, Debug)]
pub struct ImportOptions {
    pub read: ReadOptions,
    pub convert: Convert,
    pub conventions: Conventions,

    /// By the file's columns; the rest are [`ColumnRequest::Unset`].
    pub columns: Vec<ColumnRequest>,
    pub quoted_fields: QuotedFields,
    pub first_rows_max: usize,
    pub cells_max: usize,

    /// Instead of an error, the read ends at the row limit.
    pub leaves_out_rows: bool,
}

pub type ImportError = ReadError<LoadRefusal>;

pub struct Import {
    reader: Reader,
    leaves_out_rows: bool,
    has_left_out_rows: bool,
    cells: CellSink,
}

impl std::fmt::Debug for Import {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Import").finish_non_exhaustive()
    }
}

impl Import {
    /// A date without a year gets this year, so the clock must be chosen by now.
    #[must_use]
    pub fn new(options: ImportOptions, _clock: ChosenClock) -> Self {
        Self {
            reader: Reader::new(options.read),
            leaves_out_rows: options.leaves_out_rows,
            has_left_out_rows: false,
            cells: CellSink::new(options),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), ImportError> {
        if self.has_left_out_rows {
            return Ok(());
        }

        let read = self.reader.push(bytes, &mut self.cells);
        self.end_at_row_limit(read)
    }

    /// The reader stops before the first field of the row past the limit, so
    /// the cells end with a whole row.
    const fn end_at_row_limit(&mut self, read: Result<(), ImportError>) -> Result<(), ImportError> {
        let is_past_rows = matches!(
            read,
            Err(ReadError::TooLarge {
                limit: Limit::Rows,
                ..
            })
        );

        if is_past_rows && self.leaves_out_rows {
            self.has_left_out_rows = true;
            return Ok(());
        }

        read
    }

    #[must_use]
    pub const fn has_left_out_rows(&self) -> bool {
        self.has_left_out_rows
    }

    #[must_use]
    pub const fn rows_read(&self) -> usize {
        self.reader.rows()
    }

    pub fn finish(mut self) -> Result<LoadedFile, ImportError> {
        if !self.has_left_out_rows {
            let read = self.reader.finish(&mut self.cells);
            self.end_at_row_limit(read)?;
        }

        self.stop().map_err(ReadError::Refused)
    }

    /// For a preview: leaves out the record that the last chunk cut.
    pub fn stop(mut self) -> Result<LoadedFile, LoadRefusal> {
        self.cells.flush()?;
        Ok(LoadedFile {
            reader: self.reader,
            cells: self.cells,
            has_left_out_rows: self.has_left_out_rows,
        })
    }
}

pub struct LoadedFile {
    reader: Reader,
    cells: CellSink,
    has_left_out_rows: bool,
}

impl std::fmt::Debug for LoadedFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("LoadedFile").finish_non_exhaustive()
    }
}

impl LoadedFile {
    #[must_use]
    pub const fn has_left_out_rows(&self) -> bool {
        self.has_left_out_rows
    }

    #[must_use]
    pub const fn size(&self) -> (usize, usize) {
        (self.cells.load.rows(), self.cells.load.columns())
    }

    #[must_use]
    pub const fn encoding(&self) -> (Encoding, EncodingSource) {
        self.reader.encoding()
    }

    /// `None` when a preview stopped within the sample.
    #[must_use]
    pub const fn dialect(&self) -> Option<Dialect> {
        self.cells.dialect
    }

    #[must_use]
    pub const fn problems(&self) -> Option<&Problems> {
        self.reader.problems()
    }

    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.cells.columns
    }

    #[must_use]
    pub const fn long_texts(&self) -> &Occurrences {
        &self.cells.long_texts
    }

    /// The first cell with a zero byte near the start of the file. Text has none, other files do.
    #[must_use]
    pub const fn zero_byte(&self) -> &Occurrences {
        &self.cells.zero_byte
    }

    #[must_use]
    pub const fn used_formats(&self) -> u32 {
        self.cells.used_formats
    }

    #[must_use]
    pub fn first_rows(&self) -> &[Vec<String>] {
        &self.cells.first_rows
    }

    /// `sheet` holds nothing yet and is at least as large as [`Self::size`];
    /// `styles` has the store's style of each [`EntryFormat`].
    pub fn attach(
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

pub(crate) struct FileFormula {
    row: usize,
    column: usize,

    /// Without the `=`.
    source: String,
}

impl CellStore {
    /// Text that is no valid formula stays.
    fn enter_file_formula(&mut self, sheet: SheetHandle, formula: FileFormula) {
        if check_formula_syntax(&formula.source).is_none() {
            self.set_formula(sheet.raw(), formula.row, formula.column, &formula.source, 0);
        }
    }
}

struct CellSink {
    load: SheetLoad<RowBlock>,
    block: RowBlock,
    columns: Vec<Column>,
    formulas: Vec<FileFormula>,

    /// Texts that Excel would split over several cells.
    long_texts: Occurrences,
    zero_byte: Occurrences,
    first_rows: Vec<Vec<String>>,
    dialect: Option<Dialect>,
    used_formats: u32,
    place: Place,

    /// Without the columns skipped.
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
            long_texts: Occurrences::default(),
            zero_byte: Occurrences::default(),
            first_rows: Vec::new(),
            dialect: None,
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

    fn is_marked_text(&self, field: Field<'_>) -> bool {
        field.is_quoted
            && match self.options.quoted_fields {
                QuotedFields::KeepText => true,
                QuotedFields::Infer => false,
                QuotedFields::KeepTextWhereNeedless => self
                    .dialect
                    .is_some_and(|dialect| !needs_quotes(field.text, dialect.delimiter)),
            }
    }

    fn cell(&mut self, field: Field<'_>) -> StyledCell {
        let is_text = self.is_marked_text(field);
        if field.text.is_empty() && !is_text {
            return StyledCell::EMPTY;
        }

        let value = self.value(field, is_text);
        self.columns[self.place.column].note(value, self.place);
        if !is_within(field.text, CellText::UNITS_MAX) {
            self.long_texts.add(self.place);
        }

        self.cell_of(value, field.text)
    }

    fn cell_of(&mut self, value: FieldValue, text: &str) -> StyledCell {
        let plain = |kind, payload| StyledCell {
            kind,
            payload,
            style: 0,
        };

        match value {
            FieldValue::Text => plain(KIND_STRING, self.load.text(text)),
            FieldValue::Entry(entry) => {
                let style = entry.format.index();
                self.used_formats |= 1 << style;
                StyledCell {
                    kind: KIND_NUMBER,
                    payload: encode_num(entry.number),
                    style,
                }
            }
            FieldValue::Boolean(is_true) => plain(KIND_BOOL, encode_num(f64::from(is_true))),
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

    /// The row being read when a preview shows it; an empty line is one too.
    fn first_row(&mut self) -> Option<&mut Vec<String>> {
        let row = self.place.row;
        if row >= self.options.first_rows_max {
            return None;
        }

        self.first_rows.resize_with(row + 1, Vec::new);
        self.first_rows.get_mut(row)
    }
}

impl RecordSink for CellSink {
    type Refusal = LoadRefusal;

    fn field(&mut self, field: Field<'_>) -> Result<(), LoadRefusal> {
        if let Some(row) = self.first_row() {
            row.push(field.text.to_owned());
        }

        if self.column(self.place.column).request != ColumnRequest::Skip {
            let cell = self.cell(field);
            self.block.push_cell(cell);
            self.cells_in_row += 1;
        }

        self.place.column += 1;
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), LoadRefusal> {
        self.first_row();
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
            delimiter: sample.dialect.delimiter,
            unquoted_identifiers: Vec::new(),
            quoted_identifiers: Vec::new(),
            first_row: Quoting::default(),
            rows_below: Quoting::default(),
            zero_byte: None,
            place: Place::default(),
        };

        // The read itself stops at a limit and names the place.
        _ = sample.read(self.options.read.limits, &mut survey);
        if self.options.quoted_fields == QuotedFields::KeepTextWhereNeedless
            && survey.quotes_every_value()
        {
            self.options.quoted_fields = QuotedFields::Infer;
        }

        let Survey {
            mut unquoted_identifiers,
            quoted_identifiers,
            zero_byte,
            ..
        } = survey;
        if let Some(place) = zero_byte {
            self.zero_byte.add(place);
        }
        // Identifiers never need quotes, so quotes mark them as text.
        if self.options.quoted_fields == QuotedFields::Infer {
            unquoted_identifiers.extend(quoted_identifiers);
        }

        if self.options.convert == Convert::KeepIdentifiers {
            for index in unquoted_identifiers {
                self.column(index).holds_identifiers = true;
            }
        }

        Ok(())
    }
}

#[derive(Default)]
struct Quoting {
    has_unquoted: bool,

    /// Text that no reader converts, in quotes that it does not need. The
    /// export never writes that, nor does a program that marks texts only.
    has_needless: bool,
}

struct Survey<'a> {
    conventions: &'a Conventions,
    delimiter: u8,
    unquoted_identifiers: Vec<usize>,
    quoted_identifiers: Vec<usize>,
    first_row: Quoting,
    rows_below: Quoting,
    zero_byte: Option<Place>,
    place: Place,
}

impl Survey<'_> {
    /// PostgreSQL leaves the names in the first row without quotes also when
    /// it quotes every value.
    const fn quotes_every_value(&self) -> bool {
        !self.rows_below.has_unquoted
            && (!self.first_row.has_unquoted || self.rows_below.has_needless)
    }

    fn note_quoting(&mut self, field: Field<'_>) {
        if field.text.is_empty() {
            return;
        }

        let quoting = if self.place.row == 0 {
            &mut self.first_row
        } else {
            &mut self.rows_below
        };

        quoting.has_unquoted |= !field.is_quoted;
        quoting.has_needless = quoting.has_needless
            || (field.is_quoted
                && !needs_quotes(field.text, self.delimiter)
                && convert(field.text, Convert::LikeExcel, self.conventions) == FieldValue::Text);
    }
}

impl RecordSink for Survey<'_> {
    type Refusal = LoadRefusal;

    fn field(&mut self, field: Field<'_>) -> Result<(), LoadRefusal> {
        self.note_quoting(field);
        if self.zero_byte.is_none() && field.text.contains('\0') {
            self.zero_byte = Some(self.place);
        }

        let columns = if field.is_quoted {
            &mut self.quoted_identifiers
        } else {
            &mut self.unquoted_identifiers
        };

        let column = self.place.column;
        if is_identifier(field.text, self.conventions) && !columns.contains(&column) {
            columns.push(column);
        }

        self.place.column += 1;
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), LoadRefusal> {
        self.place = Place {
            row: self.place.row + 1,
            column: 0,
        };

        Ok(())
    }
}

const _: () = assert!(
    EntryFormat::ALL.len() <= u32::BITS as usize,
    "`used_formats` has a bit for each format"
);
