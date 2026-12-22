//! Finds the character that separates a file's fields.

use crate::problem::{Limits, ReadError};
use crate::scanner::{Field, QuotedBreak, RecordSink, Scanner, CARRIAGE_RETURN, LINE_FEED, QUOTE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelimiterSource {
    Given,

    /// The file's first line is `sep=` and the character.
    SeparatorLine,

    /// The only character that splits every sampled record alike.
    RowsAgree,

    /// It splits most sampled records alike, or another splits them all too.
    Guessed,

    /// Nothing splits the sample, so each record is one field.
    NoneFound,
}

/// Least likely inside a field first: files with semicolons often have
/// decimal commas.
const CANDIDATES: [u8; 4] = *b"\t;|,";
const COMMA: u8 = b',';

/// ASCII, so that it never splits a UTF-8 character.
#[must_use]
pub const fn is_delimiter(delimiter: u8) -> bool {
    delimiter.is_ascii() && !matches!(delimiter, 0 | QUOTE | LINE_FEED | CARRIAGE_RETURN)
}

/// Excel also takes the line in quotes; here quotes keep it as data, so a
/// cell with such text can be written.
pub(crate) fn separator_line(text: &str) -> Option<(u8, usize)> {
    let line = text.split(['\r', '\n']).next()?;
    let (name, value) = line.split_once('=')?;
    let &[delimiter] = value.trim_matches(' ').as_bytes() else {
        return None;
    };

    if !name.trim_end_matches(' ').eq_ignore_ascii_case("sep") || !is_delimiter(delimiter) {
        return None;
    }

    let rest = text.get(line.len()..)?;
    let line_end = ["\r\n", "\n", "\r"]
        .into_iter()
        .find(|end| rest.starts_with(end))
        .map_or(0, str::len);
    Some((delimiter, line.len() + line_end))
}

#[derive(Default)]
struct FieldCounts {
    current: usize,
    records: usize,

    /// How many records have as many fields as the index says.
    records_with: Vec<usize>,
}

impl RecordSink for FieldCounts {
    type Refusal = std::convert::Infallible;

    fn field(&mut self, _: Field<'_>) -> Result<(), Self::Refusal> {
        self.current += 1;
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), Self::Refusal> {
        let fields = std::mem::take(&mut self.current);
        if fields == 0 {
            return Ok(());
        }

        if self.records_with.len() <= fields {
            self.records_with.resize(fields + 1, 0);
        }

        self.records += 1;
        self.records_with[fields] += 1;
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Split {
    delimiter: u8,

    /// Records with the most common number of fields, of those with two or more.
    alike: usize,
    records: usize,
}

impl Split {
    const fn is_even(&self) -> bool {
        self.alike > 0 && self.alike == self.records
    }
}

/// The delimiter of `sample`. `is_whole` says the sample is the whole file,
/// so its last record counts too.
pub(crate) fn detect(sample: &str, is_whole: bool, limits: Limits) -> (u8, DelimiterSource) {
    let splits = CANDIDATES.map(|delimiter| split_by(sample, is_whole, delimiter, limits));
    let even = splits.iter().filter(|split| split.is_even()).count();
    let first_even = splits.iter().find(|split| split.is_even());
    if let Some(split) = first_even {
        let source = if even == 1 {
            DelimiterSource::RowsAgree
        } else {
            DelimiterSource::Guessed
        };

        return (split.delimiter, source);
    }

    splits
        .iter()
        .rev()
        .max_by_key(|split| split.alike)
        .filter(|split| split.alike > 0)
        .map_or((COMMA, DelimiterSource::NoneFound), |split| {
            (split.delimiter, DelimiterSource::Guessed)
        })
}

fn split_by(sample: &str, is_whole: bool, delimiter: u8, limits: Limits) -> Split {
    let mut fields = FieldCounts::default();
    let mut scanner = Scanner::new(delimiter, QuotedBreak::Text, limits);
    let scanned = scanner.scan(sample, &mut fields).and_then(|()| {
        if is_whole || fields.records == 0 {
            scanner.finish(&mut fields)
        } else {
            Ok(())
        }
    });

    let counts = match scanned {
        Ok(()) => fields,
        // A character that splits the sample past the limits is not its delimiter.
        Err(ReadError::TooLarge { .. }) => FieldCounts::default(),
        Err(ReadError::Refused(refusal)) => match refusal {},
    };

    let with_several_fields = counts.records_with.iter().skip(2);
    Split {
        delimiter,
        alike: with_several_fields.copied().max().unwrap_or(0),
        records: counts.records,
    }
}
