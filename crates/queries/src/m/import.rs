//! Maps parsed section members to saved queries. Only exact supported forms
//! map; anything else keeps its original text span and a reason, and is never
//! evaluated. The supported forms are the ones the emitter writes plus the
//! common shapes of the same M functions (function reference:
//! <https://learn.microsoft.com/powerquery-m/power-query-m-function-reference>).
//!
//! Nothing in a member is dropped without a message: after its forms map, a
//! member with a part that no code read is refused (see `expr.rs`).

mod forms;
mod source;
mod steps;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::expr::Kind;
use super::parse::{parse_section, Member};
use super::{dependency_order, Loss, MQuery, MSource};
use crate::column::{Batch, Column};
use crate::plan::{ColumnSpec, Limits};
use forms::{column_pairs, identifier};
use source::{typed_source, TypedSource};
use steps::Builder;

/// Most columns of an imported table, as a worksheet has no more.
const COLUMN_COUNT_MAX: u16 = 16_384;
/// Most queries of one section; a workbook saves no more.
const QUERY_COUNT_MAX: usize = 1_024;
/// Bounds the work for one section: how many columns all its steps and name lookups may visit.
/// A section of 1,000 queries with 20 steps over 100 columns visits about 10 million.
const COLUMN_VISIT_COUNT_MAX: usize = 1 << 30;

/// The plan keeps the number but not that M rounds it or reads `50%` as 0.5.
const NUMBER_TYPE_LOSS: &str = "number-type";
/// The plan has no place for a member's attributes, such as the description of a query.
const ATTRIBUTES_LOSS: &str = "attributes";

/// A member that is kept as text, with the reason and the M function involved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    /// The member name as written in the section.
    pub member: String,
    /// Stable code for why the member was not imported, such as `step` or `dependency`.
    pub reason: &'static str,
    /// The M function or form that is outside the supported subset, if one is known.
    pub detail: String,
    /// Byte range of the member's text in the section document.
    pub span: Range<usize>,
}

/// The queries of a section and what could not be kept of it.
#[derive(Debug, Default)]
pub struct SectionImport {
    /// Every query comes after the queries it joins.
    pub queries: Vec<MQuery>,
    /// Where the engine runs an imported query differently from Excel.
    pub losses: Vec<Loss>,
    /// Members that stay as text, in document order.
    pub unsupported: Vec<Unsupported>,
}

/// Why a member stays as text.
#[derive(Debug)]
struct Refusal {
    reason: &'static str,
    detail: String,
}

type Outcome<T> = Result<T, Refusal>;

fn refuse<T>(reason: &'static str, detail: impl Into<String>) -> Outcome<T> {
    Err(Refusal {
        reason,
        detail: detail.into(),
    })
}

/// Column visits left for the section.
struct ColumnBudget {
    left: Cell<usize>,
}

impl ColumnBudget {
    fn spend(&self, columns: &[Column]) -> Outcome<()> {
        match self.left.get().checked_sub(columns.len()) {
            Some(left) => {
                self.left.set(left);
                Ok(())
            }
            None => refuse("limit", ""),
        }
    }
}

/// Makes the column ids of one query. M has only names, and a name can move to another column,
/// so an id is taken once and never again, even after its column is gone. The ids of the
/// queries this one joins are taken from the start, because a join brings those columns in.
struct ColumnIds {
    taken: BTreeSet<String>,
}

impl ColumnIds {
    /// A new id that starts with `name`, to keep a plan readable.
    fn fresh(&mut self, name: &str) -> String {
        let mut id = name.to_owned();
        let mut suffix = 2;
        while !self.taken.insert(id.clone()) {
            id = format!("{name} ({suffix})");
            suffix += 1;
        }

        id
    }
}

/// A query with its output columns, as a table without rows, for the queries that join it.
struct ImportedMember {
    query: MQuery,
    output: Batch,
    losses: Vec<(Option<usize>, &'static str)>,
}

/// The other queries of the section that a member may join.
struct Inputs<'a> {
    /// Every query imported so far, by id.
    outputs: &'a [(String, Batch)],
    /// The ones among them that this member names.
    named: Vec<&'a Batch>,
}

fn import_member(
    member: &Member,
    inputs: &Inputs<'_>,
    budget: &ColumnBudget,
) -> Outcome<ImportedMember> {
    let body = match &member.body {
        Ok(body) => body,
        Err(reason) => return refuse(reason, "syntax"),
    };
    if inputs.outputs.len() >= QUERY_COUNT_MAX {
        return refuse("limit", "");
    }
    let Kind::Let(bindings, result) = body.read() else {
        return refuse("expression", body.function_name());
    };

    let TypedSource {
        kind,
        source_id,
        locator,
        columns: declared,
        binding_count,
        loss,
    } = typed_source(bindings)?;
    let mut ids = ColumnIds {
        taken: inputs
            .named
            .iter()
            .flat_map(|output| output.columns())
            .map(|column| column.id().to_owned())
            .collect(),
    };
    let columns: Vec<ColumnSpec> = declared
        .into_iter()
        .map(|(name, column_type)| ColumnSpec {
            id: ids.fresh(&name),
            name,
            column_type,
        })
        .collect();

    let mut builder = Builder {
        locals: body.local_names().collect(),
        inputs: inputs.outputs,
        limits: Limits::default(),
        budget,
        ids,
        table: source_table(&columns)?,
        steps: Vec::new(),
        losses: Vec::new(),
    };
    let (source_bindings, step_bindings) = bindings.split_at(binding_count);
    let mut previous = source_bindings
        .last()
        .map_or("", |binding| binding.0.as_str());
    for (name, expression) in step_bindings {
        builder.binding(expression, previous)?;
        previous = name;
    }

    if identifier(result) != Some(previous) {
        return refuse("expression", "in");
    }
    if let Some(function) = body.unread("let") {
        return refuse("argument", function);
    }

    let source_losses = loss
        .into_iter()
        .chain(member.has_attributes.then_some(ATTRIBUTES_LOSS));
    Ok(ImportedMember {
        losses: source_losses
            .map(|code| (None, code))
            .chain(builder.losses.iter().map(|entry| (Some(entry.0), entry.1)))
            .collect(),
        query: MQuery {
            id: member.name.clone(),
            name: member.name.clone(),
            source: MSource {
                kind,
                source_id,
                locator,
                columns,
            },
            steps: builder.steps,
            output: None,
        },
        output: builder.table,
    })
}

/// The source columns as a table without rows, which checks their names as the engine does.
fn source_table(columns: &[ColumnSpec]) -> Outcome<Batch> {
    const FUNCTION: &str = "Table.TransformColumnTypes";

    if columns.is_empty() {
        return refuse("schema", FUNCTION);
    }
    if columns.len() > usize::from(COLUMN_COUNT_MAX) {
        return refuse("limit", FUNCTION);
    }

    let empty = columns.iter().cloned().map(Column::new).collect();
    Batch::new(empty, 0, &Limits::default()).map_err(|issue| Refusal {
        reason: "plan",
        detail: format!("{FUNCTION}: {}", issue.code),
    })
}

/// The positions of the other members that `member` names. It may join these, so they are
/// imported first.
fn named_members(member: &Member, position: usize, members: &BTreeMap<&str, usize>) -> Vec<usize> {
    let Ok(body) = &member.body else {
        return Vec::new();
    };

    let locals: BTreeSet<&str> = body.local_names().collect();
    let mut named = BTreeSet::new();
    body.for_each_name(&mut |name| {
        if let Some(other) = members.get(name) {
            if *other != position && !locals.contains(name) {
                named.insert(*other);
            }
        }
    });
    named.into_iter().collect()
}

/// Reads a section document; supported members become queries, the rest are
/// reported with their text spans. A malformed section fails as a whole.
pub fn import_section(text: &str) -> Result<SectionImport, &'static str> {
    let members = parse_section(text)?;
    let positions: BTreeMap<&str, usize> = members
        .iter()
        .enumerate()
        .map(|(position, member)| (member.name.as_str(), position))
        .collect();
    let named: Vec<Vec<usize>> = members
        .iter()
        .enumerate()
        .map(|(position, member)| named_members(member, position, &positions))
        .collect();

    let budget = ColumnBudget {
        left: Cell::new(COLUMN_VISIT_COUNT_MAX),
    };
    let mut section = SectionImport::default();
    let mut outputs: Vec<(String, Batch)> = Vec::new();
    // Where the output of each imported member stands in `outputs`, by member position.
    let mut output_positions: BTreeMap<usize, usize> = BTreeMap::new();

    for position in dependency_order(&named) {
        let (Some(member), Some(names)) = (members.get(position), named.get(position)) else {
            continue;
        };
        let inputs = Inputs {
            outputs: &outputs,
            named: names
                .iter()
                .filter_map(|other| outputs.get(*output_positions.get(other)?))
                .map(|entry| &entry.1)
                .collect(),
        };

        match import_member(member, &inputs, &budget) {
            Ok(imported) => {
                let query = section.queries.len();
                let losses = imported.losses.into_iter();
                section
                    .losses
                    .extend(losses.map(|(step, code)| Loss { query, step, code }));
                output_positions.insert(position, outputs.len());
                outputs.push((imported.query.id.clone(), imported.output));
                section.queries.push(imported.query);
            }
            Err(refusal) => section.unsupported.push(Unsupported {
                member: member.name.clone(),
                reason: refusal.reason,
                detail: refusal.detail,
                span: member.span.clone(),
            }),
        }
    }

    section
        .unsupported
        .sort_unstable_by_key(|entry| entry.span.start);
    Ok(section)
}
