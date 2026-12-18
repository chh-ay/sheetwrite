//! Numbers as worksheet XML spells them. Both directions have a fast path
//! for whole numbers, which most cells of most sheets hold.

use std::io::Write;

use crate::convert::{f64_from_digits, whole_from_f64};
use crate::error::{FormatFault, Result};

/// Decimal digits a `u64` below 10^15 has at most: its `f64` is exact.
const EXACT_DIGITS_MAX: usize = 15;
/// Decimal digits every `u64` holds.
const WHOLE_DIGITS_MAX: usize = 19;
/// Outside `[1e-7, 1e21)` a number is written with an exponent, as JavaScript does.
const EXPONENT_FROM: f64 = 1e21;
const EXPONENT_BELOW: f64 = 1e-7;

/// The finite number `text` spells. Whole numbers of a few digits are read
/// directly; every other spelling goes to [`parse_spelled`].
pub(crate) fn parse_number(text: &[u8]) -> Option<f64> {
    if (1..=EXACT_DIGITS_MAX).contains(&text.len()) && text.iter().all(u8::is_ascii_digit) {
        return Some(f64_from_digits(parse_digits(text)));
    }
    parse_spelled(text)
}

/// A number as JavaScript's `Number(text)` reads it, which is how the reader
/// this crate replaces reads a cell's value, a row's height and an outline
/// level: white space around it is dropped, nothing at all is 0, and a whole
/// number may be written in base 16, 8 or 2. `None` when the text is no
/// number or the number is not finite.
fn parse_spelled(text: &[u8]) -> Option<f64> {
    let spelled = std::str::from_utf8(text)
        .ok()?
        .trim_matches(is_script_space);
    // Rust's parser also reads `inf` and `nan`; JavaScript reads neither as a finite number.
    let numeric = |byte: &u8| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E');
    let value = match spelled.as_bytes() {
        [] => 0.0,
        [b'0', b'x' | b'X', digits @ ..] => parse_radix(digits, 16)?,
        [b'0', b'o' | b'O', digits @ ..] => parse_radix(digits, 8)?,
        [b'0', b'b' | b'B', digits @ ..] => parse_radix(digits, 2)?,
        decimal if decimal.iter().all(numeric) => spelled.parse().ok()?,
        _ => return None,
    };
    f64::is_finite(value).then_some(value)
}

/// The characters JavaScript trims from a string before it reads a number.
const fn is_script_space(character: char) -> bool {
    matches!(
        character,
        '\t'..='\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// The whole number `digits` spell in `radix`; past 2^53 its last bits round.
fn parse_radix(digits: &[u8], radix: u32) -> Option<f64> {
    let mut value = 0.0;
    for digit in digits {
        let place = char::from(*digit).to_digit(radix)?;
        value = value * f64::from(radix) + f64::from(place);
    }
    (!digits.is_empty()).then_some(value)
}

/// The value of at most 19 ASCII digits.
fn parse_digits(digits: &[u8]) -> u64 {
    digits
        .iter()
        .fold(0, |whole, digit| whole * 10 + u64::from(digit - b'0'))
}

/// The whole number `text` spells in ASCII digits, such as an index or a style id.
pub(crate) fn parse_index(text: &[u8]) -> Option<u32> {
    parse_unsigned(text).and_then(|whole| u32::try_from(whole).ok())
}

/// The whole number `text` spells in ASCII digits, with white space around
/// it allowed. A number of more than 19 digits reads as the largest.
pub(crate) fn parse_unsigned(text: &[u8]) -> Option<u64> {
    let trimmed = text.trim_ascii();
    if trimmed.is_empty() || !trimmed.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let significant = &trimmed[trimmed.iter().take_while(|digit| **digit == b'0').count()..];
    Some(if significant.len() > WHOLE_DIGITS_MAX {
        u64::MAX
    } else {
        parse_digits(significant)
    })
}

/// Appends the shortest text that reads back as a number that is not
/// whole, as XML spells a double; `false`, with nothing appended, for one
/// that is not finite. A writer takes one in its options: the default,
/// [`number_text`], uses `core`'s float formatting, which a program with
/// its own can leave unlinked.
pub type NumberText = fn(f64, &mut Vec<u8>) -> bool;

/// The default [`NumberText`]: an exponent outside `[1e-7, 1e21)`, as
/// JavaScript writes numbers.
pub fn number_text(value: f64, target: &mut Vec<u8>) -> bool {
    if !value.is_finite() {
        return false;
    }
    let magnitude = value.abs();
    let written = if (EXPONENT_BELOW..EXPONENT_FROM).contains(&magnitude) {
        write!(target, "{value}")
    } else {
        write!(target, "{value:e}")
    };
    written.is_ok()
}

/// Appends the shortest text that reads back as `value`: a whole number
/// directly, any other through `text`.
pub(crate) fn push_number(target: &mut Vec<u8>, value: f64, text: NumberText) -> Result<()> {
    if let Some(whole) = whole_from_f64(value.abs()) {
        if value < 0.0 {
            target.push(b'-');
        }
        push_whole(target, whole);
        return Ok(());
    }
    if text(value, target) {
        Ok(())
    } else {
        Err(FormatFault::Number.into())
    }
}

/// Appends `whole` in decimal digits.
pub(crate) fn push_whole(target: &mut Vec<u8>, whole: u64) {
    let mut digits = [0_u8; 20];
    let mut start = digits.len();
    let mut rest = whole;
    loop {
        start -= 1;
        digits[start] = b'0' + u8::try_from(rest.rem_euclid(10)).unwrap_or(0);
        rest = rest.div_euclid(10);
        if rest == 0 {
            break;
        }
    }
    target.extend_from_slice(&digits[start..]);
}
