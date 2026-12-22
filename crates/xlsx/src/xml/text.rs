use std::borrow::Cow;

use crate::error::XmlFault;

/// From `&` to `;`. Long enough for a character number padded with zeros.
const REFERENCE_BYTES_MAX: usize = 32;

/// Text as the file has it, with its references already checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawText<'a> {
    bytes: &'a [u8],
    kind: TextKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextKind {
    Content,
    Attribute,
    /// A `CDATA` section, where `&` is an ordinary character.
    Literal,
}

impl<'a> RawText<'a> {
    pub(super) const fn new(bytes: &'a [u8], kind: TextKind) -> Self {
        Self { bytes, kind }
    }

    /// The bytes between the markup, with references such as `&amp;` unresolved.
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// The text it stands for: references resolved, and line ends as XML reads them, `\n` in
    /// content and a space in an attribute.
    #[must_use]
    pub fn decode(self) -> Cow<'a, str> {
        let text = String::from_utf8_lossy(self.bytes);
        if self.bytes.iter().any(|byte| self.kind.changes(*byte)) {
            Cow::Owned(self.kind.decode(&text))
        } else {
            text
        }
    }
}

impl TextKind {
    const fn changes(self, byte: u8) -> bool {
        match self {
            Self::Content => matches!(byte, b'&' | b'\r'),
            Self::Attribute => matches!(byte, b'&' | b'\r' | b'\n' | b'\t'),
            Self::Literal => byte == b'\r',
        }
    }

    #[cold]
    fn decode(self, text: &str) -> String {
        let mut decoded = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(index) = rest.bytes().position(|byte| self.changes(byte)) {
            let (plain, special) = rest.split_at(index);
            decoded.push_str(plain);
            if let Ok(reference) = Reference::split(special) {
                decoded.push(reference.character);
                rest = reference.after;
                continue;
            }
            decoded.push(if self == Self::Attribute { ' ' } else { '\n' });
            rest = special
                .strip_prefix("\r\n")
                .unwrap_or_else(|| &special[1..]);
        }
        decoded.push_str(rest);
        decoded
    }
}

/// Fails for a reference in `raw` that [`RawText::decode`] could not resolve.
#[cold]
pub(super) fn check_references(raw: &[u8]) -> Result<(), XmlFault> {
    let mut rest = std::str::from_utf8(raw).map_err(|_error| XmlFault::Encoding)?;
    while let Some(index) = rest.find('&') {
        rest = Reference::split(&rest[index..])?.after;
    }
    Ok(())
}

struct Reference<'a> {
    character: char,
    after: &'a str,
}

impl<'a> Reference<'a> {
    /// The reference at the start of `text`.
    fn split(text: &'a str) -> Result<Self, XmlFault> {
        let reference = text.strip_prefix('&').ok_or(XmlFault::Reference)?;
        let (name, after) = reference.split_once(';').ok_or(XmlFault::Reference)?;
        let character = match name {
            _ if name.len() > REFERENCE_BYTES_MAX - 2 => None,
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix('#').and_then(numbered_character),
        };
        Ok(Self {
            character: character.ok_or(XmlFault::Reference)?,
            after,
        })
    }
}

/// The character `number` names, `65` or `x41`, if XML allows it.
fn numbered_character(number: &str) -> Option<char> {
    let (digits, radix) = match number.strip_prefix(['x', 'X']) {
        Some(digits) => (digits, 16),
        None => (number, 10),
    };
    if digits.starts_with('+') {
        return None;
    }
    let character = char::from_u32(u32::from_str_radix(digits, radix).ok()?)?;
    is_allowed(character).then_some(character)
}

const fn is_allowed(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r' | ' '..='\u{fffd}' | '\u{10000}'..)
}

/// Appends `text` so that it reads back the same, in content and in an attribute. A character XML
/// cannot hold becomes U+FFFD.
pub(crate) fn push_escaped(xml: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\t' => xml.push_str("&#9;"),
            '\n' => xml.push_str("&#10;"),
            '\r' => xml.push_str("&#13;"),
            _ if is_allowed(character) => xml.push(character),
            _ => xml.push(char::REPLACEMENT_CHARACTER),
        }
    }
}
