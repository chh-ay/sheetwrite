//! Builders both integration tests use, over the public parsing interface.

use sheetwrite_queries::{parse_source, Batch, ColumnSpec, ColumnType, Limits, SourceSpec, Step};

/// A column spec with stable `id` and display `name`.
pub(crate) fn column(id: &str, name: &str, column_type: ColumnType) -> ColumnSpec {
    ColumnSpec {
        id: id.to_owned(),
        name: name.to_owned(),
        column_type,
    }
}

/// Records converted by the production schema converter.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a fixture that does not parse fails the test"
)]
pub(crate) fn json_batch(bytes: &[u8], columns: Vec<ColumnSpec>) -> Batch {
    let source = SourceSpec::Json {
        columns,
        path: Vec::new(),
    };

    parse_source(bytes, &source, &Limits::default()).unwrap()
}

pub(crate) fn owned(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

pub(crate) fn owned_pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(left, right)| ((*left).to_owned(), (*right).to_owned()))
        .collect()
}

pub(crate) fn select(columns: &[&str]) -> Step {
    Step::Select {
        columns: owned(columns),
    }
}
