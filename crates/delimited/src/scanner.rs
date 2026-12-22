//! Text to records. The rules are Excel's, recorded from `Csv.Document` in
//! Excel 16.0:
//!
//! - A field is quoted when its first character is a quote. Inside, two
//!   quotes are one, and delimiters and line breaks are text.
//! - Text after the closing quote belongs to the field, further quotes
//!   included: `"ab"c"d` is `abc"d`.
//! - A quote later in an unquoted field is text, also after a space.
//! - A quote that is never closed takes the rest of the file.
//! - CR LF, LF and CR each end a record. An empty line is a record without
//!   fields. A line end after the last record adds none.

use crate::problem::{Limit, Limits, Place, ProblemKind, Problems, ReadError};

pub(crate) const QUOTE: u8 = b'"';
pub(crate) const LINE_FEED: u8 = b'\n';
pub(crate) const CARRIAGE_RETURN: u8 = b'\r';

/// One field's text without its quotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field<'a> {
    pub text: &'a str,
    /// The field started with a quote: `""` is an empty text where nothing
    /// is a blank.
    pub is_quoted: bool,
}

/// Receives the fields of each record in order, then the record's end.
pub trait RecordSink {
    type Refusal;

    fn field(&mut self, field: Field<'_>) -> Result<(), Self::Refusal>;

    fn end_record(&mut self) -> Result<(), Self::Refusal>;
}

/// Why a read into `S` stopped.
pub(crate) type Stop<S> = ReadError<<S as RecordSink>::Refusal>;

/// What a line break inside quotes is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotedBreak {
    Text,
    /// It ends the field and the record, as `QuoteStyle.None` asks for.
    RecordEnd,
}

/// Where the text read so far ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    FieldStart,
    Unquoted,
    Quoted,
    /// After a quote inside quotes, which closes the field or doubles.
    QuoteInQuotes,
    AfterClosingQuote,
}

#[derive(Debug)]
pub(crate) struct Scanner {
    delimiter: u8,
    quoted_break: QuotedBreak,
    limits: Limits,
    state: State,
    /// The last chunk ended with CR, so an LF right after it is part of the
    /// same line end.
    follows_carriage_return: bool,
    /// The text so far of a field that the last chunk cut or that has quotes
    /// to remove. Every other field is a slice of the chunk.
    partial: String,
    place: Place,
    quote_opened_at: Place,
    /// The number of fields of the first record that has any.
    width: Option<usize>,
    problems: Problems,
}

impl Scanner {
    pub(crate) fn new(delimiter: u8, quoted_break: QuotedBreak, limits: Limits) -> Self {
        Self {
            delimiter,
            quoted_break,
            limits,
            state: State::FieldStart,
            follows_carriage_return: false,
            partial: String::new(),
            place: Place::default(),
            quote_opened_at: Place::default(),
            width: None,
            problems: Problems::default(),
        }
    }

    pub(crate) const fn problems(&self) -> &Problems {
        &self.problems
    }

    /// Records ended so far.
    pub(crate) const fn rows(&self) -> usize {
        self.place.row
    }

    pub(crate) fn note(&mut self, kind: ProblemKind) {
        self.problems.add(kind, self.place);
    }

    pub(crate) fn scan<S: RecordSink>(&mut self, text: &str, sink: &mut S) -> Result<(), Stop<S>> {
        let mut rest = text;
        if self.follows_carriage_return && !rest.is_empty() {
            self.follows_carriage_return = false;
            rest = rest.strip_prefix('\n').unwrap_or(rest);
        }
        while let Some(&first) = rest.as_bytes().first() {
            rest = match self.state {
                State::FieldStart if first == QUOTE => {
                    self.state = State::Quoted;
                    self.quote_opened_at = self.place;
                    after(rest, 1)
                }
                State::FieldStart | State::Unquoted | State::AfterClosingQuote => {
                    self.scan_unquoted(rest, sink)?
                }
                State::Quoted => self.scan_quoted(rest, sink)?,
                State::QuoteInQuotes => self.scan_after_quote(rest, first)?,
            };
        }
        Ok(())
    }

    /// The end of the text ends the record it is in.
    pub(crate) fn finish<S: RecordSink>(&mut self, sink: &mut S) -> Result<(), Stop<S>> {
        if self.state == State::FieldStart && self.place.column == 0 {
            return Ok(());
        }
        if self.state == State::Quoted {
            self.problems
                .add(ProblemKind::UnclosedQuote, self.quote_opened_at);
        }
        self.end_partial_field(sink)?;
        self.end_record(sink)
    }

    /// Reads up to the delimiter or line end that ends the field, and gives
    /// the text after it.
    fn scan_unquoted<'a, S: RecordSink>(
        &mut self,
        text: &'a str,
        sink: &mut S,
    ) -> Result<&'a str, Stop<S>> {
        let Some(end) = field_end(text.as_bytes(), self.delimiter) else {
            self.extend_partial(text)?;
            if self.state == State::FieldStart {
                self.state = State::Unquoted;
            }
            return Ok("");
        };
        let (field, rest) = text.split_at(end);
        if self.state == State::FieldStart {
            if end == 0 && self.place.column == 0 && !rest.starts_with(char::from(self.delimiter)) {
                return self.end_line(rest, sink);
            }
            self.end_field(
                Field {
                    text: field,
                    is_quoted: false,
                },
                sink,
            )?;
        } else {
            self.extend_partial(field)?;
            self.end_partial_field(sink)?;
        }
        self.end_terminated(rest, sink)
    }

    fn scan_quoted<'a, S: RecordSink>(
        &mut self,
        text: &'a str,
        sink: &mut S,
    ) -> Result<&'a str, Stop<S>> {
        let bytes = text.as_bytes();
        let found = match self.quoted_break {
            QuotedBreak::Text => bytes.iter().position(|&byte| byte == QUOTE),
            QuotedBreak::RecordEnd => bytes
                .iter()
                .position(|&byte| matches!(byte, QUOTE | LINE_FEED | CARRIAGE_RETURN)),
        };
        let Some(end) = found else {
            self.extend_partial(text)?;
            return Ok("");
        };
        let (quoted, rest) = text.split_at(end);
        if !rest.starts_with(char::from(QUOTE)) {
            self.extend_partial(quoted)?;
            self.problems
                .add(ProblemKind::UnclosedQuote, self.quote_opened_at);
            self.end_partial_field(sink)?;
            return self.end_line(rest, sink);
        }

        let next = rest.as_bytes().get(1).copied();
        let closes = next.is_some_and(|byte| self.ends_field(byte));
        if closes && self.partial.is_empty() {
            self.end_field(
                Field {
                    text: quoted,
                    is_quoted: true,
                },
                sink,
            )?;
            return self.end_terminated(after(rest, 1), sink);
        }
        self.extend_partial(quoted)?;
        self.state = State::QuoteInQuotes;
        Ok(after(rest, 1))
    }

    fn scan_after_quote<'a, E>(
        &mut self,
        text: &'a str,
        first: u8,
    ) -> Result<&'a str, ReadError<E>> {
        if first == QUOTE {
            self.extend_partial("\"")?;
            self.state = State::Quoted;
            return Ok(after(text, 1));
        }
        if !self.ends_field(first) {
            self.note(ProblemKind::TextAfterQuote);
        }
        self.state = State::AfterClosingQuote;
        Ok(text)
    }

    const fn ends_field(&self, byte: u8) -> bool {
        byte == self.delimiter || byte == LINE_FEED || byte == CARRIAGE_RETURN
    }

    /// Goes past the delimiter or line end that `text` starts with.
    fn end_terminated<'a, S: RecordSink>(
        &mut self,
        text: &'a str,
        sink: &mut S,
    ) -> Result<&'a str, Stop<S>> {
        if text.starts_with(char::from(self.delimiter)) {
            return Ok(after(text, 1));
        }
        self.end_line(text, sink)
    }

    /// Goes past the line end that `text` starts with, which ends the record.
    fn end_line<'a, S: RecordSink>(
        &mut self,
        text: &'a str,
        sink: &mut S,
    ) -> Result<&'a str, Stop<S>> {
        self.end_record(sink)?;
        let Some(rest) = text.strip_prefix('\r') else {
            return Ok(after(text, 1));
        };
        self.follows_carriage_return = rest.is_empty();
        Ok(rest.strip_prefix('\n').unwrap_or(rest))
    }

    fn end_record<S: RecordSink>(&mut self, sink: &mut S) -> Result<(), Stop<S>> {
        self.check_row()?;
        let fields = self.place.column;
        if fields > 0 && *self.width.get_or_insert(fields) != fields {
            self.problems.add(
                ProblemKind::UnevenRow,
                Place {
                    row: self.place.row,
                    column: 0,
                },
            );
        }
        sink.end_record().map_err(ReadError::Refused)?;
        self.place = Place {
            row: self.place.row + 1,
            column: 0,
        };
        Ok(())
    }

    fn end_partial_field<S: RecordSink>(&mut self, sink: &mut S) -> Result<(), Stop<S>> {
        let mut text = std::mem::take(&mut self.partial);
        let ended = self.end_field(
            Field {
                text: &text,
                is_quoted: !matches!(self.state, State::FieldStart | State::Unquoted),
            },
            sink,
        );
        text.clear();
        self.partial = text;
        ended
    }

    fn end_field<S: RecordSink>(&mut self, field: Field<'_>, sink: &mut S) -> Result<(), Stop<S>> {
        self.check_row()?;
        if self.place.column >= self.limits.columns_max {
            return Err(self.too_large(Limit::Columns));
        }
        if field.text.len() > self.limits.field_bytes_max {
            return Err(self.too_large(Limit::FieldBytes {
                is_quoted: field.is_quoted,
            }));
        }
        sink.field(field).map_err(ReadError::Refused)?;
        self.place.column += 1;
        self.state = State::FieldStart;
        Ok(())
    }

    const fn check_row<E>(&self) -> Result<(), ReadError<E>> {
        if self.place.row >= self.limits.rows_max {
            return Err(self.too_large(Limit::Rows));
        }
        Ok(())
    }

    fn extend_partial<E>(&mut self, text: &str) -> Result<(), ReadError<E>> {
        if self.partial.len() + text.len() > self.limits.field_bytes_max {
            return Err(self.too_large(Limit::FieldBytes {
                is_quoted: self.state == State::Quoted,
            }));
        }
        self.partial.push_str(text);
        Ok(())
    }

    const fn too_large<E>(&self, limit: Limit) -> ReadError<E> {
        ReadError::TooLarge {
            limit,
            place: self.place,
        }
    }
}

/// `text` without its first `count` bytes, which are ASCII characters.
fn after(text: &str, count: usize) -> &str {
    text.get(count..).unwrap_or_default()
}

/// The offset of the first delimiter or line end.
fn field_end(bytes: &[u8], delimiter: u8) -> Option<usize> {
    bytes
        .iter()
        .position(|&byte| byte == delimiter || byte == LINE_FEED || byte == CARRIAGE_RETURN)
}
