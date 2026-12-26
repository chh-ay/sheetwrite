use std::fmt;
use std::ops::Range;

use super::is_space;
use super::tag::{same_name, scan_start_tag, Asked, AttributeSpan, StartTag};
use super::text::{check_references, RawText, TextKind};
use super::unread::Unread;
use crate::error::{Error, Result, XmlFault};
use crate::input::Input;
use sheetwrite_base::number_conversion::u64_from_usize;

const WINDOW_BYTES: usize = 64 * 1024;
/// The longest tag or run of text. A query's packed data is one run of megabytes.
const TOKEN_BYTES_MAX: usize = 16 * 1024 * 1024;
const DEPTH_MAX: usize = 64;

const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
const COMMENT_OPEN: &[u8] = b"<!--";
const LITERAL_OPEN: &[u8] = b"<![CDATA[";
const LITERAL_CLOSE: &[u8] = b"]]>";

/// A piece of a part. Comments, processing instructions and white space around the root element
/// are left out.
#[derive(Debug, Clone, Copy)]
pub enum Token<'a> {
    Start(StartTag<'a>),
    /// The innermost open element ends. A self-closing tag gives `Start`, then `End`.
    End,
    Text(RawText<'a>),
    Finish,
}

/// Reads a part token by token, holding one window of it. It checks every tag and reference, also
/// those a caller passes over.
pub struct XmlReader<I> {
    input: I,
    part: String,
    window: Vec<u8>,
    unread: Range<usize>,
    /// The window is known to be UTF-8 up to here.
    checked_end: usize,
    passed_bytes: u64,
    input_ended: bool,
    phase: Phase,
    open_names: Vec<u8>,
    open_name_ends: Vec<usize>,
    attributes: Vec<AttributeSpan>,
    /// Where the tag given last starts, and which of its attributes were asked for.
    tag_start: usize,
    asked: Asked,
    /// `None` when nobody wants to know.
    left_over: Option<Unread>,
    markup: Markup,
}

#[derive(Default)]
struct Markup {
    bytes: Vec<u8>,
    /// How many elements can be open around a tag or text that is copied. 0 copies nothing.
    depth_max: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Nothing is read, so a byte order mark may come.
    Start,
    Content,
    SelfClosed,
    AfterRoot,
}

/// A [`Token`] by its place in the window, so it can outlive a move of the reader.
enum Found {
    Start { tag: Range<usize>, name_end: usize },
    End,
    Text(Range<usize>, TextKind),
    Finish,
}

enum Scan {
    Found(Found),
    Skipped,
    /// The window ends before the token does.
    Incomplete,
}

impl<I: Input> XmlReader<I> {
    pub fn new(input: I, part: &str) -> Self {
        Self {
            input,
            part: part.to_owned(),
            window: vec![0; WINDOW_BYTES],
            unread: 0..0,
            checked_end: 0,
            passed_bytes: 0,
            input_ended: false,
            phase: Phase::Start,
            open_names: Vec::new(),
            open_name_ends: Vec::new(),
            attributes: Vec::new(),
            tag_start: 0,
            asked: Asked::default(),
            left_over: None,
            markup: Markup::default(),
        }
    }

    /// Collects from now on what no code asks for, for [`Self::take_unread`].
    pub(crate) fn collect_unread(&mut self) {
        self.left_over = Some(Unread::default());
    }

    pub(crate) fn take_unread(&mut self) -> Unread {
        self.left_over.take().unwrap_or_default()
    }

    /// Copies all that is read from now on, for [`Self::take_markup`].
    pub(crate) const fn keep_markup(&mut self) {
        self.markup.depth_max = usize::MAX;
    }

    /// Copies nothing inside the element whose start tag was given last, until
    /// [`Self::keep_markup`] is called again after its end.
    pub(crate) const fn leave_out_content(&mut self) {
        if self.markup.depth_max > 0 {
            self.markup.depth_max = self.open_name_ends.len();
        }
    }

    pub(crate) fn take_markup(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.markup.bytes)
    }

    /// How many bytes of the part the tokens so far cover.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.passed_bytes + u64_from_usize(self.unread.start)
    }

    #[cold]
    pub(crate) fn locate(&self, fault: impl Into<Error>) -> Error {
        fault.into().at(&self.part, Some(self.offset()))
    }

    pub fn next_token(&mut self) -> Result<Token<'_>> {
        if self.asked.may_lack_some() {
            self.collect_attributes();
        }

        let found = match self.find_token() {
            Ok(found) => found,
            Err(error) => return Err(self.locate(error)),
        };

        Ok(match found {
            Found::Start { tag, name_end } => {
                self.tag_start = tag.start;
                if self.left_over.is_some() {
                    self.asked.begin(self.attributes.len());
                }

                Token::Start(StartTag {
                    tag: &self.window[tag],
                    name_end,
                    spans: &self.attributes,
                    asked: &self.asked,
                })
            }
            Found::End => Token::End,
            Found::Text(span, kind) => Token::Text(RawText::new(&self.window[span], kind)),
            Found::Finish => Token::Finish,
        })
    }

    #[inline(never)]
    fn collect_attributes(&mut self) {
        let element = &self.open_names[self.innermost_name_start()..];
        if let Some(left_over) = &mut self.left_over {
            let tag = &self.window[self.tag_start..];
            let attributes = self.attributes.iter().enumerate();
            for (_, span) in attributes.filter(|(index, _)| !self.asked.has(*index)) {
                left_over.add_attribute(element, &tag[span.name.clone()]);
            }
        }
        self.asked.settle();
    }

    /// Goes to the end of the element whose start tag was given last and read. Elements inside it
    /// are collected as unread.
    pub(crate) fn finish_element(&mut self) -> Result<()> {
        if self.asked.is_element_unread() {
            return self.skip_unread();
        }

        loop {
            match self.next_token()? {
                Token::Start(_) => self.skip_unread()?,
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }

    /// Passes over the element whose start tag was given last, and collects it as unread.
    pub(crate) fn skip_unread(&mut self) -> Result<()> {
        if let Some(left_over) = &mut self.left_over {
            let name_start = match self.open_name_ends[..] {
                [.., parent_end, _] => parent_end,
                [_] | [] => 0,
            };
            let parent_start = match self.open_name_ends[..] {
                [.., before, _, _] => before,
                [_, _] | [_] | [] => 0,
            };
            let parent = &self.open_names[parent_start..name_start];
            left_over.add_element(parent, &self.open_names[name_start..]);
        }

        self.leave_out()
    }

    /// Passes over the element whose start tag was given last, and collects nothing of it. Say why
    /// at the call.
    pub fn leave_out(&mut self) -> Result<()> {
        self.asked.settle();
        let depth = self.open_name_ends.len();
        while self.open_name_ends.len() >= depth {
            if let Err(error) = self.find_token() {
                return Err(self.locate(error));
            }
        }

        Ok(())
    }

    /// Appends the text of the element whose start tag was given last, up to its end tag.
    pub(crate) fn read_text(&mut self, target: &mut String) -> Result<()> {
        loop {
            match self.next_token()? {
                Token::Text(text) => target.push_str(&text.decode()),
                Token::Start(_) => self.skip_unread()?,
                Token::End | Token::Finish => return Ok(()),
            }
        }
    }

    fn find_token(&mut self) -> Result<Found> {
        if self.phase == Phase::SelfClosed {
            self.close_element();
            return Ok(Found::End);
        }

        loop {
            match self.scan()? {
                Scan::Found(found) => return Ok(found),
                Scan::Skipped => {}
                Scan::Incomplete => self.fill()?,
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn fill(&mut self) -> Result<()> {
        if self.input_ended {
            return Err(XmlFault::Truncated.into());
        }

        let passed = self.unread.start;
        self.window.copy_within(self.unread.clone(), 0);
        self.passed_bytes += u64_from_usize(passed);
        self.unread = 0..self.unread.end - passed;
        self.checked_end -= passed;

        if self.unread.end == self.window.len() {
            if self.window.len() >= TOKEN_BYTES_MAX {
                return Err(XmlFault::Length.into());
            }

            self.window.resize(self.window.len() * 2, 0);
        }

        while self.unread.end < self.window.len() && !self.input_ended {
            let count = self.input.read(&mut self.window[self.unread.end..])?;
            self.unread.end += count;
            self.input_ended = count == 0;
        }

        self.check_encoding()
    }

    fn check_encoding(&mut self) -> Result<()> {
        match std::str::from_utf8(&self.window[self.checked_end..self.unread.end]) {
            Ok(_) => self.checked_end = self.unread.end,
            // The window's end cuts a character; the next fill completes it.
            Err(cut) if cut.error_len().is_none() && !self.input_ended => {
                self.checked_end += cut.valid_up_to();
            }
            Err(_) => return Err(XmlFault::Encoding.into()),
        }

        Ok(())
    }

    fn scan(&mut self) -> Result<Scan> {
        let unread = &self.window[self.unread.start..self.checked_end];
        match unread {
            [] if !self.input_ended => Ok(Scan::Incomplete),
            [] if self.phase == Phase::AfterRoot => Ok(Scan::Found(Found::Finish)),
            [] => Err(XmlFault::Truncated.into()),
            _ if self.phase == Phase::Start => {
                self.phase = Phase::Content;
                if unread.starts_with(BYTE_ORDER_MARK) {
                    self.take(BYTE_ORDER_MARK.len());
                }

                Ok(Scan::Skipped)
            }
            [b'<'] => Ok(Scan::Incomplete),
            [b'<', b'/', ..] => self.scan_end_tag(),
            [b'<', b'?', ..] => Ok(self.skip_past(2, b"?>")),
            [b'<', b'!', ..] => self.scan_declaration(),
            [b'<', ..] => self.scan_start_tag(),
            [_, ..] => self.scan_text(),
        }
    }

    fn scan_text(&mut self) -> Result<Scan> {
        let unread = &self.window[self.unread.start..self.checked_end];
        let mut has_reference = false;
        let end = unread.iter().position(|byte| {
            has_reference |= *byte == b'&';
            *byte == b'<'
        });

        let length = match end {
            Some(length) => length,
            None if self.input_ended => unread.len(),
            None => return Ok(Scan::Incomplete),
        };

        let raw = &unread[..length];
        if self.open_name_ends.is_empty() {
            if !raw.iter().all(|byte| is_space(*byte)) {
                return Err(XmlFault::Syntax.into());
            }

            self.take(length);
            return Ok(Scan::Skipped);
        }

        if has_reference {
            check_references(raw)?;
        }

        let span = self.take(length);
        Ok(Scan::Found(Found::Text(span, TextKind::Content)))
    }

    fn scan_start_tag(&mut self) -> Result<Scan> {
        let unread = &self.window[self.unread.start..self.checked_end];
        let Some(shape) = scan_start_tag(unread, &mut self.attributes)? else {
            return Ok(Scan::Incomplete);
        };

        if self.phase == Phase::AfterRoot {
            return Err(XmlFault::Syntax.into());
        }

        if self.open_name_ends.len() == DEPTH_MAX {
            return Err(XmlFault::Depth.into());
        }

        self.open_names
            .extend_from_slice(&unread[1..shape.name_end]);
        self.open_name_ends.push(self.open_names.len());

        if shape.self_closing {
            self.phase = Phase::SelfClosed;
        }

        let tag = self.take(shape.end);
        Ok(Scan::Found(Found::Start {
            tag,
            name_end: shape.name_end,
        }))
    }

    fn scan_end_tag(&mut self) -> Result<Scan> {
        let unread = &self.window[self.unread.start..self.checked_end];
        let Some(close) = unread.iter().position(|byte| *byte == b'>') else {
            return Ok(Scan::Incomplete);
        };

        let name = &unread[2..close];
        let innermost = &self.open_names[self.innermost_name_start()..];
        let matches = !innermost.is_empty()
            && (same_name(name, innermost) || same_name(trim_space_end(name), innermost));
        if !matches {
            return Err(XmlFault::Mismatch.into());
        }

        // The end tag still belongs to the element.
        self.take(close + 1);
        self.close_element();
        Ok(Scan::Found(Found::End))
    }

    #[cold]
    #[inline(never)]
    fn scan_declaration(&mut self) -> Result<Scan> {
        let unread = &self.window[self.unread.start..self.checked_end];
        if unread.starts_with(COMMENT_OPEN) {
            return Ok(self.skip_past(COMMENT_OPEN.len(), b"-->"));
        }

        if unread.starts_with(LITERAL_OPEN) {
            return self.scan_literal();
        }

        if COMMENT_OPEN.starts_with(unread) || LITERAL_OPEN.starts_with(unread) {
            return Ok(Scan::Incomplete);
        }

        Err(XmlFault::Doctype.into())
    }

    fn scan_literal(&mut self) -> Result<Scan> {
        if self.open_name_ends.is_empty() {
            return Err(XmlFault::Syntax.into());
        }

        let unread = &self.window[self.unread.start..self.checked_end];
        let Some(length) = find(&unread[LITERAL_OPEN.len()..], LITERAL_CLOSE) else {
            return Ok(Scan::Incomplete);
        };

        self.take(LITERAL_OPEN.len());
        let content = self.take(length);
        self.take(LITERAL_CLOSE.len());
        Ok(Scan::Found(Found::Text(content, TextKind::Literal)))
    }

    /// Passes over markup that opens with `open_bytes` bytes and ends with `close`.
    #[cold]
    #[inline(never)]
    fn skip_past(&mut self, open_bytes: usize, close: &[u8]) -> Scan {
        let unread = &self.window[self.unread.start..self.checked_end];
        let Some(length) = find(&unread[open_bytes..], close) else {
            return Scan::Incomplete;
        };

        self.take(open_bytes + length + close.len());
        Scan::Skipped
    }

    fn take(&mut self, length: usize) -> Range<usize> {
        let start = self.unread.start;
        self.unread.start += length;
        let taken = start..self.unread.start;
        if self.open_name_ends.len() <= self.markup.depth_max && self.markup.depth_max > 0 {
            self.markup
                .bytes
                .extend_from_slice(&self.window[taken.clone()]);
        }

        taken
    }

    fn innermost_name_start(&self) -> usize {
        match self.open_name_ends[..] {
            [.., parent_end, _] => parent_end,
            [_] | [] => 0,
        }
    }

    fn close_element(&mut self) {
        self.open_names.truncate(self.innermost_name_start());
        self.open_name_ends.pop();
        self.phase = if self.open_name_ends.is_empty() {
            Phase::AfterRoot
        } else {
            Phase::Content
        };
    }
}

impl<I> fmt::Debug for XmlReader<I> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("XmlReader")
            .field("part", &self.part)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

fn trim_space_end(name: &[u8]) -> &[u8] {
    let end = name.iter().rposition(|byte| !is_space(*byte));
    end.map_or(&[], |last| &name[..=last])
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
