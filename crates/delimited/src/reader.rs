//! A file's bytes to records, chunk by chunk. The first text is held back as
//! a sample until the delimiter is known; its size counts text and not
//! chunks, so any split of the same bytes reads the same.

use crate::dialect::{detect, separator_line, DelimiterSource};
use crate::encoding::{Decoder, Encoding, EncodingSource, TextSink};
use crate::problem::{Limits, ProblemKind, Problems, ReadError};
use crate::scanner::{QuotedBreak, RecordSink, Scanner, Stop};

/// What the caller knows about a file.
#[derive(Clone, Copy, Debug)]
pub struct ReadOptions {
    /// The encoding of a file without a byte order mark; `None` finds it.
    pub encoding: Option<Encoding>,
    /// An [`is_delimiter`](crate::is_delimiter) byte; `None` finds it.
    pub delimiter: Option<u8>,
    pub separator_line: SeparatorLine,
    pub quoted_break: QuotedBreak,
    pub limits: Limits,
}

/// What a first line `sep=;` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeparatorLine {
    /// An instruction, as when Excel opens a file: it names the delimiter
    /// unless the caller did, and is no record.
    Instruction,
    /// A record, as in Excel's Power Query.
    Record,
}

/// How a file is read, as given or as found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialect {
    pub delimiter: u8,
    pub delimiter_source: DelimiterSource,
    pub quoted_break: QuotedBreak,
}

/// The first text of a file, without a separator line.
#[derive(Clone, Copy, Debug)]
pub struct Sample<'a> {
    pub text: &'a str,
    /// The sample is the whole file; otherwise its last record may be cut.
    pub is_whole: bool,
    pub dialect: Dialect,
}

impl Sample<'_> {
    /// Gives `sink` the sample's records, without a last one that may be cut.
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

/// Receives a file: first how it is read, then its records.
pub trait FileSink: RecordSink {
    /// Called once, before the first record.
    fn start(&mut self, sample: &Sample<'_>) -> Result<(), Self::Refusal>;
}

/// UTF-8 bytes of text held back to find the delimiter and the columns'
/// types: about 160 KB is one record of 16,384 numbers.
const SAMPLE_BYTES: usize = 256 * 1024;

#[derive(Debug, Default)]
struct Head {
    text: String,
    /// Offsets in `text` of the characters that replaced invalid bytes.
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

    /// Reads the next bytes of the file.
    pub fn push<S: FileSink>(&mut self, bytes: &[u8], sink: &mut S) -> Result<(), Stop<S>> {
        let mut text_sink = BodySink {
            options: &self.options,
            body: &mut self.body,
            sink,
        };
        self.decoder.push(bytes, &mut text_sink)
    }

    /// The end of the file.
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
            Body::Sampling(_) => Ok(()),
        }
    }

    /// The encoding, as far as the bytes read have told it.
    #[must_use]
    pub const fn encoding(&self) -> (Encoding, EncodingSource) {
        self.decoder.encoding()
    }

    /// Records read so far.
    #[must_use]
    pub const fn rows(&self) -> usize {
        match &self.body {
            Body::Sampling(_) => 0,
            Body::Reading(scanner) => scanner.rows(),
        }
    }

    /// What the records read so far had; `None` before the first.
    #[must_use]
    pub const fn problems(&self) -> Option<&Problems> {
        match &self.body {
            Body::Sampling(_) => None,
            Body::Reading(scanner) => Some(scanner.problems()),
        }
    }
}

/// Decoded text on its way to the sample or the scanner.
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
        let room = SAMPLE_BYTES.saturating_sub(head.text.len());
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
    /// Finds how the file is read from its sample, then reads the sample.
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
        let records = text.get(skipped..).unwrap_or_default();
        let (delimiter, delimiter_source) = match (self.options.delimiter, line) {
            (Some(given), _) => (given, DelimiterSource::Given),
            (None, Some((named, _))) => (named, DelimiterSource::SeparatorLine),
            (None, None) => detect(records, is_whole, self.options.limits),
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
        let mut start = skipped;
        for offset in invalid.into_iter().filter(|&offset| offset >= skipped) {
            scanner.scan(text.get(start..offset).unwrap_or_default(), self.sink)?;
            scanner.note(ProblemKind::InvalidCharacter);
            start = offset;
        }
        scanner.scan(text.get(start..).unwrap_or_default(), self.sink)?;
        *self.body = Body::Reading(scanner);
        Ok(())
    }
}
