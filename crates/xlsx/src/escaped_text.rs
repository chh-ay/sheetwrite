//! `_x000D_`: how the format spells a character that XML cannot hold, one UTF-16 unit each.

use std::fmt::Write;

use crate::xml::text::push_escaped;
use crate::xml::writer::{Place, XmlValue};

const ESCAPE_BYTES: usize = 7;
const UNDERSCORE: u16 = 0x5F;

#[inline]
pub(crate) fn decode_escapes(text: &mut String, start: usize) {
    let may_start = |pair: &[u8]| pair[0] == b'_' && matches!(pair[1], b'x' | b'X');
    if text.as_bytes()[start..].windows(2).any(may_start) {
        let source = text.split_off(start);
        push_decoded(text, &source);
    }
}

/// Appends the text of a cell to XML so that [`decode_escapes`] gives it back, also the characters
/// that XML cannot hold.
pub(crate) fn push_cell_text(xml: &mut String, text: &str) {
    let mut plain_start = 0;
    // The underscore that ends a text such as `_x000D_` can't start another one.
    let mut literal_end = 0;
    for (index, character) in text.char_indices() {
        let is_forbidden = matches!(character, '\0'..'\t' | '\u{b}'..' ' | '\u{fffe}' | '\u{ffff}');
        let looks_escaped =
            character == '_' && index >= literal_end && escaped_unit(&text[index..]).is_some();
        if looks_escaped {
            literal_end = index + ESCAPE_BYTES;
        }

        if is_forbidden || looks_escaped {
            push_escaped(xml, &text[plain_start..index]);
            let _infallible = write!(xml, "_x{:04X}_", u32::from(character));
            plain_start = index + character.len_utf8();
        }
    }

    push_escaped(xml, &text[plain_start..]);
}

/// A text of a cell, where characters that XML can't hold are spelled out.
pub(crate) struct CellText<'t>(pub(crate) &'t str);

impl XmlValue for CellText<'_> {
    fn push_to(self, xml: &mut String, place: Place) {
        match place {
            Place::Attribute => push_attribute_text(xml, self.0),
            Place::Content => push_cell_text(xml, self.0),
        }
    }
}

/// As [`push_cell_text`], for an attribute, where XML takes a tab or a line end for a space.
fn push_attribute_text(xml: &mut String, text: &str) {
    for part in text.split_inclusive(['\t', '\n']) {
        let plain = part.trim_end_matches(['\t', '\n']);
        push_cell_text(xml, plain);
        if let Some(space) = part[plain.len()..].chars().next() {
            let _infallible = write!(xml, "_x{:04X}_", u32::from(space));
        }
    }
}

#[cold]
fn push_decoded(target: &mut String, source: &str) {
    let mut rest = source;
    while let Some(index) = rest.find('_') {
        let (plain, escaped) = rest.split_at(index);
        target.push_str(plain);

        let Some(unit) = escaped_unit(escaped) else {
            target.push('_');
            rest = &escaped[1..];
            continue;
        };

        rest = &escaped[ESCAPE_BYTES..];

        // `_x005F_x000D_` is the text `_x000D_`, so what follows the underscore stays as it is.
        if unit == UNDERSCORE {
            target.push('_');
            let is_literal = escaped_unit(&escaped[ESCAPE_BYTES - 1..]).is_some();
            if is_literal {
                let literal_end = ESCAPE_BYTES - 1;
                target.push_str(&rest[..literal_end]);
                rest = &rest[literal_end..];
            }

            continue;
        }

        let pair = escaped_unit(rest).and_then(|low| surrogate_pair(unit, low));
        if let Some(character) = pair {
            target.push(character);
            rest = &rest[ESCAPE_BYTES..];
        } else {
            let character = char::from_u32(u32::from(unit));
            target.push(character.unwrap_or(char::REPLACEMENT_CHARACTER));
        }
    }

    target.push_str(rest);
}

fn escaped_unit(text: &str) -> Option<u16> {
    match text.as_bytes().first_chunk::<ESCAPE_BYTES>()? {
        [b'_', b'x' | b'X', digits @ .., b'_'] if digits.iter().all(u8::is_ascii_hexdigit) => {
            u16::from_str_radix(&text[2..6], 16).ok()
        }
        _ => None,
    }
}

fn surrogate_pair(high: u16, low: u16) -> Option<char> {
    let mut decoded = char::decode_utf16([high, low]);
    let character = decoded.next()?.ok()?;
    decoded.next().is_none().then_some(character)
}
