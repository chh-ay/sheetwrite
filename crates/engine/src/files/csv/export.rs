use sheetwrite_delimited::{Occurrences, Place, Quotes, WriteOptions, Writer};

use super::field::{convert, Convert, FieldValue};
use super::number_text::push_number;
use crate::calculate::boolean_text;
use crate::calculate::text_entry::Conventions;
use crate::convert::usize_from_u32;
use crate::find_and_sort::find::formats::FindFormats;
use crate::find_and_sort::find::formats::FormatTable;
use crate::find_and_sort::find::formats::FormattedText;
use crate::number_text::number_format::format_text;
use crate::sheet::cells::payload_num;
use crate::sheet::cells::payload_str_id;
use crate::sheet::sheet_handle::SheetHandle;
use crate::sheet::SheetData;
use crate::store::CellStore;
use crate::value::types::FormulaError;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_FORMULA;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;
use sheetwrite_base::format_code::NumberForm;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// Reads back as the same value; text that would not gets quotes.
    Values,

    /// As Excel writes it.
    DisplayText,

    /// Values where a cell has no formula.
    FormulaText,
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub write: WriteOptions,
    pub content: Content,

    /// Puts `'` before text that a spreadsheet may run as a formula.
    pub prefix_formula_like_text: bool,
    pub columns: Vec<u32>,
}

/// Rows and columns up to the last cell with a value.
pub fn used_size(
    store: &CellStore,
    sheet: SheetHandle,
    columns: &[u32],
    rows: Option<&[u32]>,
) -> (usize, usize) {
    let Some(data) = store.sheets.get(sheet.index()) else {
        return (0, 0);
    };

    let cells = &data.cells;
    let is_filled = |column: usize| {
        cells
            .filled_rows(column, 0..cells.row_count())
            .next()
            .is_some()
    };
    let filled = columns
        .iter()
        .map(|&column| usize_from_u32(column))
        .enumerate()
        .filter(|&(_, column)| is_filled(column));

    let Some(order) = rows else {
        return filled.fold((0, 0), |(used_rows, _), (index, column)| {
            let last_row = cells
                .filled_rows(column, used_rows..cells.row_count())
                .last();
            (last_row.map_or(used_rows, |row| row + 1), index + 1)
        });
    };

    filled.fold((0, 0), |(used_rows, used_columns), (index, column)| {
        let has_value = |&row: &u32| cells.holds_value(usize_from_u32(row), column);
        let last_row = order[used_rows..].iter().rposition(has_value);
        // The view can hide every value of a column.
        let is_shown = last_row.is_some() || order[..used_rows].iter().any(has_value);
        (
            last_row.map_or(used_rows, |last| used_rows + last + 1),
            if is_shown { index + 1 } else { used_columns },
        )
    })
}

pub struct Export {
    writer: Writer,
    options: ExportOptions,
    formats: FindFormats,
    forms: Vec<NumberForm>,
    conventions: Conventions,

    /// Places in the file of text that starts like a formula or was prefixed.
    formula_like: Occurrences,
    place: Place,
    text: String,
}

impl std::fmt::Debug for Export {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Export").finish_non_exhaustive()
    }
}

impl Export {
    /// `None` when the format table isn't whole.
    #[must_use]
    pub fn new(sheet: SheetHandle, options: ExportOptions, table: FormatTable) -> Option<Self> {
        let formats = FindFormats::new(sheet, table)?;
        let forms = formats
            .codes()
            .iter()
            .map(|code| NumberForm::of_code(code))
            .collect();

        Some(Self {
            writer: Writer::new(options.write),
            options,
            formats,
            forms,
            conventions: Conventions::us(),
            formula_like: Occurrences::default(),
            place: Place::default(),
            text: String::new(),
        })
    }

    pub fn names(&mut self, names: &[String]) {
        for name in names {
            self.push_text(name);
        }

        self.end_record();
    }

    pub fn rows(&mut self, store: &CellStore, sheet: SheetHandle, rows: &[u32]) {
        let Some(data) = store.sheets.get(sheet.index()) else {
            return;
        };

        for &row in rows {
            for index in 0..self.options.columns.len() {
                self.push_cell(store, (sheet, data), (row, self.options.columns[index]));
            }

            self.end_record();
        }
    }

    #[must_use]
    pub const fn pending_bytes(&self) -> usize {
        self.writer.pending_bytes()
    }

    pub fn take(&mut self) -> Vec<u8> {
        self.writer.take()
    }

    #[must_use]
    pub const fn formula_like(&self) -> &Occurrences {
        &self.formula_like
    }

    #[must_use]
    pub const fn missing_characters(&self) -> &Occurrences {
        self.writer.missing_characters()
    }

    fn end_record(&mut self) {
        self.writer.end_record();
        self.place = Place {
            row: self.place.row + 1,
            column: 0,
        };
    }

    fn push_cell(
        &mut self,
        store: &CellStore,
        (sheet, data): (SheetHandle, &SheetData),
        (row, column): (u32, u32),
    ) {
        let (at_row, at_column) = (usize_from_u32(row), usize_from_u32(column));
        if !data.cells.contains_cell(at_row, at_column) {
            self.push_blank();
            return;
        }

        if self.options.content == Content::FormulaText
            && data.cells.kind_at(data.cells.index(at_row, at_column)) == KIND_FORMULA
        {
            if let Some(source) = store.formula_source(sheet.raw(), at_row, at_column) {
                self.writer.field(&source, Quotes::WhereNeeded);
                self.place.column += 1;
                return;
            }
        }

        let (kind, payload) = data.resolved_cell(at_row, at_column, &store.formula_slots);
        match kind {
            KIND_NUMBER => {
                let style = data.cells.style_at(data.cells.index(at_row, at_column));
                self.push_number(payload_num(payload), style, at_column);
            }
            KIND_STRING => {
                // Text that the pool doesn't have shows as empty.
                let text = store
                    .strings
                    .get(payload_str_id(payload))
                    .unwrap_or_default();
                let style = data.cells.style_at(data.cells.index(at_row, at_column));
                match self.code(style, at_column) {
                    Some(code) if self.options.content == Content::DisplayText => {
                        self.push_text(&format_text(text, code));
                    }
                    _ => self.push_text(text),
                }
            }
            KIND_BOOL => self.push_plain(boolean_text(payload_num(payload) != 0.0)),
            KIND_ERROR => {
                self.push_plain(FormulaError::from_calculated_or_value_error(payload).shown_text())
            }
            _ => self.push_blank(),
        }
    }

    /// `None` for General. Any other place is in the table: `FindFormats::new` refuses the rest.
    fn code_place(&self, style: u32, column: usize) -> Option<usize> {
        let index = self.formats.code_index(style, column)?;
        index.checked_sub(1).map(usize_from_u32)
    }

    fn code(&self, style: u32, column: usize) -> Option<&str> {
        let place = self.code_place(style, column)?;
        Some(&self.formats.codes()[place])
    }

    fn push_blank(&mut self) {
        self.writer.blank();
        self.place.column += 1;
    }

    fn push_plain(&mut self, text: &str) {
        self.writer.field(text, Quotes::WhereNeeded);
        self.place.column += 1;
    }

    fn push_number(&mut self, number: f64, style: u32, column: usize) {
        if self.options.content == Content::DisplayText {
            // A date that Excel can't show is only `#`; the number says more.
            if let Some(FormattedText::Shown(text)) = self.formats.text(number, style, column) {
                self.push_plain(&text);
                return;
            }
        }

        let form = self
            .code_place(style, column)
            .map_or(NumberForm::Decimal, |place| self.forms[place]);
        self.text.clear();
        push_number(&mut self.text, number, form);
        self.writer.field(&self.text, Quotes::WhereNeeded);
        self.place.column += 1;
    }

    fn push_text(&mut self, text: &str) {
        let is_prefixed =
            self.options.prefix_formula_like_text && text.starts_with(PREFIXED_STARTS);
        if is_prefixed || text.starts_with(FORMULA_STARTS) {
            self.formula_like.add(self.place);
        }

        self.place.column += 1;
        if is_prefixed {
            // Text after `'` never reads as anything else.
            self.text.clear();
            self.text.push('\'');
            self.text.push_str(text);
            self.writer.field(&self.text, Quotes::WhereNeeded);
        } else {
            self.writer.field(text, self.quotes_for(text));
        }
    }

    fn quotes_for(&self, text: &str) -> Quotes {
        let reads_as_text = !text.is_empty()
            && convert(text, Convert::LikeExcel, &self.conventions) == FieldValue::Text;
        if reads_as_text || self.options.content == Content::DisplayText {
            Quotes::WhereNeeded
        } else {
            Quotes::Always
        }
    }
}

const FORMULA_STARTS: [char; 4] = ['=', '+', '-', '@'];

/// <https://owasp.org/www-community/attacks/CSV_Injection>
const PREFIXED_STARTS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];
