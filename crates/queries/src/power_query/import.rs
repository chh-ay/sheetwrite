//! Maps parsed section members to saved queries. Only exact supported forms
//! map; anything else keeps its original text span and a reason, and is never
//! evaluated. The supported forms are the ones the emitter writes plus the
//! common shapes of the same M functions (function reference:
//! <https://learn.microsoft.com/powerquery-m/power-query-m-function-reference>).

mod arguments;
mod source;
mod steps;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;

use sheetwrite_base::Axis;
use sheetwrite_document::address::{ColumnId, ColumnName};
use sheetwrite_document::document::ObjectId;
use sheetwrite_document::query::{QueryColumn, QueryColumns, QueryName, QuerySteps, SavedQuery};

use super::parse::{parse_section, Member};
use super::syntax::Kind;
use super::{dependency_order, Loss};
use crate::column::{Batch, Column};
use crate::limits::Limits;
use crate::name_index::NameIndex;
use arguments::{column_pairs, identifier};
use source::{typed_source, DeclaredColumn, TypedSource};
use steps::Builder;

/// Most columns of an imported table, as a worksheet has no more.
const COLUMN_COUNT_MAX: u32 = Axis::Column.length();
/// Most queries of one section; a workbook saves no more.
const QUERY_COUNT_MAX: usize = 1_024;
const SECTION_BYTES_MAX: usize = 4 * 1024 * 1024;
/// Per section. 1,000 queries with 20 steps over 100 columns visit about 10 million.
const COLUMN_VISIT_COUNT_MAX: usize = 1 << 30;

const FIRST_SUFFIX: u32 = 2;

/// A step keeps the number but not that M rounds it or reads `50%` as 0.5.
const NUMBER_TYPE_LOSS: &str = "number-type";
/// A saved query has no place for a member's attributes, such as its description.
const ATTRIBUTES_LOSS: &str = "attributes";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    pub member: String,
    /// Stable code for why the member was not imported, such as `step` or `dependency`.
    pub reason: &'static str,
    pub detail: String,
    pub span: Range<usize>,
}

#[derive(Debug, Default)]
pub struct SectionImport {
    /// Every query comes after the queries it joins.
    pub queries: Vec<SavedQuery>,
    pub losses: Vec<Loss>,
    pub unsupported: Vec<Unsupported>,
}

#[derive(Debug)]
struct Refusal {
    reason: &'static str,
    detail: String,
}

type Outcome<T> = Result<T, Refusal>;

fn refuse<T>(reason: &'static str, detail: &str) -> Outcome<T> {
    Err(refusal(reason, detail))
}

/// Out of line: the importer refuses in about a hundred places.
#[cold]
#[inline(never)]
fn refusal(reason: &'static str, detail: &str) -> Refusal {
    Refusal {
        reason,
        detail: detail.to_owned(),
    }
}

struct ColumnBudget {
    left: Cell<usize>,
}

impl ColumnBudget {
    fn spend(&self, visits: usize) -> Outcome<()> {
        match self.left.get().checked_sub(visits) {
            Some(left) => {
                self.left.set(left);
                Ok(())
            }
            None => refuse("limit", ""),
        }
    }
}

/// Taken ids, with the next suffix to try. They stay taken: in M a name can change its column.
#[derive(Default)]
struct ColumnIds {
    taken: BTreeMap<String, u32>,
}

impl ColumnIds {
    fn apart_from(joined: &[&Batch], budget: &ColumnBudget) -> Outcome<Self> {
        let mut ids = Self::default();
        for table in joined {
            budget.spend(table.columns().len())?;
            for column in table.columns() {
                ids.taken
                    .insert(column.id().as_str().to_owned(), FIRST_SUFFIX);
            }
        }

        Ok(ids)
    }

    fn columns(&mut self, declared: &[DeclaredColumn]) -> Outcome<QueryColumns> {
        if declared.is_empty() {
            return refuse("schema", "Table.TransformColumnTypes");
        }

        let columns = declared.iter().map(|(name, column_type)| {
            let (id, header) = self.column(name)?;
            Ok(QueryColumn {
                id,
                name: header,
                column_type: *column_type,
            })
        });

        QueryColumns::new(columns.collect::<Outcome<_>>()?).map_or_else(|| refuse("limit", ""), Ok)
    }

    /// An id for a new column with this name. Both are at most as long as Excel's names.
    fn column(&mut self, name: &str) -> Outcome<(ColumnId, ColumnName)> {
        ColumnId::new(&self.fresh(name))
            .zip(ColumnName::new(name))
            .map_or_else(|| refuse("limit", name), Ok)
    }

    fn fresh(&mut self, name: &str) -> String {
        let mut id = name.to_owned();
        if let Some(first_suffix) = self.taken.get(name).copied() {
            let mut suffix = first_suffix;
            while self.taken.contains_key(&id) {
                id = format!("{name} ({suffix})");
                suffix += 1;
            }
            self.taken.insert(name.to_owned(), suffix);
        }

        self.taken.insert(id.clone(), FIRST_SUFFIX);
        id
    }
}

struct ImportedMember {
    query: SavedQuery,
    output: Batch,
    losses: Vec<MemberLoss>,
}

/// The step of a loss, or `None` for the source or the whole query, and its code.
type MemberLoss = (Option<usize>, &'static str);

struct Inputs<'a> {
    outputs: &'a [(ObjectId, Batch)],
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
        origin,
        columns: declared,
        binding_count,
        loss,
    } = typed_source(bindings)?;
    let mut ids = ColumnIds::apart_from(&inputs.named, budget)?;
    let source = origin.with_columns(ids.columns(&declared)?)?;

    let mut builder = Builder {
        locals: body.local_names().collect(),
        inputs: inputs.outputs,
        limits: Limits::default(),
        budget,
        ids,
        table: source_table(source.columns())?,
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

    let (Some(id), Some(name)) = (ObjectId::new(&member.name), QueryName::new(&member.name)) else {
        return refuse("limit", "shared");
    };
    // The list also refuses a condition that is nested too deeply to be saved.
    let Some(steps) = QuerySteps::new(builder.steps) else {
        return refuse("limit", "Table.SelectRows");
    };

    let source_losses = loss
        .into_iter()
        .chain(member.has_attributes.then_some(ATTRIBUTES_LOSS));
    let losses = source_losses
        .map(|code| (None, code))
        .chain(builder.losses.iter().map(|entry| (Some(entry.0), entry.1)))
        .collect();
    Ok(ImportedMember {
        query: SavedQuery {
            id,
            name,
            source,
            steps,
            output: None,
        },
        output: builder.table,
        losses,
    })
}

fn source_table(columns: &QueryColumns) -> Outcome<Batch> {
    const FUNCTION: &str = "Table.TransformColumnTypes";

    let empty = columns
        .as_slice()
        .iter()
        .cloned()
        .map(Column::new)
        .collect();
    Batch::new(empty, 0, &Limits::default()).map_err(|issue| Refusal {
        reason: "plan",
        detail: format!("{FUNCTION}: {}", issue.code),
    })
}

/// Members that `member` may join, which are imported first.
fn named_members(member: &Member, position: usize, members: &NameIndex<'_>) -> Vec<usize> {
    let Ok(body) = &member.body else {
        return Vec::new();
    };

    let mut named = Vec::new();
    body.for_each_name(&mut |name| {
        if let Some(other) = members.position(name) {
            if other != position {
                named.push((other, name));
            }
        }
    });
    if named.is_empty() {
        return Vec::new();
    }

    let locals: Vec<&str> = body.local_names().collect();
    let local_index = NameIndex::new(&locals);
    named.retain(|entry| !local_index.contains(entry.1));
    named.into_iter().map(|entry| entry.0).collect()
}

/// Reads a section document; supported members become queries, the rest are
/// reported with their text spans. A malformed section fails as a whole.
pub fn import_section(text: &str) -> Result<SectionImport, &'static str> {
    if text.len() > SECTION_BYTES_MAX {
        return Err("limit");
    }

    let members = parse_section(text)?;
    let names: Vec<&str> = members.iter().map(|member| member.name.as_str()).collect();
    let positions = NameIndex::new(&names);
    let named: Vec<Vec<usize>> = members
        .iter()
        .enumerate()
        .map(|(position, member)| named_members(member, position, &positions))
        .collect();

    let budget = ColumnBudget {
        left: Cell::new(COLUMN_VISIT_COUNT_MAX),
    };
    let mut section = SectionImport::default();
    let mut outputs: Vec<(ObjectId, Batch)> = Vec::new();
    // The index in `outputs` of each member, or why it stays as text; `None` before its turn.
    let mut results: Vec<Option<Outcome<usize>>> = members.iter().map(|_| None).collect();

    for position in dependency_order(&named) {
        let (Some(member), Some(mentions)) = (members.get(position), named.get(position)) else {
            continue;
        };
        let inputs = Inputs {
            outputs: &outputs,
            named: mentions
                .iter()
                .filter_map(|other| results.get(*other)?.as_ref()?.as_ref().ok())
                .filter_map(|output| outputs.get(*output))
                .map(|entry| &entry.1)
                .collect(),
        };

        let result = import_member(member, &inputs, &budget).map(|imported| {
            let query = outputs.len();
            let losses = imported.losses.into_iter();
            section
                .losses
                .extend(losses.map(|(step, code)| Loss { query, step, code }));
            outputs.push((imported.query.id.clone(), imported.output));
            section.queries.push(imported.query);
            query
        });
        if let Some(slot) = results.get_mut(position) {
            *slot = Some(result);
        }
    }

    for (member, result) in members.into_iter().zip(results) {
        if let Some(Err(refusal)) = result {
            section.unsupported.push(Unsupported {
                member: member.name,
                reason: refusal.reason,
                detail: refusal.detail,
                span: member.span,
            });
        }
    }
    Ok(section)
}
