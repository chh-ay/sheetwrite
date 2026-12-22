//! Windows-1252, as the WHATWG Encoding Standard maps it: every byte is a
//! character, and the five bytes Windows leaves undefined are control
//! characters. <https://encoding.spec.whatwg.org/index-windows-1252.txt>

/// The characters of 0x80 to 0x9F; every other byte is the character with
/// its own number.
const SPECIAL: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];
const SPECIAL_FIRST: u8 = 0x80;

pub(crate) fn decode(bytes: &[u8], text: &mut String) {
    text.reserve(bytes.len());
    for run in bytes.chunk_by(|left, right| left.is_ascii() == right.is_ascii()) {
        match std::str::from_utf8(run) {
            Ok(ascii) if run.is_ascii() => text.push_str(ascii),
            // Also bytes that happen to be valid UTF-8.
            Ok(_) | Err(_) => text.extend(run.iter().map(|&byte| character(byte))),
        }
    }
}

fn character(byte: u8) -> char {
    byte.checked_sub(SPECIAL_FIRST)
        .and_then(|index| SPECIAL.get(usize::from(index)).copied())
        .unwrap_or_else(|| char::from(byte))
}

/// The byte of `character`, or `None` when Windows-1252 has none.
pub(crate) fn byte_of(character: char) -> Option<u8> {
    if let Some(index) = SPECIAL.iter().position(|&special| special == character) {
        return u8::try_from(index)
            .ok()
            .map(|offset| SPECIAL_FIRST + offset);
    }
    u8::try_from(character).ok()
}
