/// Every whole number of this many digits is exact as an `f64`.
const EXACT_DIGITS_MAX: usize = 15;

pub(crate) fn parse_number(text: &[u8]) -> Option<f64> {
    if text.len() <= EXACT_DIGITS_MAX {
        if let Some(whole) = parse_digits(text) {
            return Some(whole);
        }
    }

    // Rust also parses `inf` and `nan`, which no cell holds.
    let trimmed = text.trim_ascii();
    let is_numeric = |byte: &u8| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E');
    if !trimmed.iter().all(is_numeric) {
        return None;
    }

    let number: f64 = std::str::from_utf8(trimmed).ok()?.parse().ok()?;
    number.is_finite().then_some(number)
}

fn parse_digits(text: &[u8]) -> Option<f64> {
    if text.is_empty() {
        return None;
    }

    let mut whole = 0.0;
    for byte in text {
        if !byte.is_ascii_digit() {
            return None;
        }

        whole = whole * 10.0 + f64::from(byte - b'0');
    }

    Some(whole)
}

pub(crate) fn parse_index(text: &[u8]) -> Option<u32> {
    let trimmed = text.trim_ascii();
    if trimmed.is_empty() {
        return None;
    }

    trimmed.iter().try_fold(0_u32, |index, byte| {
        let digit = byte.is_ascii_digit().then(|| u32::from(byte - b'0'))?;
        index.checked_mul(10)?.checked_add(digit)
    })
}

/// A boolean value of a cell, which some programs write in capitals.
pub(crate) const fn parse_bool(text: &[u8]) -> Option<bool> {
    match text.trim_ascii() {
        b"1" => Some(true),
        b"0" => Some(false),
        word if word.eq_ignore_ascii_case(b"true") => Some(true),
        word if word.eq_ignore_ascii_case(b"false") => Some(false),
        _ => None,
    }
}

pub(crate) const fn parse_flag(text: &[u8]) -> bool {
    matches!(text.trim_ascii(), b"1" | b"true")
}
