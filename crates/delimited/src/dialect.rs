//! Which character separates a file's fields, read from its first text.

use crate::problem::{Limits, ReadError};
use crate::scanner::{Field, QuotedBreak, RecordSink, Scanner, CARRIAGE_RETURN, LINE_FEED, QUOTE};

/// How the delimiter was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelimiterSource {
    /// The caller named it.
    Given,
    /// The file's first line is `sep=` and the character.
    SeparatorLine,
    /// It alone splits every record of the sample into the same number of
    /// fields, two or more.
    Consistent,
    /// It splits the sample best, but not every record alike, or another
    /// character splits them alike too.
    Guessed,
    /// Nothing splits the sample, so each record is one field.
    NoneFound,
}

/// The characters looked for, the least likely to be part of a field first:
/// a file with semicolons often has decimal commas, but one with commas
/// seldom has a semicolon in every record.
const CANDIDATES: [u8; 4] = *b"\t;|,";
const COMMA: u8 = b',';

/// Whether `delimiter` can separate fields: an ASCII character that is
/// neither a quote nor part of a line end, so it never splits a UTF-8
/// character.
#[must_use]
pub const fn is_delimiter(delimiter: u8) -> bool {
    delimiter.is_ascii() && !matches!(delimiter, 0 | QUOTE | LINE_FEED | CARRIAGE_RETURN)
}

/// The delimiter a `sep=;` first line names and the length of the line,
/// which Excel reads as an instruction and not as data, also with spaces
/// around the `=` and after the delimiter. Excel takes the line in quotes
/// too; here quotes keep it as data, so that a cell with such text can be
/// written.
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

/// Counts the fields of each record that has any.
#[derive(Default)]
struct FieldCounts {
    current: usize,
    counts: Vec<usize>,
}

impl RecordSink for FieldCounts {
    type Refusal = std::convert::Infallible;

    fn field(&mut self, _: Field<'_>) -> Result<(), Self::Refusal> {
        self.current += 1;
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), Self::Refusal> {
        let fields = std::mem::take(&mut self.current);
        if fields > 0 {
            self.counts.push(fields);
        }
        Ok(())
    }
}

/// How evenly a character splits the sample.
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
            DelimiterSource::Consistent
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
        if is_whole || fields.counts.is_empty() {
            scanner.finish(&mut fields)
        } else {
            Ok(())
        }
    });
    let mut counts = match scanned {
        Ok(()) => fields.counts,
        // A character that splits the sample past the limits is not its delimiter.
        Err(ReadError::TooLarge { .. }) => Vec::new(),
        Err(ReadError::Refused(refusal)) => match refusal {},
    };
    counts.sort_unstable();
    let alike = counts
        .chunk_by(|left, right| left == right)
        .filter(|run| run.first().is_some_and(|&fields_each| fields_each > 1))
        .map(<[usize]>::len)
        .max()
        .unwrap_or(0);
    Split {
        delimiter,
        alike,
        records: counts.len(),
    }
}
