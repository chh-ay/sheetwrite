//! Saved queries to and from Power Query's formula language, which is called M.
//!
//! Export writes one `section Section1;` document ([MS-QDEFF] 2.3.2). Import
//! reads M text with a bounded lexer and parser and maps only the exact
//! supported forms back to saved queries. Imported M is data: nothing in it
//! is evaluated, and no source is fetched while it is read.

mod import;
mod literal_text;
mod parse;
mod section_text;
mod syntax;

pub use import::{import_section, SectionImport, Unsupported};
pub use section_text::{emit_section, Section};

use sheetwrite_document::query::QueryColumn;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryColumns;
use sheetwrite_document::query::QueryJoinKind;
use sheetwrite_document::query::QuerySource;

use crate::column::{Batch, Column};
use crate::limits::{Diagnostic, Limits};

/// Culture of every exported type conversion, so a refresh does not depend on the user's locale.
const CULTURE: &str = "en-US";
/// The `Encoding` option of `Csv.Document` takes a Windows code page; 65001 is UTF-8, the
/// encoding the engine reads.
const UTF8_CODE_PAGE: u32 = 65_001;
const LEFT_ROW: &str = "Sheetwrite.LeftRow";
const RIGHT_ROW: &str = "Sheetwrite.RightRow";
const MATCHES: &str = "Sheetwrite.Matches";
const HOST_SOURCE_REASON: &str = "Sheetwrite.HostSource";
const HOST_SOURCE_MESSAGE: &str = "The host application supplies this source.";

/// M converts by the rules of a culture and knows forms that a run does not read, such as `1,000`.
const CONVERSION_LOSS: &str = "conversion-culture";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub query: usize,
    /// `None` when the difference is in the source or the query as a whole.
    pub step: Option<usize>,
    pub code: &'static str,
}

/// `Table.Join` returns both sides' columns even for a semi or anti join, so a join that keeps
/// one side is a `Table.NestedJoin` with that side first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinForm<'a> {
    Both(&'a str),
    KeepsLeft(&'a str),
    KeepsRight(&'a str),
}

/// Whether a conversion can give another value in M than in a run.
fn conversion_loss(from: QueryColumnType, to: QueryColumnType) -> Option<&'static str> {
    (from != to && to != QueryColumnType::Mixed).then_some(CONVERSION_LOSS)
}

/// The type that the values of a source have before its columns get theirs.
const fn unconverted_type(source: &QuerySource) -> QueryColumnType {
    match source {
        QuerySource::Csv(_) => QueryColumnType::Text,
        QuerySource::Json(_) | QuerySource::Host(_) => QueryColumnType::Mixed,
    }
}

fn source_loss(source: &QuerySource) -> Option<&'static str> {
    let own = unconverted_type(source);
    let columns = source.columns().as_slice().iter();
    columns
        .map(|column: &QueryColumn| conversion_loss(own, column.column_type))
        .find_map(|loss| loss)
}

fn table_without_rows(columns: &QueryColumns) -> Result<Batch, Diagnostic> {
    let empty = columns.as_slice().iter().cloned().map(Column::new);
    Batch::new(empty.collect(), 0, &Limits::default())
}

const fn join_form(join: QueryJoinKind) -> JoinForm<'static> {
    const SEMI: &str = "JoinKind.LeftSemi";
    const ANTI: &str = "JoinKind.LeftAnti";

    match join {
        QueryJoinKind::Inner => JoinForm::Both("JoinKind.Inner"),
        QueryJoinKind::Left => JoinForm::Both("JoinKind.LeftOuter"),
        QueryJoinKind::Right => JoinForm::Both("JoinKind.RightOuter"),
        QueryJoinKind::Full => JoinForm::Both("JoinKind.FullOuter"),
        QueryJoinKind::LeftSemi => JoinForm::KeepsLeft(SEMI),
        QueryJoinKind::RightSemi => JoinForm::KeepsRight(SEMI),
        QueryJoinKind::LeftAnti => JoinForm::KeepsLeft(ANTI),
        QueryJoinKind::RightAnti => JoinForm::KeepsRight(ANTI),
    }
}

/// Query indexes in an order where every query comes after its `inputs`, which are lists of
/// indexes too. Queries that wait on each other in a cycle come last.
fn dependency_order(inputs: &[Vec<usize>]) -> Vec<usize> {
    let mut readers: Vec<Vec<usize>> = vec![Vec::new(); inputs.len()];
    let mut missing: Vec<usize> = Vec::with_capacity(inputs.len());
    let mut order: Vec<usize> = Vec::with_capacity(inputs.len());

    for (query, sources) in inputs.iter().enumerate() {
        missing.push(sources.len());
        if sources.is_empty() {
            order.push(query);
        }
        for source in sources {
            if let Some(list) = readers.get_mut(*source) {
                list.push(query);
            }
        }
    }

    let mut next = 0;
    while let Some(finished) = order.get(next).copied() {
        next += 1;
        for reader in readers.get(finished).into_iter().flatten() {
            let Some(count) = missing.get_mut(*reader) else {
                continue;
            };
            *count -= 1;
            if *count == 0 {
                order.push(*reader);
            }
        }
    }

    let in_cycle = missing.iter().enumerate().filter(|entry| *entry.1 > 0);
    order.extend(in_cycle.map(|entry| entry.0));
    order
}

#[cfg(test)]
mod tests;
