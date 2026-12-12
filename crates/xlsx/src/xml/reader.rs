//! A pull tokenizer over an [`Input`]. It holds one window of the part, which
//! slides forward as tokens are taken and grows only when one tag or one run
//! of text is longer than it.
//!
//! It checks what a consumer relies on, for every tag and every run of text,
//! also in what the consumer skips: the part is UTF-8, tags nest and match,
//! names and attributes are well formed, no attribute repeats, every
//! reference resolves, no document type is declared, and the limits on
//! depth, attributes, text and elements hold. Comments and processing
//! instructions are skipped. Names keep their prefix; [`local_name`] drops it.

use crate::convert::{u32_from_usize, u64_from_usize, usize_from_u32, usize_from_u64};
use crate::error::{Error, ErrorKind, Limit, Result, XmlFault};
use crate::io::Input;
use crate::limits::Limits;
use crate::xml::text::{resolved_length, REFERENCE_BYTES_MAX};

const WINDOW_BYTES: usize = 64 * 1024;
const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
const COMMENT_OPEN: &[u8] = b"<!--";
const LITERAL_OPEN: &[u8] = b"<![CDATA[";
/// What follows `<!` in the two declarations no part may hold, in upper case.
const DECLARATIONS: [&[u8]; 2] = [b"DOCTYPE", b"ENTITY"];

/// Bytes of the window, valid until the next token is taken.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Span {
    start: usize,
    end: usize,
}

/// One piece of a part. A self-closing tag gives `Start` and then `End`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Token {
    /// A start tag: its name. [`XmlReader::attributes`] gives its attributes.
    Start { name: Span },
    /// The end of the innermost open element.
    End,
    /// Character data with entity references still in it.
    Text(Span),
    /// A `CDATA` section: its content as written.
    Literal(Span),
    /// The end of the part, after its root element closed.
    Finish,
}

assert_size!(Span, wasm32: 8, native: 16);
assert_size!(Token, wasm32: 12, native: 24);
// The error is one pointer with a niche, so a failed step costs the token nothing.
assert_size!(Result<Token>, wasm32: 12, native: 24);

/// What one look at the window found.
enum Scan {
    Token(Token),
    Skipped,
    Incomplete,
}

/// The limits one start tag is checked against.
#[derive(Debug, Clone, Copy)]
struct TagLimits {
    attributes_max: usize,
    text_bytes_max: u64,
}

/// A start tag read to its end; the indexes count from its `<`.
#[derive(Debug, Clone, Copy)]
struct TagShape {
    name_end: usize,
    /// Where the tag's `>` is.
    end: usize,
    self_closing: bool,
}

/// Where one attribute of the last start tag stands, counted from the tag's `<`.
#[derive(Debug, Clone, Copy)]
struct AttributeSpan {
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

/// An element whose end tag has not come yet.
#[derive(Debug, Clone, Copy)]
struct OpenElement {
    /// Where its name ends in the reader's `open_names`.
    name_end: u32,
    /// The bytes of text directly inside it so far.
    text_bytes: u64,
}

/// Bytes of the longest white space character a tag may hold; see [`wide_space_length`].
const WIDE_SPACE_BYTES: usize = 3;

#[derive(Debug)]
pub(crate) struct XmlReader<I> {
    input: I,
    part: Box<str>,
    window: Vec<u8>,
    start: usize,
    end: usize,
    /// The window's bytes before this index are known to be UTF-8.
    checked_end: usize,
    /// Bytes of the part before the window.
    passed_bytes: u64,
    input_ended: bool,
    /// The names of the open elements, back to back.
    open_names: Vec<u8>,
    open: Vec<OpenElement>,
    /// Whether the last text token holds a reference.
    text_has_reference: bool,
    /// The attributes of the last start tag, and where that tag starts in the window.
    attribute_spans: Vec<AttributeSpan>,
    tag_start: usize,
    /// Elements a reader that builds the part would hold now; see [`Self::release_elements`].
    held_elements: u64,
    end_pending: bool,
    root_closed: bool,
    depth_max: usize,
    elements_max: u64,
    window_bytes_max: usize,
    tag_limits: TagLimits,
}

impl<I: Input> XmlReader<I> {
    /// Reads `part` from `input`; `part` only names the place of an error.
    pub(crate) fn new(input: I, part: &str, limits: &Limits) -> Self {
        let window_bytes_max = usize_from_u64(limits.entry_bytes_max);
        Self {
            input,
            part: part.into(),
            window: vec![0; WINDOW_BYTES.min(window_bytes_max)],
            start: 0,
            end: 0,
            checked_end: 0,
            passed_bytes: 0,
            input_ended: false,
            open_names: Vec::new(),
            open: Vec::new(),
            text_has_reference: false,
            attribute_spans: Vec::new(),
            tag_start: 0,
            held_elements: 0,
            end_pending: false,
            root_closed: false,
            depth_max: usize_from_u32(limits.xml_depth_max),
            elements_max: limits.xml_elements_max,
            window_bytes_max,
            tag_limits: TagLimits {
                attributes_max: usize_from_u32(limits.xml_attributes_max),
                text_bytes_max: limits.xml_text_bytes_max,
            },
        }
    }

    /// The bytes of a span of the last token.
    pub(crate) fn bytes(&self, span: Span) -> &[u8] {
        &self.window[span.start..span.end]
    }

    /// The attributes of the start tag that was the last token, in the tag's order.
    pub(crate) fn attributes(&self) -> Attributes<'_> {
        Attributes {
            tag: &self.window[self.tag_start..],
            spans: self.attribute_spans.iter(),
        }
    }

    /// The number of open elements.
    pub(crate) const fn depth(&self) -> usize {
        self.open.len()
    }

    /// Whether the text token given last holds a reference to resolve.
    pub(crate) const fn text_has_reference(&self) -> bool {
        self.text_has_reference
    }

    /// The elements counted against `Limits::xml_elements_max` so far.
    pub(crate) const fn held_elements(&self) -> u64 {
        self.held_elements
    }

    /// Lets go of the elements counted since `held` was read: a consumer
    /// that streams an element's children calls this after each child, as a
    /// reader that builds the part drops the child it handed on.
    pub(crate) const fn release_elements(&mut self, held: u64) {
        self.held_elements = held;
    }

    /// Passes over the rest of the element whose start tag was the last
    /// token, without building anything of it.
    pub(crate) fn skip_element(&mut self) -> Result<()> {
        let depth = self.depth();
        debug_assert!(depth > 0, "skip_element follows a start tag");
        while depth > 0 && self.depth() >= depth {
            self.next()?;
        }
        Ok(())
    }

    /// Whether an end tag follows the last token directly.
    pub(crate) fn at_end_tag(&self) -> bool {
        self.window[self.start..self.end].starts_with(b"</")
    }

    /// `error`, placed in this part where the reader stands.
    #[cold]
    pub(crate) fn locate(&self, error: Error) -> Error {
        error.within(&self.part, self.passed_bytes + u64_from_usize(self.start))
    }

    /// The next token. Its spans stay valid until the call after.
    pub(crate) fn next(&mut self) -> Result<Token> {
        if self.end_pending {
            self.end_pending = false;
            self.close_element();
            return Ok(Token::End);
        }
        loop {
            match self.scan()? {
                Scan::Token(token) => return Ok(token),
                Scan::Skipped => {}
                Scan::Incomplete => self.fill()?,
            }
        }
    }

    /// Slides the window to its unread bytes, reads more input behind them
    /// and checks that it is UTF-8. Out of line: it runs once per window,
    /// not once per token.
    #[cold]
    #[inline(never)]
    fn fill(&mut self) -> Result<()> {
        if self.input_ended {
            return Err(XmlFault::Truncated.into());
        }
        self.window.copy_within(self.start..self.end, 0);
        self.passed_bytes += u64_from_usize(self.start);
        self.end -= self.start;
        self.checked_end = self.checked_end.saturating_sub(self.start);
        self.start = 0;
        if self.end == self.window.len() {
            if self.window.len() >= self.window_bytes_max {
                return Err(Limit::EntryBytes.into());
            }
            let grown = self
                .window
                .len()
                .saturating_mul(2)
                .min(self.window_bytes_max);
            self.window.resize(grown, 0);
        }
        let count = self.input.read(&mut self.window[self.end..])?;
        self.end += count;
        self.input_ended = count == 0;
        self.check_encoding()
    }

    /// Checks the bytes read since the last call. A character cut by the
    /// window's end is checked with the bytes that follow it.
    fn check_encoding(&mut self) -> Result<()> {
        match std::str::from_utf8(&self.window[self.checked_end..self.end]) {
            Ok(_) => self.checked_end = self.end,
            Err(cut) if cut.error_len().is_none() && !self.input_ended => {
                self.checked_end += cut.valid_up_to();
            }
            Err(_) => return Err(XmlFault::Encoding.into()),
        }
        Ok(())
    }

    fn scan(&mut self) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        if self.passed_bytes == 0 && self.start == 0 {
            if !self.input_ended && unread.len() < BYTE_ORDER_MARK.len() {
                return Ok(Scan::Incomplete);
            }
            if unread.starts_with(BYTE_ORDER_MARK) {
                self.start = BYTE_ORDER_MARK.len();
                return Ok(Scan::Skipped);
            }
        }
        match unread {
            [] if !self.input_ended => Ok(Scan::Incomplete),
            [] if self.root_closed => Ok(Scan::Token(Token::Finish)),
            [] => Err(XmlFault::Truncated.into()),
            [b'<', b'/', ..] => self.scan_end_tag(),
            [b'<', b'?', ..] => self.skip_past(b"?>"),
            [b'<', b'!', ..] => self.scan_declaration(),
            [b'<', _, ..] => self.scan_start_tag(),
            [b'<'] => Ok(Scan::Incomplete),
            [_, ..] => self.scan_text(),
        }
    }

    fn scan_text(&mut self) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        let mut has_reference = false;
        let found = unread.iter().position(|byte| {
            has_reference |= *byte == b'&';
            *byte == b'<'
        });
        let length = match found {
            Some(length) => length,
            None if self.input_ended => unread.len(),
            None => return self.await_text(unread.len()),
        };
        let raw = &unread[..length];
        let bytes = if has_reference {
            resolved_length(raw)?
        } else {
            length
        };
        let blank = self.open.is_empty() && raw.iter().all(|byte| is_space(*byte));
        self.count_text(bytes, blank)?;
        self.text_has_reference = has_reference;
        let span = self.take(length);
        Ok(Scan::Token(Token::Text(span)))
    }

    /// A run of text that does not end in the window: it is read on, unless
    /// it is already longer than any text inside the limit can be written.
    #[cold]
    #[inline(never)]
    fn await_text(&self, length: usize) -> Result<Scan> {
        // Each byte of text is written in at most one reference's bytes.
        let reference_bytes = u64_from_usize(REFERENCE_BYTES_MAX);
        let written_max = self
            .tag_limits
            .text_bytes_max
            .saturating_add(1)
            .saturating_mul(reference_bytes);
        if u64_from_usize(length) > written_max {
            return Err(Limit::XmlTextBytes.into());
        }
        Ok(Scan::Incomplete)
    }

    /// Adds `bytes` of text to the innermost open element. Outside the root
    /// element only white space may stand, which `blank` says the text is.
    #[inline]
    fn count_text(&mut self, bytes: usize, blank: bool) -> Result<()> {
        let Some(innermost) = self.open.last_mut() else {
            return if blank {
                Ok(())
            } else {
                Err(XmlFault::Syntax.into())
            };
        };
        innermost.text_bytes += u64_from_usize(bytes);
        if innermost.text_bytes > self.tag_limits.text_bytes_max {
            return Err(Limit::XmlTextBytes.into());
        }
        Ok(())
    }

    fn scan_start_tag(&mut self) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        let shape = match scan_tag(unread, self.tag_limits, &mut self.attribute_spans) {
            Ok(Some(shape)) => shape,
            Ok(None) => return Ok(Scan::Incomplete),
            Err(error) => return over_limit_in_tag(unread, error),
        };
        if self.root_closed {
            return Err(XmlFault::Syntax.into());
        }
        let name_end = shape.name_end;
        self.held_elements += 1;
        if self.held_elements > self.elements_max {
            return Err(Limit::XmlElements.into());
        }
        // An element without content opens nothing, as in the reader this one replaces.
        if !shape.self_closing && self.depth() >= self.depth_max {
            return Err(Limit::XmlDepth.into());
        }
        self.open_names.extend_from_slice(&unread[1..name_end]);
        self.open.push(OpenElement {
            name_end: u32_from_usize(self.open_names.len()),
            text_bytes: 0,
        });
        self.end_pending = shape.self_closing;

        let tag = self.take(shape.end + 1);
        self.tag_start = tag.start;
        Ok(Scan::Token(Token::Start {
            name: Span {
                start: tag.start + 1,
                end: tag.start + name_end,
            },
        }))
    }

    fn scan_end_tag(&mut self) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        let Some(tag_end) = unread.iter().position(|byte| *byte == b'>') else {
            return Ok(Scan::Incomplete);
        };
        let written = &unread[2..tag_end];
        let name = written[space_length(written)..].trim_ascii_end();
        let open_start = self.open_name_start().ok_or(XmlFault::Mismatch)?;
        if name != &self.open_names[open_start..] {
            return Err(XmlFault::Mismatch.into());
        }
        self.close_element();
        self.take(tag_end + 1);
        Ok(Scan::Token(Token::End))
    }

    /// A comment, a `CDATA` section or a document type declaration.
    #[cold]
    #[inline(never)]
    fn scan_declaration(&mut self) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        if unread.starts_with(COMMENT_OPEN) {
            return self.skip_past(b"-->");
        }
        if unread.starts_with(LITERAL_OPEN) {
            let Some(length) = find(unread, b"]]>") else {
                return Ok(Scan::Incomplete);
            };
            let content = &unread[LITERAL_OPEN.len()..length];
            if holds_declaration(content) {
                return Err(XmlFault::Doctype.into());
            }
            let blank = content.iter().all(|byte| is_space(*byte));
            self.count_text(content.len(), blank)?;
            self.text_has_reference = false;
            let section = self.take(length + 3);
            return Ok(Scan::Token(Token::Literal(Span {
                start: section.start + LITERAL_OPEN.len(),
                end: section.end - 3,
            })));
        }
        if unread.len() < LITERAL_OPEN.len() && !self.input_ended {
            return Ok(Scan::Incomplete);
        }
        // Anything else is a document type declaration or malformed; OOXML allows neither.
        Err(XmlFault::Doctype.into())
    }

    /// Passes over a comment or a processing instruction, which ends with `terminator`.
    #[cold]
    #[inline(never)]
    fn skip_past(&mut self, terminator: &[u8]) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        let Some(length) = find(unread, terminator) else {
            return Ok(Scan::Incomplete);
        };
        if holds_declaration(&unread[..length]) {
            return Err(XmlFault::Doctype.into());
        }
        self.take(length + terminator.len());
        Ok(Scan::Skipped)
    }

    /// Marks the next `length` unread bytes as read.
    const fn take(&mut self, length: usize) -> Span {
        let span = Span {
            start: self.start,
            end: self.start + length,
        };
        self.start = span.end;
        span
    }

    /// Where the innermost open element's name starts in `open_names`.
    fn open_name_start(&self) -> Option<usize> {
        let depth = self.open.len();
        let start = match depth.checked_sub(2) {
            Some(parent) => self.open[parent].name_end,
            None => 0,
        };
        (depth > 0).then_some(usize_from_u32(start))
    }

    fn close_element(&mut self) {
        if let Some(start) = self.open_name_start() {
            self.open_names.truncate(start);
            self.open.pop();
            self.root_closed = self.open.is_empty();
        }
    }
}

/// White space inside a tag and outside the root element.
const fn is_space(byte: u8) -> bool {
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
fn scan_tag(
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
        .any(|span| &unread[span.name_start..span.name_end] == name);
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

/// What a failed start tag means. A limit counts only for a tag that ends:
/// one the part's end cuts is reported as cut, whatever it holds, so a tag
/// over a limit is read on until its end shows or the input ends.
#[cold]
#[inline(never)]
fn over_limit_in_tag(unread: &[u8], error: Error) -> Result<Scan> {
    let mut quote = 0;
    let ends = unread.iter().any(|byte| {
        if quote != 0 {
            quote = if *byte == quote { 0 } else { quote };
            false
        } else if matches!(byte, b'"' | b'\'') {
            quote = *byte;
            false
        } else {
            *byte == b'>'
        }
    });
    if ends || !matches!(error.kind(), ErrorKind::Limit(_)) {
        Err(error)
    } else {
        Ok(Scan::Incomplete)
    }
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
fn space_length(bytes: &[u8]) -> usize {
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
fn holds_declaration(bytes: &[u8]) -> bool {
    bytes.windows(2).enumerate().any(|(index, pair)| {
        pair == b"<!"
            && DECLARATIONS.iter().any(|keyword| {
                bytes[index + 2..]
                    .get(..keyword.len())
                    .is_some_and(|word| word.eq_ignore_ascii_case(keyword))
            })
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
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

/// The attributes of a start tag, as the tokenizer found them when it read the tag.
#[derive(Debug, Clone)]
pub(crate) struct Attributes<'a> {
    tag: &'a [u8],
    spans: std::slice::Iter<'a, AttributeSpan>,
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
