//! Power Query M translation for saved queries.
//!
//! Export writes one `section Section1;` document ([MS-QDEFF] 2.3.2). Import
//! reads M text with a bounded lexer and parser and maps only the exact
//! supported forms back to saved queries. Imported M is data: nothing in it
//! is evaluated, and no source is fetched while it is read.

mod emit;
mod expr;
mod import;
mod parse;
mod text;

pub use emit::{emit_section, Section};
pub use import::{import_section, SectionImport, Unsupported};

use crate::plan::{ColumnSpec, Diagnostic, JoinKind, Limits, Plan};
use crate::plan_wire::{definition, Cursor, PlanWire, PlanWriter, NO_COLUMN};
use crate::wire::{decode_type, encode_type};

const SOURCE_CSV: u32 = 1;
const SOURCE_JSON: u32 = 2;
const SOURCE_HOST: u32 = 3;

// What export writes and import must recognize.

/// Culture of every exported type conversion, so a refresh does not depend on the user's locale.
const CULTURE: &str = "en-US";
/// The `Encoding` option of `Csv.Document` takes a Windows code page; 65001 is UTF-8, the
/// encoding the engine reads.
const UTF8_CODE_PAGE: u32 = 65_001;
/// Row-index columns that an exported join adds, to sort its result into the engine's order.
const LEFT_ROW: &str = "Sheetwrite.LeftRow";
const RIGHT_ROW: &str = "Sheetwrite.RightRow";
/// Column of nested tables that an exported semi or anti join adds and removes again.
const MATCHES: &str = "Sheetwrite.Matches";
/// Reason of the M error that stands for a source the host supplies.
const HOST_SOURCE_REASON: &str = "Sheetwrite.HostSource";
const HOST_SOURCE_MESSAGE: &str = "The host application supplies this source.";

/// A place where the engine and Excel run a query differently, reported by export and import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    /// Position of the query in the list given to [`emit_section`] or read by
    /// [`import_section`].
    pub query: usize,
    /// Zero-based index of the step, or `None` when the difference is in the source or the
    /// query as a whole.
    pub step: Option<usize>,
    /// Stable code that names the difference, such as `member-name`.
    pub code: &'static str,
}

/// How M writes a plan's join. M joins with columns of both sides through `Table.Join`. There a
/// semi or anti join also returns the other side's columns, all null, and refuses names that
/// both sides have. `Table.NestedJoin` returns its first table's columns and one more, so a
/// join that keeps one side is written with that side first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinForm {
    /// `Table.Join` with this kind.
    Both(&'static str),
    /// `Table.NestedJoin` with this kind; the kept table comes first.
    KeepsLeft(&'static str),
    KeepsRight(&'static str),
}

const fn join_form(join: JoinKind) -> JoinForm {
    const SEMI: &str = "JoinKind.LeftSemi";
    const ANTI: &str = "JoinKind.LeftAnti";

    match join {
        JoinKind::Inner => JoinForm::Both("JoinKind.Inner"),
        JoinKind::Left => JoinForm::Both("JoinKind.LeftOuter"),
        JoinKind::Right => JoinForm::Both("JoinKind.RightOuter"),
        JoinKind::Full => JoinForm::Both("JoinKind.FullOuter"),
        JoinKind::LeftSemi => JoinForm::KeepsLeft(SEMI),
        JoinKind::RightSemi => JoinForm::KeepsRight(SEMI),
        JoinKind::LeftAnti => JoinForm::KeepsLeft(ANTI),
        JoinKind::RightAnti => JoinForm::KeepsRight(ANTI),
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

/// How a saved query reads its data; mirrors `SavedQuerySource` in core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MSourceKind {
    /// Delimited text, read with these options.
    Csv {
        delimiter: u8,
        /// Whether the first record names the columns.
        headers: bool,
        /// Whether an empty field reads as null rather than empty text.
        empty_is_null: bool,
    },
    /// A JSON document whose rows are the objects of one array.
    Json {
        /// Member names leading from the root to the row array.
        path: Vec<String>,
    },
    /// Rows the host supplies, such as a worksheet table.
    Host,
}

/// Where a saved query reads its rows and the columns it declares.
#[derive(Clone, Debug)]
pub struct MSource {
    /// How the source bytes are parsed.
    pub kind: MSourceKind,
    /// The host's id for the source.
    pub source_id: String,
    /// Where the host loads the source from, such as a URL; the engine never fetches it.
    pub locator: Option<String>,
    /// Declared columns, in source order.
    pub columns: Vec<ColumnSpec>,
}

/// One saved query as the codec sees it; join inputs name other query IDs.
#[derive(Clone, Debug)]
pub struct MQuery {
    /// Stable id that join steps of other queries refer to.
    pub id: String,
    /// Display name, written as the M member name.
    pub name: String,
    pub source: MSource,
    /// Steps applied to the source rows, in order.
    pub steps: Plan,
    /// Output table name, if any. Query-list lanes carry it; the M section text does not, so
    /// `import_section` sets it to `None`.
    pub output: Option<String>,
}

fn optional_string(cursor: &mut Cursor<'_>) -> Result<Option<String>, Diagnostic> {
    // Absent strings use the same sentinel as an aggregate without a column.
    let index = cursor.code()?;
    if index == NO_COLUMN {
        return Ok(None);
    }

    cursor.string_at(index).map(Some)
}

fn flag(cursor: &mut Cursor<'_>) -> Result<bool, Diagnostic> {
    match cursor.code()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(definition()),
    }
}

fn query(cursor: &mut Cursor<'_>, limits: &Limits) -> Result<MQuery, Diagnostic> {
    let id = cursor.string()?;
    let name = cursor.string()?;
    let kind_code = cursor.code()?;
    let source_id = cursor.string()?;
    let locator = optional_string(cursor)?;
    let count = cursor.count()?;
    let mut columns = Vec::with_capacity(count);
    for _ in 0..count {
        let id = cursor.string()?;
        let name = cursor.string()?;
        let column_type = u8::try_from(cursor.code()?)
            .ok()
            .and_then(|code| decode_type(code).ok())
            .ok_or_else(definition)?;
        columns.push(ColumnSpec {
            id,
            name,
            column_type,
        });
    }

    let kind = match kind_code {
        SOURCE_CSV => MSourceKind::Csv {
            delimiter: u8::try_from(cursor.code()?).ok().ok_or_else(definition)?,
            headers: flag(cursor)?,
            empty_is_null: flag(cursor)?,
        },
        SOURCE_JSON => MSourceKind::Json {
            path: cursor.strings()?,
        },
        SOURCE_HOST => MSourceKind::Host,
        _ => return Err(definition()),
    };
    let output = optional_string(cursor)?;
    let steps = cursor.steps(limits)?;

    Ok(MQuery {
        id,
        name,
        source: MSource {
            kind,
            source_id,
            locator,
            columns,
        },
        steps,
        output,
    })
}

/// Decodes the query list lanes the host encoder writes: a query count, then each query.
pub fn decode_queries(wire: PlanWire<'_>, limits: &Limits) -> Result<Vec<MQuery>, Diagnostic> {
    let mut cursor = Cursor::new(wire)?;
    let count = cursor.count()?;
    let queries = (0..count)
        .map(|_| query(&mut cursor, limits))
        .collect::<Result<Vec<_>, _>>()?;

    if !cursor.finished() {
        return Err(definition());
    }

    Ok(queries)
}

/// Encodes queries in the same lane layout, for the host decoder.
pub(crate) fn encode_queries(queries: &[MQuery], writer: &mut PlanWriter) {
    writer.code_usize(queries.len());

    for query in queries {
        writer.string(&query.id);
        writer.string(&query.name);

        let source = &query.source;
        writer.code(match source.kind {
            MSourceKind::Csv { .. } => SOURCE_CSV,
            MSourceKind::Json { .. } => SOURCE_JSON,
            MSourceKind::Host => SOURCE_HOST,
        });
        writer.string(&source.source_id);
        writer.optional_string(source.locator.as_deref());
        writer.code_usize(source.columns.len());
        for column in &source.columns {
            writer.string(&column.id);
            writer.string(&column.name);
            writer.code(u32::from(encode_type(column.column_type)));
        }

        match &source.kind {
            MSourceKind::Csv {
                delimiter,
                headers,
                empty_is_null,
            } => {
                writer.code(u32::from(*delimiter));
                writer.code(u32::from(*headers));
                writer.code(u32::from(*empty_is_null));
            }
            MSourceKind::Json { path } => writer.strings(path),
            MSourceKind::Host => {}
        }

        writer.optional_string(query.output.as_deref());
        writer.steps(&query.steps);
    }
}

#[cfg(test)]
mod tests;
