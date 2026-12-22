//! CSV text straight into the declared typed columns.

use sheetwrite_delimited::{
    is_delimiter, Encoding, Field, FileSink, Limits as ReadLimits, ProblemKind, Problems,
    QuotedBreak, ReadError, ReadOptions, Reader, RecordSink, Sample, SeparatorLine,
};

use crate::budget::OutputBudget;
use crate::buffers::at_mut;
use crate::column::{validate_names, Batch, Column, Value};
use crate::execute::push_converted;
use crate::plan::{ColumnSpec, Diagnostic, ErrorPolicy, Limits};

#[derive(Clone, Copy)]
pub(crate) struct CsvOptions {
    pub(crate) delimiter: u8,
    pub(crate) headers: bool,
    pub(crate) empty_is_null: bool,
}

pub(crate) fn parse(
    bytes: &[u8],
    columns: &[ColumnSpec],
    options: CsvOptions,
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    if !is_delimiter(options.delimiter) {
        return Err(Diagnostic::new("csv-options"));
    }

    let output: Vec<Column> = columns.iter().cloned().map(Column::new).collect();
    validate_names(&output)?;

    let stage = if options.headers {
        Stage::Header(Vec::new())
    } else {
        Stage::Rows((0..columns.len()).map(Some).collect())
    };
    let mut rows = TypedRows {
        columns,
        output,
        stage,
        field_index: 0,
        row_count: 0,
        empty_is_null: options.empty_is_null,
        limits,
        budget: OutputBudget::new(limits),
    };

    // `limits` counts the source, the rows and what the columns hold.
    let mut reader = Reader::new(ReadOptions {
        encoding: Some(Encoding::Utf8),
        delimiter: Some(options.delimiter),
        separator_line: SeparatorLine::Record,
        quoted_break: QuotedBreak::Text,
        limits: ReadLimits {
            rows_max: usize::MAX,
            columns_max: usize::MAX,
            field_bytes_max: usize::MAX,
        },
    });
    reader
        .push(bytes, &mut rows)
        .and_then(|()| reader.finish(&mut rows))
        .map_err(refusal)?;

    if reader.problems().is_some_and(is_malformed) {
        return Err(Diagnostic::new("csv"));
    }

    // A file without any record has no header either.
    if let Stage::Header(names) = &rows.stage {
        column_places(names, columns)?;
    }

    Batch::new(rows.output, rows.row_count, limits)
}

fn refusal(error: ReadError<Diagnostic>) -> Diagnostic {
    match error {
        ReadError::Refused(diagnostic) => diagnostic,
        ReadError::TooLarge { .. } => Diagnostic::limit(),
    }
}

fn is_malformed(problems: &Problems) -> bool {
    [
        ProblemKind::InvalidCharacter,
        ProblemKind::TextAfterQuote,
        ProblemKind::UnclosedQuote,
    ]
    .into_iter()
    .any(|kind| problems.of(kind).count > 0)
}

enum Stage {
    /// The names read so far.
    Header(Vec<String>),

    Rows(FieldPlaces),
}

/// For each field of a record, its place among the declared columns.
type FieldPlaces = Vec<Option<usize>>;

/// Declared columns fix the width, as in Power Query's `Csv.Document`: a record
/// with fewer fields has null in the missing columns, and fields past the
/// declared columns are ignored.
/// <https://learn.microsoft.com/powerquery-m/csv-document>
struct TypedRows<'a> {
    columns: &'a [ColumnSpec],
    output: Vec<Column>,
    stage: Stage,
    field_index: usize,
    row_count: usize,
    empty_is_null: bool,
    limits: &'a Limits,
    budget: OutputBudget,
}

impl RecordSink for TypedRows<'_> {
    type Refusal = Diagnostic;

    fn field(&mut self, field: Field<'_>) -> Result<(), Diagnostic> {
        let places = match &mut self.stage {
            Stage::Header(names) => {
                names.push(field.text.to_owned());
                return Ok(());
            }
            Stage::Rows(places) => places,
        };

        if self.field_index == 0 {
            self.limits.shape(self.row_count + 1, self.output.len())?;
        }

        if let Some(place) = places.get(self.field_index).copied().flatten() {
            let value = if field.text.is_empty() && self.empty_is_null {
                Value::Null
            } else {
                Value::Text(field.text)
            };
            let column = at_mut(&mut self.output, place)?;
            push_converted(column, value, ErrorPolicy::Error, &mut self.budget)?;
        }

        self.field_index += 1;
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), Diagnostic> {
        match &self.stage {
            Stage::Header(names) if !names.is_empty() => {
                self.stage = Stage::Rows(column_places(names, self.columns)?);
            }
            Stage::Rows(places) if self.field_index > 0 => {
                for &place in places.iter().skip(self.field_index).flatten() {
                    let column = at_mut(&mut self.output, place)?;
                    push_converted(column, Value::Null, ErrorPolicy::Error, &mut self.budget)?;
                }

                self.row_count += 1;
                self.field_index = 0;
            }
            // An empty line is no record.
            Stage::Header(_) | Stage::Rows(_) => {}
        }

        Ok(())
    }
}

impl FileSink for TypedRows<'_> {
    fn start(&mut self, _sample: &Sample<'_>) -> Result<(), Diagnostic> {
        Ok(())
    }
}

/// Each declared column is the one field with its name in the header.
fn column_places(names: &[String], columns: &[ColumnSpec]) -> Result<FieldPlaces, Diagnostic> {
    let place_of = |name: &String| columns.iter().position(|column| column.name == *name);
    let places: FieldPlaces = names.iter().map(place_of).collect();

    for (place, column) in columns.iter().enumerate() {
        match places
            .iter()
            .flatten()
            .filter(|&&found| found == place)
            .count()
        {
            0 => return Err(Diagnostic::column(&column.id)),
            1 => {}
            _ => return Err(Diagnostic::new("duplicate-column")),
        }
    }

    Ok(places)
}

#[cfg(test)]
mod tests;
