//! Reads Excel's number format codes, such as `#,##0.00` and `yyyy-mm-dd`. It knows no cell and no
//! workbook: what a code means for a cell's format is the document's to say, and the engine writes
//! numbers and dates with it.

mod accepted;
mod date_parts;
mod pieces;
#[cfg(test)]
mod pieces_tests;
mod tokens;

pub use self::accepted::is_malformed;
pub use self::date_parts::is_second_fraction;
pub use self::date_parts::meridiem_len;
pub use self::date_parts::run_len;
pub use self::date_parts::DatePart;
pub use self::date_parts::DateParts;
pub use self::date_parts::DateUnit;
pub use self::date_parts::NumberForm;
pub use self::date_parts::SECONDS_PER_HOUR;
pub use self::date_parts::SECONDS_PER_MINUTE;
pub use self::pieces::brackets;
pub use self::pieces::Piece;
pub use self::pieces::Pieces;
pub use self::tokens::parse_section;
pub use self::tokens::starts_with_general;
pub use self::tokens::Section;
pub use self::tokens::Token;

pub const MAX_SECTIONS: usize = 4;

/// Splits at the `;` between sections; those past the fourth are ignored. An array,
/// not a `Vec`, because TEXT splits its code for every value it formats.
#[must_use]
pub fn sections(code: &str) -> ([&str; MAX_SECTIONS], usize) {
    let mut parts = [""; MAX_SECTIONS];
    let mut count = 0;
    let mut start = 0;
    let ends = Pieces::of_code_with(b';', code.as_bytes())
        .filter(|(_, piece)| *piece == Piece::SectionEnd);
    for (index, _) in ends {
        parts[count] = &code[start..index];
        count += 1;
        if count == MAX_SECTIONS {
            return (parts, count);
        }
        start = index + 1;
    }
    parts[count] = &code[start..];
    (parts, count + 1)
}

/// `e` is the year, `b` the Buddhist one and `g` the era.
const fn is_date_letter(byte: u8) -> bool {
    matches!(
        byte,
        b'd' | b'D'
            | b'm'
            | b'M'
            | b'y'
            | b'Y'
            | b'h'
            | b'H'
            | b's'
            | b'S'
            | b'e'
            | b'b'
            | b'g'
            | b'G'
    )
}
