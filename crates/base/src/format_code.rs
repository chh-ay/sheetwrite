//! Reads Excel's number format codes, such as `#,##0.00` and `yyyy-mm-dd`. It knows no cell and no
//! workbook: what a code means for a cell's format is the document's to say, and the engine writes
//! numbers and dates with it.

mod accepted;
mod date_parts;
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
pub use self::tokens::parse_section;
pub use self::tokens::starts_with_general;
pub use self::tokens::Section;
pub use self::tokens::Token;

pub const MAX_SECTIONS: usize = 4;

/// The bytes of a format code outside quotes and escapes, with their places. Every mark of a code
/// is ASCII, so no part of a longer character passes for one.
pub fn code_bytes(code: &[u8]) -> impl Iterator<Item = (usize, u8)> + '_ {
    let mut quoted = false;
    let mut escaped = false;
    code.iter().copied().enumerate().filter(move |&(_, byte)| {
        let is_code = !quoted && !escaped && byte != b'"';
        match byte {
            _ if escaped => escaped = false,
            b'"' => quoted = !quoted,
            b'\\' => escaped = !quoted,
            _ => {}
        }
        is_code
    })
}

/// Splits at the `;` outside quotes and escapes; sections past the fourth are ignored. An array,
/// not a `Vec`, because TEXT splits its code for every value it formats.
#[must_use]
pub fn sections(code: &str) -> ([&str; MAX_SECTIONS], usize) {
    let mut parts = [""; MAX_SECTIONS];
    let mut count = 0;
    let mut start = 0;
    for (index, _) in code_bytes(code.as_bytes()).filter(|&(_, byte)| byte == b';') {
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
const fn is_date_letter(ch: char) -> bool {
    matches!(
        ch,
        'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 's' | 'S' | 'e' | 'b' | 'g' | 'G'
    )
}
