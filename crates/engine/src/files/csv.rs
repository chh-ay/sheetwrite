//! CSV and TSV files, read into a new sheet and written from one. The
//! JavaScript side passes a file's bytes in chunks of its own size, so it
//! can pause, report progress and stop between them.

use sheetwrite_delimited::{
    ByteOrderMark, DelimiterSource, Encoding, EncodingSource, Limit, Limits, LineEnd, Occurrences,
    ProblemKind, QuotedBreak, ReadError, ReadOptions, SeparatorLine, WriteOptions,
};

use wasm_bindgen::prelude::*;

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::text_entry::{Conventions, DateOrder, EntryFormat};
use crate::query::find::formats::{FindFormats, FormatTable};
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::LoadRefusal;
use crate::store::CellStore;

use column::ColumnRequest;
use export::{Content, Export, ExportOptions};
use field::{ColumnType, Convert};
use import::{Import, ImportError, ImportOptions, LoadedFile, QuotedFields};

mod column;
mod export;
mod field;
mod import;
mod number_text;
#[cfg(test)]
mod round_trip_tests;

/// The numbers both sides use for an encoding, by position.
const ENCODINGS: [Encoding; 4] = [
    Encoding::Utf8,
    Encoding::Utf16LittleEndian,
    Encoding::Utf16BigEndian,
    Encoding::Windows1252,
];

fn encoding_number(encoding: Encoding) -> u32 {
    let place = ENCODINGS.iter().position(|&known| known == encoding);
    u32_from_usize(place.unwrap_or_default())
}

const fn delimiter_source_number(source: DelimiterSource) -> u32 {
    match source {
        DelimiterSource::Given => 0,
        DelimiterSource::SeparatorLine => 1,
        DelimiterSource::RowsAgree => 2,
        DelimiterSource::Guessed => 3,
        DelimiterSource::NoneFound => 4,
    }
}

const fn encoding_source_number(source: EncodingSource) -> u32 {
    match source {
        EncodingSource::Given => 0,
        EncodingSource::ByteOrderMark => 1,
        EncodingSource::Content => 2,
        EncodingSource::Guessed => 3,
    }
}

const fn column_type_number(column_type: ColumnType) -> u32 {
    match column_type {
        ColumnType::Text => 1,
        ColumnType::Number => 2,
        ColumnType::Date => 3,
        ColumnType::Boolean => 4,
    }
}

const fn column_request(number: u8) -> ColumnRequest {
    match number {
        1 => ColumnRequest::Typed(ColumnType::Text),
        2 => ColumnRequest::Typed(ColumnType::Number),
        3 => ColumnRequest::Typed(ColumnType::Date),
        4 => ColumnRequest::Typed(ColumnType::Boolean),
        5 => ColumnRequest::Skip,
        _ => ColumnRequest::Unset,
    }
}

/// `limit row column`, as JavaScript splits it.
fn failure_text(error: ImportError) -> String {
    match error {
        ReadError::TooLarge { limit, place } => {
            let name = match limit {
                Limit::Rows => "rows",
                Limit::Columns => "columns",
                Limit::FieldBytes { is_quoted: false } => "field",
                Limit::FieldBytes { is_quoted: true } => "quote",
            };

            format!("{name} {} {}", place.row, place.column)
        }
        ReadError::Refused(refusal) => refusal_text(refusal),
    }
}

fn refusal_text(refusal: LoadRefusal) -> String {
    match refusal {
        LoadRefusal::TooManyCells => "cells 0 0",
        LoadRefusal::OutOfMemory => "memory 0 0",
    }
    .to_owned()
}

/// Appends `[count, places, row, column, …]`.
fn push_occurrences(numbers: &mut Vec<u32>, found: &Occurrences) {
    numbers.push(u32_from_usize(found.count));
    numbers.push(u32_from_usize(found.places.len()));
    for place in &found.places {
        numbers.extend([place.row, place.column].map(u32_from_usize));
    }
}

/// A CSV file whose end has not come. It holds the cells itself, so `free`
/// leaves no trace.
#[wasm_bindgen]
pub struct CsvImport {
    import: Import,
    conventions: Conventions,
}

impl std::fmt::Debug for CsvImport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CsvImport").finish_non_exhaustive()
    }
}

#[wasm_bindgen]
impl CsvImport {
    /// `delimiter` is an ASCII code, 0 to find it; `encoding` counts from 1
    /// (UTF-8, UTF-16 LE, UTF-16 BE, Windows-1252), 0 to find it. `convert`
    /// is 0 to keep identifiers, 1 to read like Excel, 2 for text only.
    /// `quoted` is 0 for text where the quotes are needless, 1 to keep text,
    /// 2 to infer.
    /// `date_order` is 0 for month, day, year, 1 for day, month, year, 2 for
    /// year, month, day; `signs` holds the decimal, group and date
    /// separators. `columns` has a number per column of the file: 0 for no
    /// type, 1 text, 2 number, 3 date, 4 boolean, 5 to leave it out.
    /// `limits` holds the most rows, columns, bytes of a field and cells.
    #[wasm_bindgen(constructor)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the settings as plain arguments, without building an object for one call per file"
    )]
    #[must_use]
    pub fn new(
        delimiter: u8,
        encoding: u8,
        convert: u8,
        quoted: u8,
        signs: &str,
        date_order: u8,
        short_date: String,
        columns: &[u8],
        first_rows: usize,
        limits: &[u32],
    ) -> Self {
        let mut separators = signs.chars();
        let conventions = Conventions {
            decimal: separators.next().unwrap_or('.'),
            group: separators.next().unwrap_or(','),
            date_separator: separators.next().unwrap_or('/'),
            date_order: match date_order {
                1 => DateOrder::DayMonthYear,
                2 => DateOrder::YearMonthDay,
                _ => DateOrder::MonthDayYear,
            },
            short_date,
        };

        let limit = |at: usize| limits.get(at).map_or(0, |&most| usize_from_u32(most));
        let encoding_place = usize::from(encoding).checked_sub(1);
        let read = ReadOptions {
            encoding: encoding_place.and_then(|place| ENCODINGS.get(place).copied()),
            delimiter: Some(delimiter).filter(|&code| code != 0),
            separator_line: SeparatorLine::Instruction,
            quoted_break: QuotedBreak::Text,
            limits: Limits {
                rows_max: limit(0),
                columns_max: limit(1),
                field_bytes_max: limit(2),
            },
        };

        let import = Import::new(ImportOptions {
            read,
            convert: match convert {
                1 => Convert::LikeExcel,
                2 => Convert::TextOnly,
                _ => Convert::KeepIdentifiers,
            },
            conventions: conventions.clone(),
            columns: columns.iter().copied().map(column_request).collect(),
            quoted_fields: match quoted {
                1 => QuotedFields::KeepText,
                2 => QuotedFields::Infer,
                _ => QuotedFields::KeepTextWhereNeedless,
            },
            first_rows_max: first_rows,
            cells_max: limit(3),
        });

        Self {
            import,
            conventions,
        }
    }

    /// Reads the file's next bytes. Throws `limit row column` when the file
    /// can't be read further: `rows`, `columns`, `field` (too long), `quote`
    /// (too long and its quote still open), `cells` or `memory`.
    #[wasm_bindgen(js_name = push)]
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.import.push(bytes).map_err(failure_text)
    }

    /// 0 until enough of the file is read to know how.
    #[wasm_bindgen(js_name = rowsRead)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn rows_read(&self) -> usize {
        self.import.rows_read()
    }

    /// The file's end. Throws as `push`.
    #[wasm_bindgen(js_name = finish)]
    pub fn finish(self) -> Result<CsvSheet, String> {
        let file = self.import.finish().map_err(failure_text)?;
        Ok(CsvSheet {
            file,
            conventions: self.conventions,
        })
    }

    /// Ends the read here for a preview, without the row that is cut.
    #[wasm_bindgen(js_name = stop)]
    pub fn stop(self) -> Result<CsvSheet, String> {
        let file = self.import.stop().map_err(refusal_text)?;
        Ok(CsvSheet {
            file,
            conventions: self.conventions,
        })
    }
}

/// The cells of a CSV file and what they were read from.
#[wasm_bindgen]
pub struct CsvSheet {
    file: LoadedFile,
    conventions: Conventions,
}

impl std::fmt::Debug for CsvSheet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CsvSheet").finish_non_exhaustive()
    }
}

#[wasm_bindgen]
impl CsvSheet {
    /// `[delimiter, source, encoding, source]`. A delimiter is given, named
    /// by a `sep=` line, agreed by the rows, guessed or not found; an encoding is
    /// given, named by its mark, by the content, or guessed. Both count from 0.
    #[wasm_bindgen(js_name = found)]
    #[must_use]
    pub fn found(&self) -> Vec<u32> {
        let (encoding, encoding_source) = self.file.encoding();
        let (delimiter, delimiter_source) = self
            .file
            .dialect()
            .map_or((0, DelimiterSource::NoneFound), |dialect| {
                (dialect.delimiter, dialect.delimiter_source)
            });
        vec![
            u32::from(delimiter),
            delimiter_source_number(delimiter_source),
            encoding_number(encoding),
            encoding_source_number(encoding_source),
        ]
    }

    /// `[rows, columns]` of the sheet.
    #[wasm_bindgen(js_name = size)]
    #[must_use]
    pub fn size(&self) -> Vec<u32> {
        let (rows, columns) = self.file.size();
        vec![u32_from_usize(rows), u32_from_usize(columns)]
    }

    /// Per column of the file: whether it is left out, its type's number (0
    /// for a column of blanks), its number format's place in `formats`, then
    /// the cells of another kind as `[count, places, row, column, …]`.
    #[wasm_bindgen(js_name = columns)]
    #[must_use]
    pub fn columns(&self) -> Vec<u32> {
        let mut numbers = Vec::new();
        for column in self.file.columns() {
            let summary = column.summary();
            numbers.push(u32::from(column.request == ColumnRequest::Skip));
            numbers.push(summary.column_type.map_or(0, column_type_number));
            numbers.push(summary.format.index());
            push_occurrences(&mut numbers, &summary.others);
        }

        numbers
    }

    /// Invalid characters, text after a closing quote, a quote never closed,
    /// rows of another length and texts longer than Excel's cells, each as
    /// `[count, places, row, column, …]`.
    #[wasm_bindgen(js_name = problems)]
    #[must_use]
    pub fn problems(&self) -> Vec<u32> {
        let mut numbers = Vec::new();
        let none = Occurrences::default();
        for kind in ProblemKind::ALL {
            let found = self.file.problems().map_or(&none, |all| all.of(kind));
            push_occurrences(&mut numbers, found);
        }

        push_occurrences(&mut numbers, self.file.long_texts());
        numbers
    }

    /// The fields of each of the first rows, for a preview: row lengths, in
    /// the order of `firstTexts`.
    #[wasm_bindgen(js_name = firstRowLengths)]
    #[must_use]
    pub fn first_row_lengths(&self) -> Vec<u32> {
        let rows = self.file.first_rows();
        rows.iter().map(|row| u32_from_usize(row.len())).collect()
    }

    /// The fields of the first rows as written, one row after the other.
    #[wasm_bindgen(js_name = firstTexts)]
    #[must_use]
    pub fn first_texts(&self) -> Vec<String> {
        self.file.first_rows().concat()
    }

    /// The number format codes a cell can get, General first and empty.
    #[wasm_bindgen(js_name = formats)]
    #[must_use]
    pub fn formats(&self) -> Vec<String> {
        EntryFormat::ALL
            .into_iter()
            .map(|format| format.code(&self.conventions).into_owned())
            .collect()
    }

    /// Whether any cell has the format at each place of `formats`, one bit
    /// each.
    #[wasm_bindgen(js_name = usedFormats)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn used_formats(&self) -> u32 {
        self.file.used_formats()
    }

    /// Gives the cells to `sheet` of `store`, which holds nothing yet and is
    /// at least as large as `size`. `styles` has the style of each of
    /// `formats`.
    #[wasm_bindgen(js_name = attach)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: the copy of the array is Rust's"
    )]
    pub fn attach(self, store: &mut CellStore, sheet: u32, styles: Vec<u32>) {
        self.file
            .attach(store, SheetHandle::from_raw(sheet), &styles);
    }
}

/// `[rows, columns]` up to the last cell with a value, of `columns` of
/// `sheet` in the order of `rows`, or of every row without it.
#[expect(
    clippy::needless_pass_by_value,
    reason = "a WebAssembly export: the copy of the array is Rust's"
)]
#[wasm_bindgen(js_name = csvUsedSize)]
#[must_use]
pub fn csv_used_size(
    store: &CellStore,
    sheet: u32,
    columns: &[u32],
    rows: Option<Vec<u32>>,
) -> Vec<u32> {
    let handle = SheetHandle::from_raw(sheet);
    let (used_rows, used_columns) = export::used_size(store, handle, columns, rows.as_deref());
    vec![u32_from_usize(used_rows), u32_from_usize(used_columns)]
}

/// Rows of a sheet on their way into a file.
#[wasm_bindgen]
pub struct CsvExport {
    export: Export,
}

impl std::fmt::Debug for CsvExport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CsvExport").finish_non_exhaustive()
    }
}

#[wasm_bindgen]
impl CsvExport {
    /// `encoding` counts from 0. `values` is 0 for exact values, 1 for the
    /// text the cells show, 2 for formulas. `columns` are the sheet's
    /// columns to write. The format table is the one of
    /// `CellStore.findTextsFormats`; `undefined` when it is malformed.
    #[wasm_bindgen(js_name = create)]
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "a WebAssembly export: JavaScript passes the settings as plain arguments, without building an object for one call per file"
    )]
    pub fn create(
        store: &CellStore,
        sheet: u32,
        delimiter: u8,
        encoding: usize,
        has_line_feed_only: bool,
        has_mark: bool,
        content: u8,
        prefix_formula_like_text: bool,
        columns: Vec<u32>,
        locales: Vec<String>,
        codes: Vec<String>,
        style_codes: Vec<u32>,
        column_codes: Vec<u32>,
        column_tags: Vec<u32>,
    ) -> Option<Self> {
        let table = FormatTable {
            locales,
            codes,
            style_codes,
            column_codes,
            column_tags,
            formulas: false,
        };

        let formats = FindFormats::new(store, SheetHandle::from_raw(sheet), table)?;
        let options = ExportOptions {
            write: WriteOptions {
                delimiter,
                line_end: if has_line_feed_only {
                    LineEnd::LineFeed
                } else {
                    LineEnd::CarriageReturnLineFeed
                },
                encoding: ENCODINGS.get(encoding).copied()?,
                mark: if has_mark {
                    ByteOrderMark::Written
                } else {
                    ByteOrderMark::Omitted
                },
            },
            content: match content {
                1 => Content::DisplayText,
                2 => Content::FormulaText,
                _ => Content::Values,
            },
            prefix_formula_like_text,
            columns,
        };

        Some(Self {
            export: Export::new(options, formats),
        })
    }

    /// Writes a row of texts, such as the columns' names.
    #[wasm_bindgen(js_name = names)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: the copy of the array is Rust's"
    )]
    pub fn names(&mut self, names: Vec<String>) {
        self.export.names(&names);
    }

    /// Writes `rows` of `sheet`, in the order given. Returns the bytes of
    /// text written and not taken.
    #[wasm_bindgen(js_name = rows)]
    pub fn rows(&mut self, store: &CellStore, sheet: u32, rows: &[u32]) -> usize {
        self.export.rows(store, SheetHandle::from_raw(sheet), rows);
        self.export.pending_bytes()
    }

    /// The file's bytes since the last call.
    #[wasm_bindgen(js_name = take)]
    pub fn take(&mut self) -> Vec<u8> {
        self.export.take()
    }

    /// The cells whose text starts like a formula, then those with a
    /// character that the encoding lacks, each as
    /// `[count, places, row, column, …]` by their place in the file.
    #[wasm_bindgen(js_name = problems)]
    #[must_use]
    pub fn problems(&self) -> Vec<u32> {
        let mut numbers = Vec::new();
        push_occurrences(&mut numbers, self.export.formula_like());
        push_occurrences(&mut numbers, self.export.missing_characters());
        numbers
    }
}
