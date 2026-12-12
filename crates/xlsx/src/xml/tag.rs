//! One start tag: its name and attributes read in a single pass, with the
//! checks the tokenizer makes of every tag, and the white space and names a
//! tag may hold.

use crate::convert::u64_from_usize;
use crate::error::{Limit, Result, XmlFault};
use crate::xml::text::resolved_length;

/// What follows `<!` in the two declarations no part may hold, in upper case.
const DECLARATIONS: [&[u8]; 2] = [b"DOCTYPE", b"ENTITY"];
/// Bytes of the longest white space character a tag may hold; see [`wide_space_length`].
const WIDE_SPACE_BYTES: usize = 3;

/// The limits one start tag is checked against.
#[derive(Debug, Clone, Copy)]
pub(super) struct TagLimits {
    /// `Limits::xml_attributes_max`.
    pub(super) attributes_max: usize,
    /// `Limits::xml_text_bytes_max`.
    pub(super) text_bytes_max: u64,
}

/// A start tag read to its end; the indexes count from its `<`.
#[derive(Debug, Clone, Copy)]
pub(super) struct TagShape {
    /// Where the tag's name ends.
    pub(super) name_end: usize,
    /// Where the tag's `>` is.
    pub(super) end: usize,
    /// Whether the tag closes its own element.
    pub(super) self_closing: bool,
}

/// Where one attribute of the last start tag stands, counted from the tag's `<`.
#[derive(Debug, Clone, Copy)]
pub(super) struct AttributeSpan {
    name_start: usize,
    name_end: usize,
    value_start: usize,
    value_end: usize,
    has_reference: bool,
}

/// One attribute of a start tag.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Attribute<'a> {
    /// The qualified name.
    pub(crate) name: &'a [u8],
    /// The value as written; `has_reference` says whether it holds a reference to resolve.
    pub(crate) value: &'a [u8],
    pub(crate) has_reference: bool,
}

/// The attributes of a start tag, as the tokenizer found them when it read the tag.
#[derive(Debug, Clone)]
pub(crate) struct Attributes<'a> {
    /// The window from the tag's `<` on.
    pub(super) tag: &'a [u8],
    pub(super) spans: std::slice::Iter<'a, AttributeSpan>,
}

impl<'a> Iterator for Attributes<'a> {
    type Item = Attribute<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let span = self.spans.next()?;
        Some(Attribute {
            name: &self.tag[span.name_start..span.name_end],
            value: &self.tag[span.value_start..span.value_end],
            has_reference: span.has_reference,
        })
    }
}

/// White space inside a tag and outside the root element.
pub(super) const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

/// The bytes of the white space character outside ASCII at the front of
/// `bytes`, or 0. XML allows none in a tag; the reader this one replaces
/// passes over every character JavaScript calls white space, so this one does.
#[cold]
#[inline(never)]
const fn wide_space_length(bytes: &[u8]) -> usize {
    match bytes {
        [0xC2, 0xA0, ..] => 2,
        [0xE1, 0x9A, 0x80, ..]
        | [0xE2, 0x80, 0x80..=0x8A | 0xA8 | 0xA9 | 0xAF, ..]
        | [0xE2, 0x81, 0x9F, ..]
        | [0xE3, 0x80, 0x80, ..]
        | [0xEF, 0xBB, 0xBF, ..] => 3,
        _ => 0,
    }
}

/// The bytes at the front of `bytes` that spell a name: a letter or `_`,
/// then letters, digits and `_.:-`. The reader this one replaces accepts
/// these names only, so a part in another alphabet is refused by both.
fn name_length(bytes: &[u8]) -> usize {
    let starts = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_');
    if !starts {
        return 0;
    }
    bytes
        .iter()
        .position(|byte| {
            !(byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-'))
        })
        .unwrap_or(bytes.len())
}

/// Reads the start tag at the front of `unread` in one pass, or gives `None`
/// when the window ends before the tag does. Each attribute is a name, `=`
/// and a quoted value whose references resolve; no name repeats; the limits
/// hold. The attributes are left in `spans`.
pub(super) fn scan_tag(
    unread: &[u8],
    limits: TagLimits,
    spans: &mut Vec<AttributeSpan>,
) -> Result<Option<TagShape>> {
    spans.clear();
    let name_end = 1 + name_length(&unread[1..]);
    if name_end == 1 {
        return Err(XmlFault::Syntax.into());
    }
    let mut index = name_end;
    loop {
        index += space_length(&unread[index..]);
        let self_closing = match unread.get(index) {
            None => return Ok(None),
            Some(b'>') => false,
            Some(b'/') => true,
            Some(_) => {
                let Some(next) = scan_attribute(unread, index, limits, spans)? else {
                    return Ok(None);
                };
                index = next;
                continue;
            }
        };
        // After the slash of an element without content only white space may stand.
        let after_slash = index + usize::from(self_closing);
        let end = after_slash + space_length(&unread[after_slash..]);
        return match unread.get(end) {
            None => Ok(None),
            Some(b'>') => Ok(Some(TagShape {
                name_end,
                end,
                self_closing,
            })),
            Some(_) => misplaced(unread, end).map(|_| None),
        };
    }
}

/// Reads the attribute at `start` and records it; gives where the next one
/// may start, or `None` when the window ends first.
#[inline]
fn scan_attribute(
    unread: &[u8],
    start: usize,
    limits: TagLimits,
    spans: &mut Vec<AttributeSpan>,
) -> Result<Option<usize>> {
    let name_end = start + name_length(&unread[start..]);
    let equals = name_end + space_length(&unread[name_end..]);
    match unread.get(equals) {
        None => return Ok(None),
        Some(b'=') if name_end > start => {}
        Some(_) => return misplaced(unread, equals),
    }
    let quote_at = equals + 1 + space_length(&unread[equals + 1..]);
    let quote = match unread.get(quote_at) {
        None => return Ok(None),
        Some(quote @ (b'"' | b'\'')) => *quote,
        Some(_) => return misplaced(unread, quote_at),
    };
    let value_start = quote_at + 1;
    let mut marked = false;
    let closing = unread[value_start..].iter().position(|byte| {
        marked |= matches!(byte, b'&' | b'<');
        *byte == quote
    });
    let Some(length) = closing else {
        return Ok(None);
    };
    let value_end = value_start + length;
    let name = &unread[start..name_end];
    let repeated = spans
        .iter()
        .any(|span| same_name(&unread[span.name_start..span.name_end], name));
    if repeated {
        return Err(XmlFault::Syntax.into());
    }
    if spans.len() >= limits.attributes_max {
        return Err(Limit::XmlAttributes.into());
    }
    let value = &unread[value_start..value_end];
    let bytes = if marked {
        marked_value_length(value)?
    } else {
        length
    };
    if u64_from_usize(bytes) > limits.text_bytes_max {
        return Err(Limit::XmlTextBytes.into());
    }
    spans.push(AttributeSpan {
        name_start: start,
        name_end,
        value_start,
        value_end,
        has_reference: marked,
    });
    Ok(Some(value_end + 1))
}

/// Whether two names are the same, compared byte by byte: a name is a few
/// bytes, fewer than a call to compare memory costs.
#[inline]
pub(super) fn same_name(one: &[u8], other: &[u8]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(left, right)| left == right)
}

/// A byte that fits nowhere in a tag: a fault, unless it may be the first
/// byte of a white space character that the window's end cuts.
#[cold]
#[inline(never)]
fn misplaced(unread: &[u8], index: usize) -> Result<Option<usize>> {
    let cut = !unread[index].is_ascii() && unread.len() - index < WIDE_SPACE_BYTES;
    if cut {
        Ok(None)
    } else {
        Err(XmlFault::Syntax.into())
    }
}

/// The number of white space bytes at the front of `bytes`.
pub(super) fn space_length(bytes: &[u8]) -> usize {
    let mut length = 0;
    loop {
        match bytes.get(length) {
            Some(byte) if is_space(*byte) => length += 1,
            Some(byte) if !byte.is_ascii() => match wide_space_length(&bytes[length..]) {
                0 => return length,
                wide => length += wide,
            },
            Some(_) | None => return length,
        }
    }
}

/// The bytes of an attribute value that holds a reference or a `<`, once its
/// references are resolved: most values hold neither.
#[cold]
#[inline(never)]
fn marked_value_length(value: &[u8]) -> Result<usize> {
    if holds_declaration(value) {
        return Err(XmlFault::Doctype.into());
    }
    Ok(resolved_length(value)?)
}

/// Whether `bytes` holds `<!DOCTYPE` or `<!ENTITY` in any case. No part may,
/// also not inside a comment, a `CDATA` section or an attribute value.
pub(super) fn holds_declaration(bytes: &[u8]) -> bool {
    bytes.windows(2).enumerate().any(|(index, pair)| {
        pair == b"<!"
            && DECLARATIONS.iter().any(|keyword| {
                bytes[index + 2..]
                    .get(..keyword.len())
                    .is_some_and(|word| word.eq_ignore_ascii_case(keyword))
            })
    })
}

/// Whether a start tag declares one of `namespaces` for its own prefix, as a
/// part's root element must.
pub(crate) fn declares_namespace(
    name: &[u8],
    mut attributes: Attributes<'_>,
    namespaces: &[&[u8]],
) -> bool {
    let prefix = name
        .iter()
        .position(|byte| *byte == b':')
        .map(|colon| &name[..colon]);
    attributes.any(|attribute| {
        let declared = match attribute.name.strip_prefix(b"xmlns") {
            Some([]) => None,
            Some([b':', declared @ ..]) => Some(declared),
            Some(_) | None => return false,
        };
        declared == prefix && namespaces.contains(&attribute.value)
    })
}

/// A qualified name without its namespace prefix: `c` for `x:c`.
pub(crate) fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().position(|byte| *byte == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    }
}
