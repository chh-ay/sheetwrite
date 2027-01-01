//! Table references, Excel's structured references: `Sales[Amount]`,
//! `[@Amount]`, `Sales[[#Headers],[Q1]:[Q4]]`.
//!
//! A person and an XLSX file spell them differently ([`TableSpelling`]). Both
//! spellings are read here into one [`WrittenTableRef`] and written from it.
//! The store binds that to a table as a [`StructuredRef`], which holds the
//! cells it covers. What each spelling takes and what Excel writes was
//! recorded in Excel 16.0.20625.

use super::*;
use crate::types::CellRange;

/// Which spelling of table references a formula text holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableSpelling {
    /// What a person types and Excel shows: `[@Amount]` reads the formula's
    /// own row, and `Sales` alone is the whole table. In a column name, `'`
    /// comes before each of `[`, `]`, `#`, `'` and `@`.
    Typed,
    /// What an XLSX file holds: `Sales[[#This Row],[Amount]]` and `Sales[]`.
    /// Every reference names its table, and `@` in a column name stands for
    /// itself.
    File,
}

/// The rows of a table that a reference covers, as its sections name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableRows {
    /// The data rows, with no section written: `Sales[Amount]`.
    Unwritten,
    Data,
    All,
    Headers,
    Totals,
    HeadersAndData,
    DataAndTotals,
    /// The row of the formula's cell.
    ThisRow,
}

impl TableRows {
    /// The rows one section keyword names, in any letter case.
    fn of_keyword(keyword: &str) -> Option<Self> {
        // No two keywords have the same length.
        let (name, rows) = match keyword.len() {
            4 => ("#All", Self::All),
            5 => ("#Data", Self::Data),
            7 => ("#Totals", Self::Totals),
            8 => ("#Headers", Self::Headers),
            9 => ("#This Row", Self::ThisRow),
            _ => return None,
        };

        name.eq_ignore_ascii_case(keyword).then_some(rows)
    }

    /// These rows together with another section written; `None` for a pair
    /// Excel refuses. A section may be written twice.
    const fn with(self, next: Self) -> Option<Self> {
        match (self, next) {
            (Self::Unwritten, section) => Some(section),
            (Self::All, Self::All) => Some(Self::All),
            (Self::Data, Self::Data) => Some(Self::Data),
            (Self::Headers, Self::Headers) => Some(Self::Headers),
            (Self::Totals, Self::Totals) => Some(Self::Totals),
            (Self::ThisRow, Self::ThisRow) => Some(Self::ThisRow),
            (Self::Headers | Self::HeadersAndData, Self::Data)
            | (Self::Data | Self::HeadersAndData, Self::Headers) => Some(Self::HeadersAndData),
            (Self::Data | Self::DataAndTotals, Self::Totals)
            | (Self::Totals | Self::DataAndTotals, Self::Data) => Some(Self::DataAndTotals),
            _ => None,
        }
    }

    /// The section keywords that name these rows, in Excel's order.
    const fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Unwritten => &[],
            Self::Data => &["#Data"],
            Self::All => &["#All"],
            Self::Headers => &["#Headers"],
            Self::Totals => &["#Totals"],
            Self::HeadersAndData => &["#Headers", "#Data"],
            Self::DataAndTotals => &["#Data", "#Totals"],
            Self::ThisRow => &["#This Row"],
        }
    }

    /// Whether the reference can cover more than one row.
    pub(crate) const fn spans_rows(self) -> bool {
        match self {
            Self::Unwritten
            | Self::Data
            | Self::All
            | Self::HeadersAndData
            | Self::DataAndTotals => true,
            Self::Headers | Self::Totals | Self::ThisRow => false,
        }
    }
}

/// The columns of a table that a reference covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableColumns<Name> {
    /// Every column, also the ones the table gains later: `Sales[#All]`.
    Whole,
    One(Name),
    /// The columns from one to another, in either order: `[[Q1]:[Q4]]`.
    Span(Name, Name),
}

impl<Name> TableColumns<Name> {
    /// These columns with each name replaced by what `change` makes of it;
    /// `None` when it makes nothing of one.
    pub(crate) fn try_map<Changed>(
        self,
        mut change: impl FnMut(Name) -> Option<Changed>,
    ) -> Option<TableColumns<Changed>> {
        Some(match self {
            Self::Whole => TableColumns::Whole,
            Self::One(name) => TableColumns::One(change(name)?),
            Self::Span(first, last) => TableColumns::Span(change(first)?, change(last)?),
        })
    }

    pub(crate) const fn as_ref(&self) -> TableColumns<&Name> {
        match self {
            Self::Whole => TableColumns::Whole,
            Self::One(name) => TableColumns::One(name),
            Self::Span(first, last) => TableColumns::Span(first, last),
        }
    }
}

type WrittenColumns<'a> = TableColumns<Cow<'a, str>>;

/// The part of a table reference between its brackets, those included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TableBrackets<'a> {
    pub(crate) rows: TableRows,
    pub(crate) columns: WrittenColumns<'a>,
}

/// A table reference as a formula writes it. `table` is `None` for a
/// reference to the table that holds the formula, such as `[@Amount]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WrittenTableRef<'a> {
    pub(crate) table: Option<Cow<'a, str>>,
    pub(crate) brackets: TableBrackets<'a>,
}

impl<'a> WrittenTableRef<'a> {
    /// `name` alone, which is the data of the whole table.
    pub(crate) const fn whole(name: Cow<'a, str>) -> Self {
        Self {
            table: Some(name),
            brackets: TableBrackets {
                rows: TableRows::Unwritten,
                columns: TableColumns::Whole,
            },
        }
    }

    pub(crate) fn into_owned(self) -> WrittenTableRef<'static> {
        let owned = |name: Cow<'a, str>| Cow::Owned(name.into_owned());
        WrittenTableRef {
            table: self.table.map(owned),
            brackets: TableBrackets {
                rows: self.brackets.rows,
                columns: match self.brackets.columns {
                    TableColumns::Whole => TableColumns::Whole,
                    TableColumns::One(name) => TableColumns::One(owned(name)),
                    TableColumns::Span(first, last) => {
                        TableColumns::Span(owned(first), owned(last))
                    }
                },
            },
        }
    }
}

impl TableRows {
    /// Whether the section reads the rows between header and totals.
    pub(crate) const fn has_data(self) -> bool {
        match self {
            Self::Unwritten
            | Self::Data
            | Self::All
            | Self::HeadersAndData
            | Self::DataAndTotals => true,
            Self::Headers | Self::Totals | Self::ThisRow => false,
        }
    }
}

/// The rows a bound reference covers, from the first on. None when the table
/// has no such rows: no totals row, or a formula beside no data row. `first` is
/// then where Excel would keep a blank row for data, or 0 if that row is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowSpan {
    pub(crate) first: u32,
    pub(crate) count: u32,
}

impl RowSpan {
    pub(crate) const NONE: Self = Self { first: 0, count: 0 };

    pub(crate) const fn blank_at(row: u32) -> Self {
        Self {
            first: row,
            count: 0,
        }
    }

    pub(crate) const fn through(first: u32, last: u32) -> Self {
        Self {
            first,
            count: last - first + 1,
        }
    }
}

/// How a bound reference is written, besides its rows: bit 0 with its table
/// name, bits 1 and 2 its columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TableRefForm(u8);

impl TableRefForm {
    const QUALIFIED: u8 = 1;
    const ONE_COLUMN: u8 = 1 << 1;
    const COLUMN_SPAN: u8 = 1 << 2;

    pub(crate) const fn of(written: &WrittenTableRef<'_>) -> Self {
        let columns = match written.brackets.columns {
            TableColumns::Whole => 0,
            TableColumns::One(_) => Self::ONE_COLUMN,
            TableColumns::Span(..) => Self::COLUMN_SPAN,
        };
        Self(
            columns
                | if written.table.is_some() {
                    Self::QUALIFIED
                } else {
                    0
                },
        )
    }

    pub(crate) const fn qualified(self) -> bool {
        self.0 & Self::QUALIFIED != 0
    }

    const fn whole_table(self) -> bool {
        self.0 & (Self::ONE_COLUMN | Self::COLUMN_SPAN) == 0
    }
}

/// A table reference bound to a table slot of the store. It holds the cells
/// it covers, so evaluation reads it like a range; the table's names live
/// once, in the slot, and an edit of the table refreshes the cells of only
/// the formulas that use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StructuredRef {
    pub(crate) sheet: SheetHandle,
    pub(crate) rows: RowSpan,
    /// The sheet's columns that the first and the last name stand for.
    pub(crate) col_start: u16,
    pub(crate) col_end: u16,
    pub(crate) table: u16,
    pub(crate) section: TableRows,
    pub(crate) form: TableRefForm,
}

impl CellRange {
    /// The blank row that an emptied table reads as, see [`StructuredRef::cells`].
    pub(crate) const fn is_row_of_emptied_table(self) -> bool {
        self.row_start >= Axis::Row.length()
    }

    /// Where the cells are, for whoever tells or moves their place. `#REF!` when an emptied
    /// table has no place for a row, because its totals stand right below its header.
    #[inline]
    pub(crate) const fn in_place(self) -> Result<Self, FormulaError> {
        if !self.is_row_of_emptied_table() {
            return Ok(self);
        }

        let row = self.row_start - Axis::Row.length();
        if row == 0 {
            return Err(FormulaError::Ref);
        }
        Ok(Self {
            row_start: row,
            row_end: row,
            ..self
        })
    }

    /// The cells that both have. Where one is the row of an emptied table, they're still blank,
    /// whatever stands in its place.
    pub(crate) fn shared_with(self, other: Self) -> Result<Option<Self>, FormulaError> {
        if self.sheet != other.sheet {
            return Ok(None);
        }

        let (one, two) = (self.in_place()?, other.in_place()?);
        let (row_start, row_end) = (
            one.row_start.max(two.row_start),
            one.row_end.min(two.row_end),
        );
        let (col_start, col_end) = (
            one.col_start.max(two.col_start),
            one.col_end.min(two.col_end),
        );
        if row_start > row_end || col_start > col_end {
            return Ok(None);
        }

        let blank = [self, other]
            .into_iter()
            .find(|range| range.is_row_of_emptied_table());
        let (row_start, row_end) =
            blank.map_or((row_start, row_end), |row| (row.row_start, row.row_end));
        Ok(Some(Self::new(
            self.sheet, row_start, col_start, row_end, col_end,
        )))
    }
}

impl StructuredRef {
    /// The cells the reference covers, or the error it reads as when the
    /// table has none of its rows.
    pub(crate) fn cells(&self) -> Result<CellRange, FormulaError> {
        let rows = self.covered_rows()?;
        Ok(CellRange::new(
            self.sheet,
            rows.first,
            u32::from(self.col_start.min(self.col_end)),
            rows.first + rows.count - 1,
            u32::from(self.col_start.max(self.col_end)),
        ))
    }

    /// A table whose last row somebody else deleted reads like Excel's, which keeps one
    /// blank row: a sum is 0. Ours has no cells for it, and a stranger's can stand there. So
    /// the row lies behind a sheet's last one, where all cells are blank, as far as it would
    /// be from the sheet's start. [`CellRange::in_place`] turns it back.
    const fn covered_rows(&self) -> Result<RowSpan, FormulaError> {
        match self.section {
            _ if self.rows.count > 0 => Ok(self.rows),
            TableRows::ThisRow => Err(FormulaError::Value),
            TableRows::Headers | TableRows::Totals => Err(FormulaError::Ref),
            TableRows::Unwritten
            | TableRows::Data
            | TableRows::All
            | TableRows::HeadersAndData
            | TableRows::DataAndTotals => Ok(RowSpan {
                first: Axis::Row.length() + self.rows.first,
                count: 1,
            }),
        }
    }

    /// The same cells without the table: `Data!$B$2:$B$4`, and `Data!$B2` for `[@Units]`.
    /// Recorded in Excel 16.0 (build 20625).
    pub(crate) fn as_plain(&self) -> Ast {
        let cells = match self.cells() {
            Ok(cells) if self.rows.count > 0 => cells,
            Ok(_) | Err(FormulaError::Ref) => return Ast::InvalidRef,
            Err(error) => return Ast::Error(error),
        };

        let sheet = SheetRef {
            handle: cells.sheet,
        };
        let flags = RefFlags::new(self.section != TableRows::ThisRow, true);
        let (first, last) = (
            (cells.row_start, cells.col_start),
            (cells.row_end, cells.col_end),
        );
        if first == last {
            return Ast::AbsCell(sheet, first.0, first.1, flags);
        }

        let both = RangeFlags {
            start: flags,
            end: flags,
        };
        Ast::AbsRange(sheet, first.0, first.1, last.0, last.1, both)
    }

    /// The columns as they are written, by sheet column.
    pub(crate) const fn columns(&self) -> TableColumns<u16> {
        if self.form.whole_table() {
            TableColumns::Whole
        } else if self.form.0 & TableRefForm::ONE_COLUMN != 0 {
            TableColumns::One(self.col_start)
        } else {
            TableColumns::Span(self.col_start, self.col_end)
        }
    }

    /// Whether the reference covers more than one cell.
    pub(crate) const fn covers_many(&self) -> bool {
        match self.covered_rows() {
            Ok(rows) => rows.count > 1 || self.col_start != self.col_end,
            Err(_) => false,
        }
    }
}

const EMPTY_COLUMN: &str = "Enter a column name in the table reference.";
const INVALID_SECTIONS: &str = "Use #All, #Data, #Headers, #Totals or #This Row as the section of a table reference. Only #Data combines with #Headers or #Totals.";
const INVALID_BRACKETS: &str = "This table reference is not valid.";
const INVALID_ESCAPE: &str =
    "In a column name, write ' before each of the characters [ ] # ' and @.";

/// Where the table reference that starts with the `[` at `start` ends, after
/// its closing `]`. A `'` takes the character after it out of the count.
pub(super) fn brackets_end(source: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut is_escaped = false;
    for (offset, byte) in source.bytes().enumerate().skip(start) {
        if is_escaped {
            is_escaped = false;
            continue;
        }
        match byte {
            b'\'' => is_escaped = true,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// The bracketed parts of a table reference, read from left to right.
struct BracketReader<'a> {
    rest: &'a str,
    spelling: TableSpelling,
}

impl<'a> BracketReader<'a> {
    fn skip_spaces(&mut self) {
        self.rest = self.rest.trim_start_matches(' ');
    }

    /// Takes `mark` and the spaces around it; whether it came next.
    fn take(&mut self, mark: char) -> bool {
        self.skip_spaces();
        let Some(rest) = self.rest.strip_prefix(mark) else {
            return false;
        };
        self.rest = rest;
        self.skip_spaces();
        true
    }

    /// The text inside the next `[...]`.
    fn part(&mut self) -> Result<&'a str, &'static str> {
        if !self.rest.starts_with('[') {
            return Err(INVALID_BRACKETS);
        }
        let end = brackets_end(self.rest, 0).ok_or(INVALID_BRACKETS)?;
        let (part, rest) = self.rest.split_at(end);
        self.rest = rest;
        Ok(&part[1..end - 1])
    }

    /// The columns after the sections: one `[name]`, or two joined by `:`.
    fn columns(&mut self, first: &'a str) -> Result<WrittenColumns<'a>, &'static str> {
        let first_name = column_name(first, self.spelling)?;
        if !self.take(':') {
            return Ok(TableColumns::One(first_name));
        }
        let last_name = column_name(self.part()?, self.spelling)?;
        Ok(TableColumns::Span(first_name, last_name))
    }

    /// The parts of `[[#Headers],[#Data],[Q1]:[Q4]]` inside its outer
    /// brackets: sections and columns, separated by commas. Excel writes the
    /// columns last, but takes them anywhere, and one column without brackets
    /// of its own.
    fn parts(&mut self) -> Result<TableBrackets<'a>, &'static str> {
        let mut rows = TableRows::Unwritten;
        let mut columns = TableColumns::Whole;
        loop {
            let is_bracketed = self.rest.starts_with('[');
            let part = if is_bracketed {
                self.part()?
            } else {
                let end = self.rest.find(',').unwrap_or(self.rest.len());
                let (name, rest) = self.rest.split_at(end);
                self.rest = rest;
                name
            };
            if is_bracketed && part.starts_with('#') {
                rows = TableRows::of_keyword(part)
                    .and_then(|section| rows.with(section))
                    .ok_or(INVALID_SECTIONS)?;
            } else if matches!(columns, TableColumns::Whole) {
                columns = self.columns(part)?;
            } else {
                return Err(INVALID_BRACKETS);
            }
            if !self.take(',') {
                return Ok(TableBrackets { rows, columns });
            }
        }
    }

    /// What follows the `@` of `[@Amount]`, `[@[Net Amount]]`,
    /// `[@[Q1]:[Q4]]` or `[@]`.
    fn this_row(&mut self) -> Result<TableBrackets<'a>, &'static str> {
        self.skip_spaces();
        let columns = if self.rest.is_empty() {
            TableColumns::Whole
        } else if self.rest.starts_with('[') {
            let first = self.part()?;
            self.columns(first)?
        } else {
            // After a bare `@`, a `:` joins two columns, `[@Q1:Q4]`; a name
            // that holds one needs brackets of its own.
            let written = std::mem::take(&mut self.rest);
            match written.split_once(':') {
                Some((first, last)) => TableColumns::Span(
                    column_name(first, self.spelling)?,
                    column_name(last, self.spelling)?,
                ),
                None => TableColumns::One(column_name(written, self.spelling)?),
            }
        };
        Ok(TableBrackets {
            rows: TableRows::ThisRow,
            columns,
        })
    }
}

/// Reads the brackets of a table reference, `[` to `]`, in `spelling`.
pub(crate) fn read_brackets(
    text: &str,
    spelling: TableSpelling,
) -> Result<TableBrackets<'_>, &'static str> {
    let inner = text
        .strip_prefix('[')
        .and_then(|open| open.strip_suffix(']'))
        .ok_or(INVALID_BRACKETS)?;
    let mut reader = BracketReader {
        rest: inner.trim_matches(' '),
        spelling,
    };

    if reader.rest.is_empty() {
        return Ok(TableBrackets {
            rows: TableRows::Unwritten,
            columns: TableColumns::Whole,
        });
    }
    if let Some(row_columns) = reader
        .rest
        .strip_prefix('@')
        .filter(|_| spelling == TableSpelling::Typed)
    {
        reader.rest = row_columns;
        let brackets = reader.this_row()?;
        reader.skip_spaces();
        return finished(brackets, reader.rest);
    }
    if reader.rest.starts_with('[') {
        let brackets = reader.parts()?;
        reader.skip_spaces();
        return finished(brackets, reader.rest);
    }
    if reader.rest.starts_with('#') {
        let rows = TableRows::of_keyword(reader.rest).ok_or(INVALID_SECTIONS)?;
        return Ok(TableBrackets {
            rows,
            columns: TableColumns::Whole,
        });
    }
    Ok(TableBrackets {
        rows: TableRows::Unwritten,
        columns: TableColumns::One(column_name(inner, spelling)?),
    })
}

fn finished<'a>(
    brackets: TableBrackets<'a>,
    rest: &str,
) -> Result<TableBrackets<'a>, &'static str> {
    if rest.is_empty() {
        Ok(brackets)
    } else {
        Err(INVALID_BRACKETS)
    }
}

/// The column that `text` names in `spelling`, without its escapes.
fn column_name(text: &str, spelling: TableSpelling) -> Result<Cow<'_, str>, &'static str> {
    if text.is_empty() {
        return Err(EMPTY_COLUMN);
    }

    let is_mark = |byte: u8| {
        matches!(byte, b'\'' | b'[' | b']' | b'#')
            || (byte == b'@' && spelling == TableSpelling::Typed)
    };
    let mut name = String::new();
    let mut rest = text;

    while let Some(at) = rest.bytes().position(is_mark) {
        let (before, marked) = rest.split_at(at);
        let mut characters = marked.chars();

        if characters.next() != Some('\'') {
            return Err(INVALID_ESCAPE);
        }

        name.push_str(before);
        name.push(characters.next().ok_or(INVALID_ESCAPE)?);
        rest = characters.as_str();
    }

    // Every escape adds a character to `name`.
    if name.is_empty() {
        return Ok(Cow::Borrowed(text));
    }

    name.push_str(rest);
    Ok(Cow::Owned(name))
}

/// Writes `name` with the escapes `spelling` needs.
fn write_column_name(name: &str, spelling: TableSpelling, out: &mut String) {
    for character in name.chars() {
        let is_reserved = matches!(character, '[' | ']' | '#' | '\'')
            || (character == '@' && spelling == TableSpelling::Typed);
        if is_reserved {
            out.push('\'');
        }
        out.push(character);
    }
}

/// Writes `[name]`.
fn write_column(name: &str, spelling: TableSpelling, out: &mut String) {
    out.push('[');
    write_column_name(name, spelling, out);
    out.push(']');
}

/// Whether Excel writes `[@name]` without brackets of its own around `name`:
/// letters and digits of any script, but of ASCII's marks only `|`.
fn follows_at_bare(name: &str) -> bool {
    name.chars().all(|character| {
        !character.is_ascii() || character.is_ascii_alphanumeric() || character == '|'
    })
}

/// Writes `columns` as the last part between a reference's outer brackets.
fn write_columns(columns: TableColumns<&str>, spelling: TableSpelling, out: &mut String) {
    match columns {
        TableColumns::Whole => {}
        TableColumns::One(name) => write_column(name, spelling, out),
        TableColumns::Span(first, last) => {
            write_column(first, spelling, out);
            out.push(':');
            write_column(last, spelling, out);
        }
    }
}

/// Writes the reference to `rows` and `columns` of `table`, `None` for the
/// table that holds the formula, in `spelling`.
pub(crate) fn write_table_ref(
    table: Option<&str>,
    rows: TableRows,
    columns: TableColumns<&str>,
    spelling: TableSpelling,
    out: &mut String,
) {
    if let Some(name) = table {
        out.push_str(name);
    }
    let is_bare = rows == TableRows::Unwritten && matches!(columns, TableColumns::Whole);
    if is_bare && table.is_some() && spelling == TableSpelling::Typed {
        return;
    }

    out.push('[');
    match (rows, columns) {
        (TableRows::ThisRow, _) if spelling == TableSpelling::Typed => {
            out.push('@');
            match columns {
                TableColumns::One(name) if follows_at_bare(name) => out.push_str(name),
                TableColumns::Whole | TableColumns::One(_) | TableColumns::Span(..) => {
                    write_columns(columns, spelling, out);
                }
            }
        }
        // A space at either end belongs to the name only inside brackets of
        // the name's own.
        (TableRows::Unwritten, TableColumns::One(name)) if name.trim_matches(' ') == name => {
            write_column_name(name, spelling, out);
        }
        (TableRows::Unwritten, _) => write_columns(columns, spelling, out),
        _ => write_sections(rows, columns, spelling, out),
    }
    out.push(']');
}

/// Writes the sections of `rows`, then `columns`. A section alone needs no
/// brackets of its own.
fn write_sections(
    rows: TableRows,
    columns: TableColumns<&str>,
    spelling: TableSpelling,
    out: &mut String,
) {
    let has_columns = !matches!(columns, TableColumns::Whole);
    if let ([keyword], false) = (rows.keywords(), has_columns) {
        out.push_str(keyword);
        return;
    }
    for (index, keyword) in rows.keywords().iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('[');
        out.push_str(keyword);
        out.push(']');
    }
    if has_columns {
        out.push(',');
    }
    write_columns(columns, spelling, out);
}
