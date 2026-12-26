use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

const COLUMN_LETTERS_MAX: usize = 3;
const ROW_DIGITS_MAX: usize = 7;

/// The cell `text` names, such as `B2` or `$B$2`. `None` too for a cell past Excel's last row or
/// column.
pub(crate) fn parse_cell(text: &[u8]) -> Option<CellPos> {
    let unanchored = text.strip_prefix(b"$").unwrap_or(text);
    let letter_count = unanchored
        .iter()
        .position(|byte| !byte.is_ascii_alphabetic())?;
    let (letters, row_text) = unanchored.split_at(letter_count);
    let digits = row_text.strip_prefix(b"$").unwrap_or(row_text);
    if letters.is_empty() || letters.len() > COLUMN_LETTERS_MAX || digits.len() > ROW_DIGITS_MAX {
        return None;
    }

    let column = letters.iter().fold(0, |column, letter| {
        column * 26 + u32::from(letter.to_ascii_uppercase() - b'A') + 1
    });

    let row = digits.iter().try_fold(0, |row, digit| {
        let is_digit = digit.is_ascii_digit();
        is_digit.then(|| row * 10 + u32::from(digit - b'0'))
    })?;

    Some(CellPos {
        row: Row::new(row.checked_sub(1)?)?,
        col: Col::new(column.checked_sub(1)?)?,
    })
}

pub(crate) fn parse_area(text: &[u8]) -> Option<Area> {
    let colon = text.iter().position(|byte| *byte == b':');
    let (first, last) = match colon {
        Some(index) => (&text[..index], &text[index + 1..]),
        None => (text, text),
    };

    Some(Area::new(parse_cell(first)?, parse_cell(last)?))
}
