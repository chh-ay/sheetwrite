//! CSV text straight into the declared typed columns.

use sheetwrite_delimited::{
    read_text, Field, Limits as ReadLimits, ProblemKind, Problems, ReadError, RecordSink,
};
use sheetwrite_document::query::CsvSource;
use sheetwrite_document::query::QueryColumn;

use crate::budget::OutputBudget;
use crate::buffers::at_mut;
use crate::column::{validate_names, Batch, Column, Value};
use crate::execute::push_converted;
use crate::limits::{Diagnostic, Limits};

pub(crate) fn parse(text: &str, source: &CsvSource, limits: &Limits) -> Result<Batch, Diagnostic> {
    let columns = source.columns.as_slice();
    let output: Vec<Column> = columns.iter().cloned().map(Column::new).collect();
    validate_names(&output)?;

    let stage = if source.has_no_header_row {
        Stage::Rows((0..columns.len()).map(Some).collect())
    } else {
        Stage::Header(Vec::new())
    };
    let mut rows = TypedRows {
        columns,
        output,
        stage,
        field_index: 0,
        row_count: 0,
        keeps_empty_text: source.keeps_empty_text,
        limits,
        budget: OutputBudget::new(limits),
    };

    // `limits` counts the source, the rows and what the columns hold.
    let no_limits = ReadLimits {
        rows_max: usize::MAX,
        columns_max: usize::MAX,
        field_bytes_max: usize::MAX,
    };
    let delimiter = source.delimiter.character();
    let problems = read_text(text, delimiter, no_limits, &mut rows).map_err(refusal)?;
    if is_malformed(&problems) {
        return Err(Diagnostic::new("csv"));
    }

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
    [ProblemKind::TextAfterQuote, ProblemKind::UnclosedQuote]
        .into_iter()
        .any(|kind| problems.of(kind).count > 0)
}

enum Stage {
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
    columns: &'a [QueryColumn],
    output: Vec<Column>,
    stage: Stage,
    field_index: usize,
    row_count: usize,
    keeps_empty_text: bool,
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
            let value = if field.text.is_empty() && !self.keeps_empty_text {
                Value::Null
            } else {
                Value::Text(field.text)
            };
            let column = at_mut(&mut self.output, place)?;
            push_converted(column, value, &mut self.budget)?;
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
                    push_converted(column, Value::Null, &mut self.budget)?;
                }

                self.row_count += 1;
                self.field_index = 0;
            }
            Stage::Header(_) | Stage::Rows(_) => {}
        }

        Ok(())
    }
}

fn column_places(names: &[String], columns: &[QueryColumn]) -> Result<FieldPlaces, Diagnostic> {
    let place_of = |name: &String| {
        columns
            .iter()
            .position(|column| column.name.as_str() == name)
    };
    let places: FieldPlaces = names.iter().map(place_of).collect();

    for (place, column) in columns.iter().enumerate() {
        match places
            .iter()
            .flatten()
            .filter(|&&found| found == place)
            .count()
        {
            0 => return Err(Diagnostic::column(column.id.as_str())),
            1 => {}
            _ => return Err(Diagnostic::new("duplicate-column")),
        }
    }

    Ok(places)
}

#[cfg(test)]
mod tests;
