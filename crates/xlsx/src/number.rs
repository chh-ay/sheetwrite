//! Numbers as worksheet XML spells them. Both directions have a fast path
//! for whole numbers, which most cells of most sheets hold.

use std::io::Write;

use crate::convert::{f64_from_digits, whole_from_f64};
use crate::error::{FormatFault, Result};

/// Decimal digits a `u64` below 10^15 has at most: its `f64` is exact.
const EXACT_DIGITS_MAX: usize = 15;
/// Outside `[1e-7, 1e21)` a number is written with an exponent, as JavaScript does.
const EXPONENT_FROM: f64 = 1e21;
const EXPONENT_BELOW: f64 = 1e-7;

/// The finite number `text` spells as an `xsd:double`, with XML whitespace around it allowed.
pub(crate) fn parse_number(text: &[u8]) -> Option<f64> {
    let trimmed = text.trim_ascii();
    if (1..=EXACT_DIGITS_MAX).contains(&trimmed.len()) && trimmed.iter().all(u8::is_ascii_digit) {
        return Some(f64_from_digits(parse_digits(trimmed)));
    }
    // Rust's parser also reads `inf` and `nan`, which no cell may hold.
    let numeric = |byte: &u8| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E');
    let value: f64 = std::str::from_utf8(trimmed)
        .ok()
        .filter(|_| trimmed.iter().all(numeric))?
        .parse()
        .ok()?;
    value.is_finite().then_some(value)
}

/// The value of at most 19 ASCII digits.
fn parse_digits(digits: &[u8]) -> u64 {
    digits
        .iter()
        .fold(0, |whole, digit| whole * 10 + u64::from(digit - b'0'))
}

/// The whole number `text` spells in ASCII digits, such as an index or a style id.
pub(crate) fn parse_index(text: &[u8]) -> Option<u32> {
    let trimmed = text.trim_ascii();
    let plain = (1..=10).contains(&trimmed.len()) && trimmed.iter().all(u8::is_ascii_digit);
    plain
        .then(|| u32::try_from(parse_digits(trimmed)).ok())
        .flatten()
}

/// Appends the shortest text that reads back as `value`.
pub(crate) fn push_number(target: &mut Vec<u8>, value: f64) -> Result<()> {
    if let Some(whole) = whole_from_f64(value.abs()) {
        if value < 0.0 {
            target.push(b'-');
        }
        push_whole(target, whole);
        return Ok(());
    }
    if !value.is_finite() {
        return Err(FormatFault::Number.into());
    }
    let magnitude = value.abs();
    let written = if (EXPONENT_BELOW..EXPONENT_FROM).contains(&magnitude) {
        write!(target, "{value}")
    } else {
        write!(target, "{value:e}")
    };
    Ok(written?)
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
