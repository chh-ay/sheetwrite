//! Text between XML and Rust strings, both ways: entity references, and the
//! spreadsheet format's `_xHHHH_` escapes for the characters XML cannot hold.

use crate::error::XmlFault;

/// The longest reference this reader accepts, from `&` to `;`. A character
/// reference may pad its number with zeros; the reader this one replaces
/// stops at the same length.
pub(crate) const REFERENCE_BYTES_MAX: usize = 32;
/// Bytes of one `_xHHHH_` escape.
const ESCAPE_BYTES: usize = 7;
const UNDERSCORE_UNIT: u16 = 0x5f;

/// Appends the text of `raw` character data to `target`, with the five
/// predefined entities and character references resolved, and line ends
/// read as XML reads them: `\r\n` and a lone `\r` are `\n`. Excel saves a
/// line break in text as a raw `\r\n`, and a carriage return in the value
/// as `_x000D_`.
#[inline]
pub(crate) fn decode_text(raw: &[u8], target: &mut String) -> Result<(), XmlFault> {
    // Two word-at-a-time searches beat one byte-by-byte test for either.
    if raw.contains(&b'&') || raw.contains(&b'\r') {
        decode_references(raw, target)
    } else {
        push_utf8(raw, target)
    }
}

/// The body of [`decode_text`] for text that holds a reference or a
/// carriage return: most text holds neither.
#[cold]
#[inline(never)]
fn decode_references(raw: &[u8], target: &mut String) -> Result<(), XmlFault> {
    let mut rest = raw;
    while let Some((plain, character, after)) = next_reference(rest)? {
        push_line_ends(plain, target)?;
        target.push(character);
        rest = after;
    }
    push_line_ends(rest, target)
}

/// Appends `raw` to `target` with each `\r\n` or lone `\r` read as `\n`. A
/// character reference such as `&#13;` stays a carriage return: it does not
/// come through here.
fn push_line_ends(raw: &[u8], target: &mut String) -> Result<(), XmlFault> {
    let text = std::str::from_utf8(raw).map_err(|_error| XmlFault::Encoding)?;
    let mut lines = text.split('\r');
    if let Some(first) = lines.next() {
        target.push_str(first);
    }
    for line in lines {
        target.push('\n');
        target.push_str(line.strip_prefix('\n').unwrap_or(line));
    }
    Ok(())
}

/// The UTF-8 bytes `raw` character data takes once its references are
/// resolved; every reference is checked on the way.
#[cold]
#[inline(never)]
pub(crate) fn resolved_length(raw: &[u8]) -> Result<usize, XmlFault> {
    let mut length = 0;
    let mut rest = raw;
    while let Some((plain, character, after)) = next_reference(rest)? {
        length += plain.len() + character.len_utf8();
        rest = after;
    }
    Ok(length + rest.len())
}

/// What stands before a reference, the character the reference names and what follows it.
type Reference<'a> = (&'a [u8], char, &'a [u8]);

/// The first reference in `text`.
fn next_reference(text: &[u8]) -> Result<Option<Reference<'_>>, XmlFault> {
    let Some(ampersand) = text.iter().position(|byte| *byte == b'&') else {
        return Ok(None);
    };
    let reference = &text[ampersand + 1..];
    let window = &reference[..reference.len().min(REFERENCE_BYTES_MAX - 1)];
    let semicolon = window.iter().position(|byte| *byte == b';');
    let length = semicolon.ok_or(XmlFault::Entity)?;
    let character = resolve_reference(&reference[..length])?;
    Ok(Some((
        &text[..ampersand],
        character,
        &reference[length + 1..],
    )))
}

/// Appends `raw` to `target` as written: the content of a `CDATA` section.
pub(crate) fn push_utf8(raw: &[u8], target: &mut String) -> Result<(), XmlFault> {
    let text = std::str::from_utf8(raw).map_err(|_error| XmlFault::Encoding)?;
    target.push_str(text);
    Ok(())
}

fn resolve_reference(name: &[u8]) -> Result<char, XmlFault> {
    let character = match name {
        b"amp" => Some('&'),
        b"lt" => Some('<'),
        b"gt" => Some('>'),
        b"quot" => Some('"'),
        b"apos" => Some('\''),
        [b'#', b'x' | b'X', digits @ ..] => code_point(digits, 16),
        [b'#', digits @ ..] => code_point(digits, 10),
        _ => None,
    };
    character.ok_or(XmlFault::Entity)
}

/// The XML character a reference's digits name, if they name one.
fn code_point(digits: &[u8], radix: u32) -> Option<char> {
    let text = std::str::from_utf8(digits).ok()?;
    let plain_digits = !text.is_empty() && !text.starts_with('+');
    let character = char::from_u32(u32::from_str_radix(text, radix).ok()?)?;
    let allowed = matches!(character, '\t' | '\n' | '\r' | ' '..='\u{fffd}' | '\u{10000}'..);
    (plain_digits && allowed).then_some(character)
}

/// Decodes the `_xHHHH_` escapes in `text[from..]` in place. Each stands for
/// one UTF-16 unit; `_x005F_` before text that looks like an escape keeps
/// that text literal. A surrogate without its pair becomes U+FFFD.
#[inline]
pub(crate) fn decode_escapes(text: &mut String, from: usize) {
    let escaped = |pair: &[u8]| pair[0] == b'_' && pair[1].eq_ignore_ascii_case(&b'x');
    if text.as_bytes()[from..].windows(2).any(escaped) {
        decode_escapes_from(text, from);
    }
}

/// The body of [`decode_escapes`] for text that may hold an escape: most text holds none.
#[cold]
#[inline(never)]
fn decode_escapes_from(text: &mut String, from: usize) {
    let source = text.split_off(from);
    let bytes = source.as_bytes();
    let mut copied = 0;
    let mut index = 0;
    while index < bytes.len() {
        let Some(unit) = escape_at(&bytes[index..]) else {
            index += 1;
            continue;
        };
        text.push_str(&source[copied..index]);
        let after = &bytes[index + ESCAPE_BYTES..];
        index += ESCAPE_BYTES;
        if unit == UNDERSCORE_UNIT && escape_at_tail(after) {
            text.push('_');
        } else if let Some(pair) = escape_at(after).and_then(|low| surrogate_pair(unit, low)) {
            text.push(pair);
            index += ESCAPE_BYTES;
        } else {
            text.push(char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        copied = index;
    }
    text.push_str(&source[copied..]);
}

/// The UTF-16 unit of the `_xHHHH_` escape at the front of `bytes`.
fn escape_at(bytes: &[u8]) -> Option<u16> {
    let (underscore, tail) = bytes.split_first()?;
    (*underscore == b'_' && escape_at_tail(tail))
        .then(|| std::str::from_utf8(&tail[1..5]).ok())
        .flatten()
        .and_then(|digits| u16::from_str_radix(digits, 16).ok())
}

/// Whether `bytes` starts with `xHHHH_`: an escape without its leading underscore.
fn escape_at_tail(bytes: &[u8]) -> bool {
    matches!(
        bytes.first_chunk::<6>(),
        Some([b'x' | b'X', digits @ .., b'_']) if digits.iter().all(u8::is_ascii_hexdigit)
    )
}

/// The character two escaped units spell together, when the first is a high
/// surrogate and the second its low one.
fn surrogate_pair(high: u16, low: u16) -> Option<char> {
    let mut decoded = char::decode_utf16([high, low]);
    let character = decoded.next()?.ok()?;
    decoded.next().is_none().then_some(character)
}

/// Appends `text` to `target` as XML character data or an attribute value:
/// markup characters become entities, and characters XML cannot hold, or
/// text that reads as an escape, become `_xHHHH_` escapes.
pub(crate) fn push_escaped(target: &mut Vec<u8>, text: &str) {
    let bytes = text.as_bytes();
    let mut copied = 0;
    for (index, byte) in bytes.iter().enumerate() {
        let replacement: &[u8] = match byte {
            b'&' => b"&amp;",
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            b'"' => b"&quot;",
            b'_' if escape_at_tail(&bytes[index + 1..]) => b"_x005F_",
            // A raw carriage return would read back as a line feed.
            0..=8 | 11..=31 => {
                target.extend_from_slice(&bytes[copied..index]);
                push_unit_escape(target, u16::from(*byte));
                copied = index + 1;
                continue;
            }
            _ => continue,
        };
        target.extend_from_slice(&bytes[copied..index]);
        target.extend_from_slice(replacement);
        copied = index + 1;
    }
    target.extend_from_slice(&bytes[copied..]);
}

fn push_unit_escape(target: &mut Vec<u8>, unit: u16) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    target.extend_from_slice(b"_x");
    for shift in [12, 8, 4, 0] {
        target.push(HEX[usize::from(unit >> shift & 0xf)]);
    }
    target.push(b'_');
}
