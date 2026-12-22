//! Text to records, by the rules Excel opens a file with: a quote opens a
//! quoted field only as its first character, text after the closing quote
//! belongs to the field, and an empty line is a record without fields.

use crate::problem::{Limit, Limits, Place, ProblemKind, Problems, ReadError};

pub(crate) const QUOTE: u8 = b'"';
pub(crate) const LINE_FEED: u8 = b'\n';
pub(crate) const CARRIAGE_RETURN: u8 = b'\r';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field<'a> {
    pub text: &'a str,

    /// Tells the empty text `""` from a blank.
    pub is_quoted: bool,
}

pub trait RecordSink {
    type Refusal;

    fn field(&mut self, field: Field<'_>) -> Result<(), Self::Refusal>;

    fn end_record(&mut self) -> Result<(), Self::Refusal>;
}

pub(crate) type Stop<S> = ReadError<<S as RecordSink>::Refusal>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotedBreak {
    Text,

    /// As `QuoteStyle.None` asks for.
    RecordEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    FieldStart,

    /// A line feed that comes next belongs to the same line end.
    AfterCarriageReturn,
    Unquoted,
    Quoted,

    /// The quote closes the field or is the first of two.
    QuoteInQuotes,
    AfterClosingQuote,
}

#[derive(Debug)]
pub(crate) struct Scanner {
    delimiter: u8,
    quoted_break: QuotedBreak,
    limits: Limits,
    state: State,

    /// A field that a chunk cut or that has quotes to remove; others are slices.
    partial: String,
    place: Place,
    quote_opened_at: Place,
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

    pub(crate) fn into_problems(self) -> Problems {
        self.problems
    }

    pub(crate) const fn rows(&self) -> usize {
        self.place.row
    }

    pub(crate) fn note(&mut self, kind: ProblemKind) {
        self.problems.add(kind, self.place);
    }

    pub(crate) fn scan<S: RecordSink>(&mut self, text: &str, sink: &mut S) -> Result<(), Stop<S>> {
        let mut rest = text;
        while let Some(&first) = rest.as_bytes().first() {
            rest = match self.state {
                State::AfterCarriageReturn => {
                    self.state = State::FieldStart;
                    rest.strip_prefix('\n').unwrap_or(rest)
                }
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

    pub(crate) fn finish<S: RecordSink>(&mut self, sink: &mut S) -> Result<(), Stop<S>> {
        let is_at_record_start = match self.state {
            State::AfterCarriageReturn => true,
            State::FieldStart => self.place.column == 0,
            State::Unquoted | State::Quoted | State::QuoteInQuotes | State::AfterClosingQuote => {
                false
            }
        };

        if is_at_record_start {
            return Ok(());
        }

        if self.state == State::Quoted {
            self.problems
                .add(ProblemKind::UnclosedQuote, self.quote_opened_at);
        }

        self.end_partial_field(sink)?;
        self.end_record(sink)
    }

    /// Returns the text after the field.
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

    /// `text` starts with the delimiter or a line end.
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

    /// `text` starts with a line end.
    fn end_line<'a, S: RecordSink>(
        &mut self,
        text: &'a str,
        sink: &mut S,
    ) -> Result<&'a str, Stop<S>> {
        self.end_record(sink)?;
        let Some(rest) = text.strip_prefix('\r') else {
            return Ok(after(text, 1));
        };

        if rest.is_empty() {
            self.state = State::AfterCarriageReturn;
        }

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

fn after(text: &str, count: usize) -> &str {
    text.get(count..).unwrap_or_default()
}

fn field_end(bytes: &[u8], delimiter: u8) -> Option<usize> {
    bytes
        .iter()
        .position(|&byte| byte == delimiter || byte == LINE_FEED || byte == CARRIAGE_RETURN)
}
