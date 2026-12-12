//! A pull tokenizer over an [`Input`]. It holds one window of the part, which
//! slides forward as tokens are taken and grows only when one tag or one run
//! of text is longer than it, up to `Limits::xml_token_bytes_max`.
//!
//! It checks what a consumer relies on: tags nest and match, the depth is
//! bounded, and no document type is declared. Comments and processing
//! instructions are skipped. Names keep their prefix; [`local_name`] drops it.

use crate::convert::{u32_from_usize, u64_from_usize, usize_from_u32};
use crate::error::{Error, Limit, Result, XmlFault};
use crate::io::Input;
use crate::limits::Limits;

const WINDOW_BYTES: usize = 64 * 1024;
const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
const COMMENT_OPEN: &[u8] = b"<!--";
const LITERAL_OPEN: &[u8] = b"<![CDATA[";

/// Bytes of the window, valid until the next token is taken.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Span {
    start: usize,
    end: usize,
}

/// One piece of a part. A self-closing tag gives `Start` and then `End`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Token {
    /// A start tag: its name, and its attributes as [`attributes`] reads them.
    Start { name: Span, attributes: Span },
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
assert_size!(Token, wasm32: 20, native: 40);
// The error is one pointer with a niche, so a failed step costs the token nothing.
assert_size!(Result<Token>, wasm32: 20, native: 40);

/// What one look at the window found.
enum Scan {
    Token(Token),
    Skipped,
    Incomplete,
}

#[derive(Debug)]
pub(crate) struct XmlReader<I> {
    input: I,
    part: Box<str>,
    window: Vec<u8>,
    start: usize,
    end: usize,
    /// Bytes of the part before the window.
    passed_bytes: u64,
    input_ended: bool,
    /// The names of the open elements, back to back, and where each ends.
    open_names: Vec<u8>,
    open_name_ends: Vec<u32>,
    end_pending: bool,
    root_closed: bool,
    depth_max: usize,
    token_bytes_max: usize,
}

impl<I: Input> XmlReader<I> {
    /// Reads `part` from `input`; `part` only names the place of an error.
    pub(crate) fn new(input: I, part: &str, limits: &Limits) -> Self {
        Self {
            input,
            part: part.into(),
            window: vec![0; WINDOW_BYTES.min(limits.xml_token_bytes_max)],
            start: 0,
            end: 0,
            passed_bytes: 0,
            input_ended: false,
            open_names: Vec::new(),
            open_name_ends: Vec::new(),
            end_pending: false,
            root_closed: false,
            depth_max: usize_from_u32(limits.xml_depth_max),
            token_bytes_max: limits.xml_token_bytes_max,
        }
    }

    /// The bytes of a span of the last token.
    pub(crate) fn bytes(&self, span: Span) -> &[u8] {
        &self.window[span.start..span.end]
    }

    /// The number of open elements.
    pub(crate) const fn depth(&self) -> usize {
        self.open_name_ends.len()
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

    /// Slides the window to its unread bytes and reads more input behind
    /// them. Out of line: it runs once per window, not once per token.
    #[cold]
    #[inline(never)]
    fn fill(&mut self) -> Result<()> {
        if self.input_ended {
            return Err(XmlFault::Truncated.into());
        }
        self.window.copy_within(self.start..self.end, 0);
        self.passed_bytes += u64_from_usize(self.start);
        self.end -= self.start;
        self.start = 0;
        if self.end == self.window.len() {
            if self.window.len() >= self.token_bytes_max {
                return Err(Limit::XmlTokenBytes.into());
            }
            let grown = self
                .window
                .len()
                .saturating_mul(2)
                .min(self.token_bytes_max);
            self.window.resize(grown, 0);
        }
        let count = self.input.read(&mut self.window[self.end..])?;
        self.end += count;
        self.input_ended = count == 0;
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
            [b'<', b'?', ..] => Ok(self.skip_past(b"?>")),
            [b'<', b'!', ..] => self.scan_declaration(),
            [b'<', _, ..] => self.scan_start_tag(),
            [b'<'] => Ok(Scan::Incomplete),
            [_, ..] => Ok(self.scan_text()),
        }
    }

    fn scan_text(&mut self) -> Scan {
        let unread = &self.window[self.start..self.end];
        let length = match unread.iter().position(|byte| *byte == b'<') {
            Some(length) => length,
            None if self.input_ended => unread.len(),
            None => return Scan::Incomplete,
        };
        let span = self.take(length);
        Scan::Token(Token::Text(span))
    }

    fn scan_start_tag(&mut self) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        let Some(tag_end) = tag_end(unread) else {
            return Ok(Scan::Incomplete);
        };
        let self_closing = unread[tag_end - 1] == b'/';
        let content_end = if self_closing { tag_end - 1 } else { tag_end };
        let name_end = unread[..content_end]
            .iter()
            .position(u8::is_ascii_whitespace)
            .unwrap_or(content_end);
        if name_end == 1 || self.root_closed {
            return Err(XmlFault::Syntax.into());
        }
        if self.depth() >= self.depth_max {
            return Err(Limit::XmlDepth.into());
        }
        self.open_names.extend_from_slice(&unread[1..name_end]);
        self.open_name_ends
            .push(u32_from_usize(self.open_names.len()));
        self.end_pending = self_closing;

        let tag = self.take(tag_end + 1);
        Ok(Scan::Token(Token::Start {
            name: Span {
                start: tag.start + 1,
                end: tag.start + name_end,
            },
            attributes: Span {
                start: tag.start + name_end,
                end: tag.start + content_end,
            },
        }))
    }

    fn scan_end_tag(&mut self) -> Result<Scan> {
        let unread = &self.window[self.start..self.end];
        let Some(tag_end) = unread.iter().position(|byte| *byte == b'>') else {
            return Ok(Scan::Incomplete);
        };
        let name = unread[2..tag_end].trim_ascii_end();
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
            return Ok(self.skip_past(b"-->"));
        }
        if unread.starts_with(LITERAL_OPEN) {
            let Some(length) = find(unread, b"]]>") else {
                return Ok(Scan::Incomplete);
            };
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

    fn skip_past(&mut self, terminator: &[u8]) -> Scan {
        match find(&self.window[self.start..self.end], terminator) {
            Some(length) => {
                self.take(length + terminator.len());
                Scan::Skipped
            }
            None => Scan::Incomplete,
        }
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
        let depth = self.open_name_ends.len();
        let start = match depth.checked_sub(2) {
            Some(parent) => self.open_name_ends[parent],
            None => 0,
        };
        (depth > 0).then_some(usize_from_u32(start))
    }

    fn close_element(&mut self) {
        if let Some(start) = self.open_name_start() {
            self.open_names.truncate(start);
            self.open_name_ends.pop();
            self.root_closed = self.open_name_ends.is_empty();
        }
    }
}

/// The index of the `>` that ends the start tag at the front of `unread`,
/// which is not one inside a quoted attribute value.
fn tag_end(unread: &[u8]) -> Option<usize> {
    let mut quote = 0;
    for (index, byte) in unread.iter().enumerate() {
        if quote != 0 {
            if *byte == quote {
                quote = 0;
            }
        } else if matches!(byte, b'"' | b'\'') {
            quote = *byte;
        } else if *byte == b'>' {
            return Some(index);
        } else {
            // Any other byte belongs to the name or to an attribute.
        }
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Whether a start tag declares one of `namespaces` for its own prefix, as a
/// part's root element must.
pub(crate) fn declares_namespace(name: &[u8], raw_attributes: &[u8], namespaces: &[&[u8]]) -> bool {
    let prefix = name
        .iter()
        .position(|byte| *byte == b':')
        .map(|colon| &name[..colon]);
    attributes(raw_attributes)
        .flatten()
        .any(|(attribute, value)| {
            let declared = match attribute.strip_prefix(b"xmlns") {
                Some([]) => None,
                Some([b':', declared @ ..]) => Some(declared),
                Some(_) | None => return false,
            };
            declared == prefix && namespaces.contains(&value)
        })
}

/// A qualified name without its namespace prefix: `c` for `x:c`.
pub(crate) fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().position(|byte| *byte == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    }
}

/// The attributes of a start tag as (qualified name, raw value) pairs; a
/// value still holds its entity references.
pub(crate) const fn attributes(raw: &[u8]) -> Attributes<'_> {
    Attributes { rest: raw }
}

pub(crate) struct Attributes<'a> {
    rest: &'a [u8],
}

/// An attribute's qualified name and its raw value.
type Attribute<'a> = (&'a [u8], &'a [u8]);

impl<'a> Iterator for Attributes<'a> {
    type Item = Result<Attribute<'a>, XmlFault>;

    fn next(&mut self) -> Option<Self::Item> {
        let rest = self.rest.trim_ascii_start();
        if rest.is_empty() {
            return None;
        }
        // A malformed attribute ends the iteration after its error.
        self.rest = &[];
        Some(self.take_attribute(rest).ok_or(XmlFault::Syntax))
    }
}

impl<'a> Attributes<'a> {
    /// Takes the attribute at the front of `rest` and keeps what follows it.
    fn take_attribute(&mut self, rest: &'a [u8]) -> Option<Attribute<'a>> {
        let equals = rest.iter().position(|byte| *byte == b'=')?;
        let name = rest[..equals].trim_ascii_end();
        let quoted = rest[equals + 1..].trim_ascii_start();
        let (quote, after_quote) = quoted.split_first()?;
        let length = after_quote.iter().position(|byte| byte == quote)?;
        self.rest = &after_quote[length + 1..];
        let well_formed = matches!(quote, b'"' | b'\'') && !name.is_empty();
        well_formed.then_some((name, &after_quote[..length]))
    }
}
