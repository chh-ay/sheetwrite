use std::cell::Cell;
use std::fmt;
use std::ops::Range;

use super::is_space;
use super::text::{check_references, RawText, TextKind};
use crate::error::XmlFault;

/// Excel writes at most a few dozen. [`Asked`] has a bit for each.
const ATTRIBUTES_MAX: usize = 128;
/// The names of all open elements are kept, and the format's own have a few dozen letters.
const NAME_BYTES_MAX: usize = 1024;

/// What the code that got a tag asked for.
#[derive(Debug, Default)]
pub(super) struct Asked {
    /// Most tags have no attribute, or code that goes through all of them. Those need only this.
    may_lack_some: Cell<bool>,
    /// A bit for each attribute, by its place. It counts only while `may_lack_some`.
    attributes: Cell<u128>,
    is_element_unread: Cell<bool>,
}

impl Asked {
    pub(super) fn begin(&self, attribute_count: usize) {
        if attribute_count > 0 {
            self.may_lack_some.set(true);
            self.attributes.set(0);
        }
    }

    /// Whatever is left of the tag, nobody needs to know.
    pub(super) fn settle(&self) {
        self.may_lack_some.set(false);
        self.is_element_unread.set(false);
    }

    pub(super) const fn may_lack_some(&self) -> bool {
        self.may_lack_some.get()
    }

    pub(super) const fn has(&self, index: usize) -> bool {
        self.attributes.get() & (1 << index) != 0
    }

    pub(super) const fn is_element_unread(&self) -> bool {
        self.is_element_unread.get()
    }

    fn add(&self, index: usize) {
        self.attributes.set(self.attributes.get() | (1 << index));
    }

    fn remove(&self, index: usize) {
        let before = if self.may_lack_some.replace(true) {
            self.attributes.get()
        } else {
            u128::MAX
        };
        self.attributes.set(before & !(1 << index));
    }
}

/// A start tag. Names keep their prefix, as in `x:row`. It notes which attributes are asked for;
/// the reader collects the others.
#[derive(Clone, Copy)]
pub struct StartTag<'a> {
    pub(super) tag: &'a [u8],
    pub(super) name_end: usize,
    pub(super) spans: &'a [AttributeSpan],
    pub(super) asked: &'a Asked,
}

#[derive(Debug)]
pub(super) struct AttributeSpan {
    pub(super) name: Range<usize>,
    value: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attribute<'a> {
    pub name: &'a [u8],
    pub value: RawText<'a>,
}

#[derive(Debug, Clone)]
pub struct Attributes<'a> {
    tag: StartTag<'a>,
    index: usize,
}

impl<'a> StartTag<'a> {
    #[must_use]
    pub fn name(self) -> &'a [u8] {
        &self.tag[1..self.name_end]
    }

    pub(crate) const fn byte_count(self) -> usize {
        self.tag.len()
    }

    /// `x` in `<x:row>`, and nothing in `<row>`.
    pub(crate) fn prefix(self) -> &'a [u8] {
        QualifiedName::split(self.name()).prefix
    }

    pub(crate) fn is_self_closing(self) -> bool {
        self.tag.ends_with(b"/>")
    }

    #[must_use]
    pub fn local_name(self) -> &'a [u8] {
        QualifiedName::split(self.name()).local
    }

    /// All of them count as asked for. Give those that the caller doesn't know to
    /// [`Self::set_attribute_unread`].
    #[must_use]
    pub fn attributes(self) -> Attributes<'a> {
        self.asked.may_lack_some.set(false);
        self.each()
    }

    const fn each(self) -> Attributes<'a> {
        Attributes {
            tag: self,
            index: 0,
        }
    }

    /// The value of the attribute written `name`, prefix included.
    #[must_use]
    pub fn attribute(self, name: &[u8]) -> Option<RawText<'a>> {
        self.attribute_where(|written| written == name)
    }

    pub(crate) fn attribute_where(self, is_wanted: impl Fn(&[u8]) -> bool) -> Option<RawText<'a>> {
        let index = self.place_of(is_wanted)?;
        self.asked.add(index);
        let value = self.spans[index].value.clone();
        Some(RawText::new(&self.tag[value], TextKind::Attribute))
    }

    /// For an element that the caller doesn't know.
    pub(crate) fn set_unread(self) {
        self.asked.is_element_unread.set(true);
    }

    #[cold]
    pub(crate) fn set_attribute_unread(self, name: &[u8]) {
        if let Some(index) = self.place_of(|written| written == name) {
            self.asked.remove(index);
        }
    }

    /// For attributes that aren't read on purpose. Say why at the call.
    #[inline]
    pub(crate) fn leave_out(self, names: &[&[u8]]) {
        for (index, attribute) in self.each().enumerate() {
            if names.contains(&attribute.name) {
                self.asked.add(index);
            }
        }
    }

    /// Leaves an attribute out if it says what also holds without it.
    pub(crate) fn leave_out_usual(self, name: &[u8], usual: &[u8]) {
        let mut attributes = self.each();
        let place = attributes
            .position(|attribute| attribute.name == name && attribute.value.bytes() == usual);
        if let Some(index) = place {
            self.asked.add(index);
        }
    }

    fn place_of(self, is_wanted: impl Fn(&[u8]) -> bool) -> Option<usize> {
        self.each().position(|attribute| is_wanted(attribute.name))
    }

    /// The namespace this tag itself declares for its name, as the root of every part does.
    #[must_use]
    pub fn declared_namespace(self) -> Option<RawText<'a>> {
        let prefix = QualifiedName::split(self.name()).prefix;
        self.each()
            .find(|attribute| {
                let declaration = QualifiedName::split(attribute.name);
                if prefix.is_empty() {
                    attribute.name == b"xmlns"
                } else {
                    declaration.prefix == b"xmlns" && declaration.local == prefix
                }
            })
            .map(|attribute| attribute.value)
    }
}

impl fmt::Debug for StartTag<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&String::from_utf8_lossy(self.tag))
    }
}

impl<'a> Iterator for Attributes<'a> {
    type Item = Attribute<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let span = self.tag.spans.get(self.index)?;
        self.index += 1;
        Some(Attribute {
            name: &self.tag.tag[span.name.clone()],
            value: RawText::new(&self.tag.tag[span.value.clone()], TextKind::Attribute),
        })
    }
}

struct QualifiedName<'a> {
    prefix: &'a [u8],
    local: &'a [u8],
}

impl<'a> QualifiedName<'a> {
    fn split(name: &'a [u8]) -> Self {
        let colon = name.iter().position(|byte| *byte == b':');
        Self {
            prefix: &name[..colon.unwrap_or(0)],
            local: &name[colon.map_or(0, |index| index + 1)..],
        }
    }
}

pub(super) struct TagShape {
    pub(super) name_end: usize,
    pub(super) end: usize,
    pub(super) self_closing: bool,
}

/// Reads the start tag at the front of `bytes` and leaves its attributes in `spans`. Gives `None`
/// if `bytes` ends first.
pub(super) fn scan_start_tag(
    bytes: &[u8],
    spans: &mut Vec<AttributeSpan>,
) -> Result<Option<TagShape>, XmlFault> {
    spans.clear();
    let name_end = find_name_end(bytes, 1);
    if name_end == 1 {
        return Err(XmlFault::Syntax);
    }

    if name_end > NAME_BYTES_MAX {
        return Err(XmlFault::Length);
    }

    let mut index = name_end;
    loop {
        let next = skip_space(bytes, index);

        let self_closing = match bytes.get(next) {
            None => return Ok(None),
            Some(b'>') => false,
            Some(b'/') => true,
            Some(_) if next == index => return Err(XmlFault::Syntax),
            Some(_) => {
                let Some(end) = scan_attribute(bytes, next, spans)? else {
                    return Ok(None);
                };

                index = end;
                continue;
            }
        };

        let close = next + usize::from(self_closing);
        return match bytes.get(close) {
            None => Ok(None),
            Some(b'>') => Ok(Some(TagShape {
                name_end,
                end: close + 1,
                self_closing,
            })),
            Some(_) => Err(XmlFault::Syntax),
        };
    }
}

/// Reads the attribute at `start` and gives where it ends, or `None` if `bytes` ends first.
fn scan_attribute(
    bytes: &[u8],
    start: usize,
    spans: &mut Vec<AttributeSpan>,
) -> Result<Option<usize>, XmlFault> {
    let name = start..find_name_end(bytes, start);
    let equals = skip_space(bytes, name.end);

    match bytes.get(equals) {
        None => return Ok(None),
        Some(b'=') if !name.is_empty() => {}
        Some(_) => return Err(XmlFault::Syntax),
    }

    let open = skip_space(bytes, equals + 1);
    let quote = match bytes.get(open) {
        None => return Ok(None),
        Some(quote @ (b'"' | b'\'')) => *quote,
        Some(_) => return Err(XmlFault::Syntax),
    };

    let mut has_reference = false;
    let end = bytes[open + 1..].iter().position(|byte| {
        has_reference |= *byte == b'&';
        *byte == quote || *byte == b'<'
    });
    let Some(length) = end else {
        return Ok(None);
    };

    let value = open + 1..open + 1 + length;
    let repeated =
        |span: &AttributeSpan| same_name(&bytes[span.name.clone()], &bytes[name.clone()]);
    if bytes[value.end] == b'<' || spans.iter().any(repeated) {
        return Err(XmlFault::Syntax);
    }

    if spans.len() == ATTRIBUTES_MAX {
        return Err(XmlFault::Attributes);
    }

    if has_reference {
        check_references(&bytes[value.clone()])?;
    }

    let after = value.end + 1;
    spans.push(AttributeSpan { name, value });
    Ok(Some(after))
}

/// Where the name at `start` ends; `start` itself if none starts there.
fn find_name_end(bytes: &[u8], start: usize) -> usize {
    let starts_name = |byte: &u8| byte.is_ascii_alphabetic() || *byte == b'_' || !byte.is_ascii();
    let continues_name = |byte: &u8| {
        starts_name(byte) || byte.is_ascii_digit() || matches!(byte, b':' | b'-' | b'.')
    };

    if !bytes.get(start).is_some_and(starts_name) {
        return start;
    }

    let end = bytes[start..].iter().position(|byte| !continues_name(byte));
    end.map_or(bytes.len(), |length| start + length)
}

fn skip_space(bytes: &[u8], start: usize) -> usize {
    let end = bytes[start..].iter().position(|byte| !is_space(*byte));
    end.map_or(bytes.len(), |length| start + length)
}

/// Compares byte by byte: names are shorter than a call to compare memory is worth.
#[inline]
pub(super) fn same_name(one: &[u8], other: &[u8]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(left, right)| left == right)
}
