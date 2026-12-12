//! A1 references: where a cell is, and the rectangle a formula covers.

use crate::number::push_whole;

/// Letters of the last column, `XFD`.
const COLUMN_LETTERS_MAX: usize = 3;
const LETTER_COUNT: u32 = 26;

/// The position of a cell: a zero-based row and column, which travel together
/// so that neither can be passed as the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CellAddress {
    /// Zero-based row: `0` for row 1.
    pub row: u32,
    /// Zero-based column: `0` for column A.
    pub column: u32,
}

/// A rectangle of cells with its corners in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRange {
    /// The top left cell.
    pub first: CellAddress,
    /// The bottom right cell.
    pub last: CellAddress,
}

/// The cell `text` names, such as `B2` or `$b$2`. Three letters and nine
/// digits at most; whether the sheet is that large is the caller's limit.
pub(crate) fn parse_cell(text: &[u8]) -> Option<CellAddress> {
    let unanchored = text.strip_prefix(b"$").unwrap_or(text);
    let letter_count = unanchored
        .iter()
        .take_while(|byte| byte.is_ascii_alphabetic())
        .count();
    let (letters, row_text) = unanchored.split_at(letter_count);
    let digits = row_text.strip_prefix(b"$").unwrap_or(row_text);
    let plain = (1..=COLUMN_LETTERS_MAX).contains(&letter_count)
        && (1..=9).contains(&digits.len())
        && digits.iter().all(u8::is_ascii_digit)
        && digits[0] != b'0';
    if !plain {
        return None;
    }
    let column_number = letters.iter().fold(0, |column, letter| {
        column * LETTER_COUNT + u32::from(letter.to_ascii_uppercase() - b'A') + 1
    });
    let row_number = digits
        .iter()
        .fold(0, |row, digit| row * 10 + u32::from(digit - b'0'));
    Some(CellAddress {
        row: row_number - 1,
        column: column_number - 1,
    })
}

/// The rectangle `text` names: `A1:B3`, or one cell. Corners may come in any order.
pub(crate) fn parse_range(text: &[u8]) -> Option<CellRange> {
    let mut corners = text.split(|byte| *byte == b':');
    let start = parse_cell(corners.next()?)?;
    let end = match corners.next() {
        Some(corner) => parse_cell(corner)?,
        None => start,
    };
    corners.next().is_none().then_some(CellRange {
        first: CellAddress {
            row: start.row.min(end.row),
            column: start.column.min(end.column),
        },
        last: CellAddress {
            row: start.row.max(end.row),
            column: start.column.max(end.column),
        },
    })
}

/// Appends the A1 text of `address`.
pub(crate) fn push_cell(target: &mut Vec<u8>, address: CellAddress) {
    // Seven letters spell any `u32` column; a sheet's last column, `XFD`, takes three.
    let mut letters = [0_u8; 7];
    let mut start = letters.len();
    let letter_count = u64::from(LETTER_COUNT);
    let mut rest = u64::from(address.column) + 1;
    while rest > 0 {
        rest -= 1;
        start -= 1;
        letters[start] = b'A' + u8::try_from(rest.rem_euclid(letter_count)).unwrap_or(0);
        rest = rest.div_euclid(letter_count);
    }
    target.extend_from_slice(&letters[start..]);
    push_whole(target, u64::from(address.row) + 1);
}

/// Appends the A1 text of `range`: `A1:B3`, or `A1` for one cell.
pub(crate) fn push_range(target: &mut Vec<u8>, range: CellRange) {
    push_cell(target, range.first);
    if range.first != range.last {
        target.push(b':');
        push_cell(target, range.last);
    }
}
