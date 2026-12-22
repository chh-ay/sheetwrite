use crate::number_conversion::usize_from_u32;
use crate::{Area, Axis, CellPos, Col, Row};

const LETTERS: &[u8; 26] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// The letters of Excel's last column, `XFD`.
const COLUMN_LETTERS_MAX: usize = 3;

/// What stands on one side of the `:` in `A1:B2`, `$A:$C` or `1:3`. A line
/// with a `$` is fixed: it stays when the formula is copied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AreaEnd {
    Cell {
        cell: CellPos,
        has_fixed_row: bool,
        has_fixed_column: bool,
    },
    Column {
        column: Col,
        is_fixed: bool,
    },
    Row {
        row: Row,
        is_fixed: bool,
    },
}

impl AreaEnd {
    /// `None` for any other text, and past Excel's last row or column.
    /// Every name of a formula passes through here, so it reads bytes, once.
    #[inline]
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let (is_fixed, unmarked) = without_dollar(text.as_bytes());
        let letters_end = unmarked
            .iter()
            .position(|byte| !byte.is_ascii_alphabetic())
            .unwrap_or(unmarked.len());
        let (letters, after_letters) = unmarked.split_at(letters_end);

        if letters.is_empty() {
            let row = row_numbered(after_letters)?;
            return Some(Self::Row { row, is_fixed });
        }

        let column = column_lettered(letters)?;
        if after_letters.is_empty() {
            return Some(Self::Column { column, is_fixed });
        }

        let (has_fixed_row, digits) = without_dollar(after_letters);
        let row = row_numbered(digits)?;
        Some(Self::Cell {
            cell: CellPos { row, col: column },
            has_fixed_row,
            has_fixed_column: is_fixed,
        })
    }

    /// The area between two ends, in any order. `None` when they are of
    /// different kinds, as in `A:1`.
    #[must_use]
    pub fn area_to(self, end: Self) -> Option<Area> {
        let last = |axis: Axis| axis.length() - 1;

        let (corner, opposite) = match (self, end) {
            (Self::Cell { cell, .. }, Self::Cell { cell: other, .. }) => (cell, other),
            (Self::Column { column, .. }, Self::Column { column: other, .. }) => (
                CellPos {
                    row: Row::new(0)?,
                    col: column,
                },
                CellPos {
                    row: Row::new(last(Axis::Row))?,
                    col: other,
                },
            ),
            (Self::Row { row, .. }, Self::Row { row: other, .. }) => (
                CellPos {
                    row,
                    col: Col::new(0)?,
                },
                CellPos {
                    row: other,
                    col: Col::new(last(Axis::Column))?,
                },
            ),
            _ => return None,
        };

        Some(Area::new(corner, opposite))
    }
}

const fn without_dollar(bytes: &[u8]) -> (bool, &[u8]) {
    match bytes {
        [b'$', rest @ ..] => (true, rest),
        _ => (false, bytes),
    }
}

fn column_lettered(letters: &[u8]) -> Option<Col> {
    if letters.len() > COLUMN_LETTERS_MAX {
        return None;
    }

    let number = letters.iter().fold(0, |number, letter| {
        number * 26 + u32::from(letter.to_ascii_uppercase() - b'A') + 1
    });
    Col::new(number.checked_sub(1)?)
}

fn row_numbered(digits: &[u8]) -> Option<Row> {
    let mut number: u32 = 0;
    for digit in digits {
        if !digit.is_ascii_digit() {
            return None;
        }

        number = number
            .checked_mul(10)?
            .checked_add(u32::from(digit - b'0'))?;
    }

    Row::new(number.checked_sub(1)?)
}

/// Writes `A` for column 0, `AA` for column 26.
pub fn write_column_letters(mut column: u32, out: &mut String) {
    let mut letters = [0u8; 7];
    let mut index = letters.len();
    loop {
        index -= 1;
        letters[index] = LETTERS[usize_from_u32(column % 26)];
        if column < 26 {
            break;
        }

        column = column.div_euclid(26) - 1;
    }

    out.extend(letters[index..].iter().map(|&letter| char::from(letter)));
}

/// Writes `B2`, `B2:C5`, `A:C` or `1:3`; the whole sheet as rows, as Excel
/// does.
pub fn write_area(area: Area, out: &mut String) {
    let (rows, columns) = (area.lines(Axis::Row), area.lines(Axis::Column));
    let write_row = |row: u32, text: &mut String| text.push_str(&(row + 1).to_string());

    if columns.is_whole_sheet() {
        write_row(rows.first(), out);
        out.push(':');
        write_row(rows.last(), out);
        return;
    }

    if rows.is_whole_sheet() {
        write_column_letters(columns.first(), out);
        out.push(':');
        write_column_letters(columns.last(), out);
        return;
    }

    write_column_letters(columns.first(), out);
    write_row(rows.first(), out);

    if area.first() != area.last() {
        out.push(':');
        write_column_letters(columns.last(), out);
        write_row(rows.last(), out);
    }
}

/// Reads what [`write_area`] writes, and no other spelling of the same cells.
#[must_use]
pub fn read_written_area(text: &str) -> Option<Area> {
    let (start, end) = text.split_once(':').unwrap_or((text, text));
    let area = AreaEnd::read(start)?.area_to(AreaEnd::read(end)?)?;

    let mut written = String::with_capacity(text.len());
    write_area(area, &mut written);
    (written == text).then_some(area)
}

/// Whether a formula must quote the sheet `name`, as in `'Q1 Sales'!A1`. The
/// parser reads characters other than ASCII letters, digits and `_` only in
/// quotes, so more names need them here than in Excel.
#[must_use]
pub fn sheet_name_needs_quotes(name: &str) -> bool {
    let is_plain = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');

    !is_plain || excel_quotes_sheet_name(name)
}

/// Excel quotes a name that could be read as something else, such as a cell.
#[must_use]
pub fn excel_quotes_sheet_name(name: &str) -> bool {
    let (book, sheet) = name
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .unwrap_or(("", name));
    let is_plain = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '\\' | '.' | '?');
    let has_only_plain = [book, sheet].iter().all(|part| part.chars().all(is_plain));

    !has_only_plain
        || sheet.starts_with(|first: char| first.is_ascii_digit() || matches!(first, '.' | '?'))
        || sheet.eq_ignore_ascii_case("TRUE")
        || sheet.eq_ignore_ascii_case("FALSE")
        || matches!(AreaEnd::read(sheet), Some(AreaEnd::Cell { .. }))
        || starts_like_r1c1(sheet)
}

fn starts_like_r1c1(name: &str) -> bool {
    /// `None` without a number.
    fn index(text: &str, axis: Axis) -> Option<bool> {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }

        let has_fraction = text[digits..]
            .strip_prefix('.')
            .is_some_and(|rest| rest.starts_with(|next: char| next.is_ascii_digit()));
        let is_index = text[..digits]
            .parse()
            .is_ok_and(|number| (1..=axis.length()).contains(&number));
        Some(is_index && !has_fraction)
    }

    if ["R", "C", "RC"]
        .iter()
        .any(|bare| name.eq_ignore_ascii_case(bare))
    {
        return true;
    }

    let after_row = match name.strip_prefix(['R', 'r']) {
        Some(rest) => match index(rest, Axis::Row) {
            Some(is_row) => return is_row,
            None => rest,
        },
        None => name,
    };
    after_row
        .strip_prefix(['C', 'c'])
        .and_then(|rest| index(rest, Axis::Column))
        .unwrap_or(false)
}

/// Writes the sheet `name`, without the `!` after it.
pub fn write_sheet_name(name: &str, is_quoted: bool, out: &mut String) {
    if !is_quoted {
        out.push_str(name);
        return;
    }

    out.push('\'');
    out.push_str(&name.replace('\'', "''"));
    out.push('\'');
}
