//! A file's bytes to records. The first text is held back as a sample until
//! the delimiter is known.

use crate::dialect::{detect, is_delimiter, separator_line, DelimiterSource};
use crate::encoding::{Decoder, Encoding, EncodingSource, TextSink};
use crate::problem::{Limits, ProblemKind, Problems, ReadError};
use crate::scanner::{QuotedBreak, RecordSink, Scanner, Stop};

#[derive(Clone, Copy, Debug)]
pub struct ReadOptions {
    /// `None` finds it; a byte order mark always wins.
    pub encoding: Option<Encoding>,

    /// An [`is_delimiter`](crate::is_delimiter) byte; `None` or any other byte finds it.
    pub delimiter: Option<u8>,
    pub separator_line: SeparatorLine,
    pub quoted_break: QuotedBreak,
    pub limits: Limits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeparatorLine {
    /// It names the delimiter, as when Excel opens a file.
    Instruction,
    Record,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialect {
    pub delimiter: u8,
    pub delimiter_source: DelimiterSource,
    pub quoted_break: QuotedBreak,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample<'a> {
    pub text: &'a str,

    /// Otherwise the last record may be cut.
    pub is_whole: bool,
    pub dialect: Dialect,
}

impl Sample<'_> {
    /// Leaves out a last record that may be cut.
    pub fn read<S: RecordSink>(&self, limits: Limits, sink: &mut S) -> Result<(), Stop<S>> {
        let dialect = self.dialect;
        let mut scanner = Scanner::new(dialect.delimiter, dialect.quoted_break, limits);
        scanner.scan(self.text, sink)?;
        if self.is_whole {
            scanner.finish(sink)?;
        }

        Ok(())
    }
}

/// `delimiter` must be an [`is_delimiter`](crate::is_delimiter) byte.
pub fn read_text<S: RecordSink>(
    text: &str,
    delimiter: u8,
    limits: Limits,
    sink: &mut S,
) -> Result<Problems, Stop<S>> {
    let mut scanner = Scanner::new(delimiter, QuotedBreak::Text, limits);
    scanner.scan(text, sink)?;
    scanner.finish(sink)?;
    Ok(scanner.into_problems())
}

pub trait FileSink: RecordSink {
    /// Comes once, before the first record.
    fn start(&mut self, sample: &Sample<'_>) -> Result<(), Self::Refusal>;
}

/// Holds a record of 16,384 numbers, about 160 KB.
const SAMPLE_BYTES: usize = 256 * 1024;

#[derive(Debug, Default)]
struct Head {
    text: String,

    /// Offsets of the U+FFFD that replaced invalid bytes.
    invalid: Vec<usize>,
}

#[derive(Debug)]
enum Body {
    Sampling(Head),
    Reading(Scanner),
}

#[derive(Debug)]
pub struct Reader {
    options: ReadOptions,
    decoder: Decoder,
    body: Body,
}

impl Reader {
    #[must_use]
    pub fn new(options: ReadOptions) -> Self {
        Self {
            options,
            decoder: Decoder::new(options.encoding),
            body: Body::Sampling(Head::default()),
        }
    }

    pub fn push<S: FileSink>(&mut self, bytes: &[u8], sink: &mut S) -> Result<(), Stop<S>> {
        let mut text_sink = BodySink {
            options: &self.options,
            body: &mut self.body,
            sink,
        };

        self.decoder.push(bytes, &mut text_sink)
    }

    pub fn finish<S: FileSink>(&mut self, sink: &mut S) -> Result<(), Stop<S>> {
        let mut text_sink = BodySink {
            options: &self.options,
            body: &mut self.body,
            sink,
        };

        self.decoder.finish(&mut text_sink)?;
        text_sink.start_reading(true)?;
        match text_sink.body {
            Body::Reading(scanner) => scanner.finish(text_sink.sink),
            // Not reached: the reading has started above.
            Body::Sampling(_) => Ok(()),
        }
    }

    #[must_use]
    pub const fn encoding(&self) -> (Encoding, EncodingSource) {
        self.decoder.encoding()
    }

    #[must_use]
    pub const fn rows(&self) -> usize {
        match &self.body {
            Body::Sampling(_) => 0,
            Body::Reading(scanner) => scanner.rows(),
        }
    }

    #[must_use]
    pub const fn problems(&self) -> Option<&Problems> {
        match &self.body {
            Body::Sampling(_) => None,
            Body::Reading(scanner) => Some(scanner.problems()),
        }
    }
}

struct BodySink<'a, S> {
    options: &'a ReadOptions,
    body: &'a mut Body,
    sink: &'a mut S,
}

impl<S: FileSink> TextSink for BodySink<'_, S> {
    type Stop = Stop<S>;

    fn text(&mut self, text: &str) -> Result<(), Self::Stop> {
        let head = match self.body {
            Body::Reading(scanner) => return scanner.scan(text, self.sink),
            Body::Sampling(head) => head,
        };

        let room = SAMPLE_BYTES - head.text.len();
        if text.len() < room {
            head.text.push_str(text);
            return Ok(());
        }

        let (sampled, rest) = text.split_at(text.ceil_char_boundary(room));
        head.text.push_str(sampled);
        self.start_reading(false)?;
        self.text(rest)
    }

    fn invalid(&mut self) -> Result<(), Self::Stop> {
        match self.body {
            Body::Reading(scanner) => scanner.note(ProblemKind::InvalidCharacter),
            Body::Sampling(head) => head.invalid.push(head.text.len()),
        }

        self.text("\u{FFFD}")
    }
}

impl<S: FileSink> BodySink<'_, S> {
    fn start_reading(&mut self, is_whole: bool) -> Result<(), Stop<S>> {
        let Body::Sampling(head) = &mut *self.body else {
            return Ok(());
        };

        let Head { text, invalid } = std::mem::take(head);
        let line = match self.options.separator_line {
            SeparatorLine::Instruction => separator_line(&text),
            SeparatorLine::Record => None,
        };

        let skipped = line.map_or(0, |(_, length)| length);
        let records = &text[skipped..];
        let (delimiter, delimiter_source) = match (self.options.delimiter, line) {
            (Some(given), _) if is_delimiter(given) => (given, DelimiterSource::Given),
            (_, Some((named, _))) => (named, DelimiterSource::SeparatorLine),
            (_, None) => detect(records, is_whole, self.options.limits),
        };

        self.sink
            .start(&Sample {
                text: records,
                is_whole,
                dialect: Dialect {
                    delimiter,
                    delimiter_source,
                    quoted_break: self.options.quoted_break,
                },
            })
            .map_err(ReadError::Refused)?;

        let mut scanner = Scanner::new(delimiter, self.options.quoted_break, self.options.limits);
        let scanned = scan_head(&mut scanner, &Head { text, invalid }, skipped, self.sink);

        // Also after a scan that ended at a limit: its rows and problems count.
        *self.body = Body::Reading(scanner);
        scanned
    }
}

fn scan_head<S: FileSink>(
    scanner: &mut Scanner,
    Head { text, invalid }: &Head,
    skipped: usize,
    sink: &mut S,
) -> Result<(), Stop<S>> {
    let mut start = skipped;
    for &offset in invalid.iter().filter(|&&offset| offset >= skipped) {
        scanner.scan(&text[start..offset], sink)?;
        scanner.note(ProblemKind::InvalidCharacter);
        start = offset;
    }

    scanner.scan(&text[start..], sink)
}
