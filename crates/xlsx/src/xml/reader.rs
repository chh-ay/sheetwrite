//! A pull tokenizer over an [`Input`]. It holds one window of the part, which
//! slides forward as tokens are taken and grows only when one tag or one run
//! of text is longer than it.
//!
//! It checks what a consumer relies on, for every tag and every run of text,
//! also in what the consumer skips: the part is UTF-8, tags nest and match,
//! names and attributes are well formed, no attribute repeats, every
//! reference resolves, no document type is declared, and the limits on
//! depth, attributes, text and elements hold. Comments and processing
//! instructions are skipped. Names keep their prefix; `tag::local_name`
//! drops it.

use crate::convert::{u32_from_usize, u64_from_usize, usize_from_u32, usize_from_u64};
use crate::error::{Error, ErrorKind, Limit, Result, XmlFault};
use crate::io::Input;
use crate::limits::Limits;
use crate::xml::tag::{
    holds_declaration, is_space, same_name, scan_tag, space_length, AttributeSpan, Attributes,
    TagLimits,
};
use crate::xml::text::{resolved_length, REFERENCE_BYTES_MAX};

const WINDOW_BYTES: usize = 64 * 1024;
const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
const COMMENT_OPEN: &[u8] = b"<!--";
const LITERAL_OPEN: &[u8] = b"<![CDATA[";

/// What the limits read of elements a caller reads whole: see [`XmlReader::admits`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct ElementsShape {
    /// The elements, the outermost included.
    pub(crate) elements: u64,
    /// The elements opened below the open ones while they are read.
    pub(crate) depth: usize,
    /// The most attributes of one of them.
    pub(crate) attributes: usize,
    /// The longest text or attribute value of one of them.
    pub(crate) text_bytes: u64,
}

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

/// An element whose end tag has not come yet.
#[derive(Debug, Clone, Copy)]
struct OpenElement {
    /// Where its name ends in the reader's `open_names`.
    name_end: u32,
    /// The bytes of text directly inside it so far.
    text_bytes: u64,
}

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
    /// The bytes kept so far, and where in the window the kept bytes not yet copied start.
    kept: Vec<u8>,
    keep_from: Option<usize>,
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
            kept: Vec::new(),
            keep_from: None,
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

    /// Starts or stops keeping the part's bytes as tokens are read from
    /// them, comments and white space included; [`Self::take_kept`] gives
    /// them. What is kept is never more than the part.
    pub(crate) fn keep(&mut self, keeping: bool) {
        self.copy_kept();
        self.keep_from = keeping.then_some(self.start);
    }

    /// Stops keeping after the start tag just read, and closes its element
    /// in what is kept, which so stays well formed without the element's
    /// content.
    pub(crate) fn keep_without_content(&mut self) {
        self.keep(false);
        let name_start = self.open_name_start().filter(|_| !self.end_pending);
        if let Some(start) = name_start {
            self.kept.extend_from_slice(b"</");
            self.kept.extend_from_slice(&self.open_names[start..]);
            self.kept.push(b'>');
        }
    }

    /// A copy of the bytes kept so far, followed by the end tag of the root
    /// element while it is open: well formed when the elements opened after
    /// the root were closed in what is kept, as [`Self::keep_without_content`] does.
    pub(crate) fn kept_with_root_closed(&mut self) -> Vec<u8> {
        self.copy_kept();
        let mut copy = self.kept.clone();
        let root_name_end = self.open.first().map(|root| usize_from_u32(root.name_end));
        if let Some(name) = root_name_end.and_then(|end| self.open_names.get(..end)) {
            copy.extend_from_slice(b"</");
            copy.extend_from_slice(name);
            copy.push(b'>');
        }
        copy
    }

    /// The bytes kept since the last call.
    pub(crate) fn take_kept(&mut self) -> Vec<u8> {
        self.copy_kept();
        std::mem::take(&mut self.kept)
    }

    /// Copies the kept bytes that are still only in the window.
    fn copy_kept(&mut self) {
        if let Some(from) = self.keep_from {
            self.kept.extend_from_slice(&self.window[from..self.start]);
            self.keep_from = Some(self.start);
        }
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

    /// The unread bytes already checked to be UTF-8, for a caller that reads
    /// whole elements from them itself; `None` while a self-closing tag's end
    /// is still to be given.
    pub(crate) fn unread_checked(&self) -> Option<&[u8]> {
        let checked = self.window.get(self.start..self.checked_end)?;
        (!self.end_pending).then_some(checked)
    }

    /// Whether whole elements of `shape` pass every limit [`Self::next`]
    /// would check them against.
    pub(crate) const fn admits(&self, shape: ElementsShape) -> bool {
        self.held_elements + shape.elements <= self.elements_max
            && self.open.len() + shape.depth <= self.depth_max
            && shape.attributes <= self.tag_limits.attributes_max
            && shape.text_bytes <= self.tag_limits.text_bytes_max
    }

    /// Takes the next `length` unread bytes, which hold `elements` whole
    /// elements that the caller read and [`Self::admits`]: what `next` would
    /// have given as their tokens.
    pub(crate) fn take_elements(&mut self, length: usize, elements: u64) {
        debug_assert!(
            self.unread_checked()
                .is_some_and(|unread| length <= unread.len()),
            "whole elements lie in the checked window"
        );
        self.held_elements += elements;
        self.start += length;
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

    /// Reads the rest of the element whose start tag was the last token and
    /// gives its bytes, both tags included. Not while the part is kept
    /// ([`Self::keep`]).
    pub(crate) fn keep_element(&mut self) -> Result<Vec<u8>> {
        debug_assert!(self.keep_from.is_none(), "the part is not kept as a whole");
        self.keep_from = Some(self.tag_start);
        self.skip_element()?;
        self.copy_kept();
        self.keep_from = None;
        Ok(std::mem::take(&mut self.kept))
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
        self.copy_kept();
        self.window.copy_within(self.start..self.end, 0);
        self.passed_bytes += u64_from_usize(self.start);
        self.end -= self.start;
        self.checked_end = self.checked_end.saturating_sub(self.start);
        self.start = 0;
        self.keep_from = self.keep_from.map(|_| 0);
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
                // The mark is not part of the text, so it is not kept.
                self.keep_from = self.keep_from.map(|_| self.start);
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
        if !same_name(name, &self.open_names[open_start..]) {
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

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
