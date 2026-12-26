//! Writes saved queries as one Power Query section. Each step becomes one `let`
//! binding, built only from functions documented in the M function reference:
//! <https://learn.microsoft.com/powerquery-m/power-query-m-function-reference>
//!
//! Where an M default differs from the engine, the binding says so explicitly.
//! `Table.Group` and `Table.Join` do not promise a row order, and `Table.Sort`
//! does not promise to keep the order of equal keys. So joins sort by keys and
//! then by added row-index columns, and groups sort by their keys, which gives
//! the engine's order.

use sheetwrite_base::text::name_key;
use sheetwrite_document::address::ColumnId;
use sheetwrite_document::cells::ScalarValue;
use sheetwrite_document::document::ObjectId;
use sheetwrite_document::query::CsvSource;
use sheetwrite_document::query::PublicLocator;
use sheetwrite_document::query::QueryColumnIds;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryColumns;
use sheetwrite_document::query::QueryCondition;
use sheetwrite_document::query::QueryConditions;
use sheetwrite_document::query::QueryGrouping;
use sheetwrite_document::query::QueryJoin;
use sheetwrite_document::query::QueryJoinKind;
use sheetwrite_document::query::QueryOperator;
use sheetwrite_document::query::QueryRename;
use sheetwrite_document::query::QueryRenames;
use sheetwrite_document::query::QuerySource;
use sheetwrite_document::query::QueryStep;
use sheetwrite_document::query::QuerySummary;
use sheetwrite_document::query::QueryTypeChange;
use sheetwrite_document::query::QueryUnpivot;
use sheetwrite_document::query::RecordPath;
use sheetwrite_document::query::SavedQuery;
use sheetwrite_document::query::SourceId;

use super::literal_text::{field, identifier, member_name, text};
use super::{
    conversion_loss, dependency_order, join_form, source_loss, table_without_rows, JoinForm, Loss,
    CULTURE, HOST_SOURCE_MESSAGE, HOST_SOURCE_REASON, LEFT_ROW, MATCHES, RIGHT_ROW, UTF8_CODE_PAGE,
};
use crate::buffers::at;
use crate::column::{number_text_family, Batch, Column};
use crate::execute::columns_after;
use crate::limits::{Diagnostic, Limits};

const FAILURE_REASON: &str = "Sheetwrite.QueryFailure";
/// The query ends in an error, as it does in a run.
const FAILURE_LOSS: &str = "query-error";

#[derive(Debug)]
pub struct Section {
    pub text: String,
    pub members: Vec<String>,
    pub losses: Vec<Loss>,
}

const fn type_value(kind: QueryColumnType) -> &'static str {
    match kind {
        QueryColumnType::Number => "type number",
        QueryColumnType::Logical => "type logical",
        QueryColumnType::Text => "type text",
        QueryColumnType::Date => "type date",
        QueryColumnType::DateTime => "type datetime",
        QueryColumnType::Mixed => "type any",
    }
}

fn name_list(out: &mut String, names: &[&str]) {
    out.push('{');
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }

        text(out, name);
    }
    out.push('}');
}

fn type_conversion(input: &str, name: &str, column_type: QueryColumnType) -> String {
    let mut conversion = String::from("Table.TransformColumnTypes(");
    conversion.push_str(input);
    conversion.push_str(", {{");
    text(&mut conversion, name);
    conversion.push_str(", ");
    conversion.push_str(type_value(column_type));
    conversion.push_str("}}, ");
    text(&mut conversion, CULTURE);
    conversion.push(')');
    conversion
}

struct Bindings<'a> {
    /// Names of the section's members. Inside a `let`, its bindings hide members of the same
    /// name, so a binding takes another name and a join still reaches the member.
    members: &'a [String],
    list: Vec<(String, String)>,
}

impl Bindings<'_> {
    fn push(&mut self, base: &str, expression: String) {
        let mut name = base.to_owned();
        let mut suffix = 2;
        while self.members.contains(&name) {
            name = format!("{base} ({suffix})");
            suffix += 1;
        }

        self.list.push((name, expression));
    }

    fn last(&self) -> String {
        let mut last = String::new();
        if let Some((name, _)) = self.list.last() {
            identifier(&mut last, name);
        }

        last
    }
}

fn column<'t>(table: &'t Batch, id: &ColumnId) -> Result<&'t Column, Diagnostic> {
    at(table.columns(), table.all_rows().column_index(id)?)
}

fn column_name<'t>(table: &'t Batch, id: &ColumnId) -> Result<&'t str, Diagnostic> {
    column(table, id).map(Column::name)
}

fn column_names<'t>(table: &'t Batch, ids: &QueryColumnIds) -> Result<Vec<&'t str>, Diagnostic> {
    ids.as_slice()
        .iter()
        .map(|id| column_name(table, id))
        .collect()
}

/// Another query of the section that a step can join.
struct Joinable<'a> {
    member: &'a str,
    table: &'a Batch,
}

/// Writes one step on the columns of `table`, as they are before it.
struct StepWriter<'a> {
    input: &'a str,
    table: &'a Batch,
    written: &'a Written<'a>,
}

impl StepWriter<'_> {
    fn literal(out: &mut String, literal: &ScalarValue) {
        match literal {
            ScalarValue::Null => out.push_str("null"),
            ScalarValue::Logical(true) => out.push_str("true"),
            ScalarValue::Logical(false) => out.push_str("false"),
            ScalarValue::Number(value) => number_text_family(out, value.get()),
            ScalarValue::Text(value) => text(out, value.as_str()),
        }
    }

    fn condition(&self, out: &mut String, condition: &QueryCondition) -> Result<(), Diagnostic> {
        match condition {
            QueryCondition::Compare(comparison) => {
                field(out, column_name(self.table, &comparison.column_id)?);
                out.push_str(match comparison.operator {
                    QueryOperator::Equal => " = ",
                    QueryOperator::NotEqual => " <> ",
                    QueryOperator::Less => " < ",
                    QueryOperator::LessOrEqual => " <= ",
                    QueryOperator::Greater => " > ",
                    QueryOperator::GreaterOrEqual => " >= ",
                });
                Self::literal(out, &comparison.value);
            }
            QueryCondition::IsNull(id) => {
                field(out, column_name(self.table, id)?);
                out.push_str(" = null");
            }
            QueryCondition::IsTrue(id) => field(out, column_name(self.table, id)?),
            QueryCondition::Contains(search) => {
                out.push_str("Text.Contains(");
                field(out, column_name(self.table, &search.column_id)?);
                out.push_str(", ");
                text(out, &search.text);
                out.push(')');
            }
            QueryCondition::And(conditions) => self.junction(out, conditions, true)?,
            QueryCondition::Or(conditions) => self.junction(out, conditions, false)?,
            QueryCondition::Not(inner) => {
                out.push_str("not (");
                self.condition(out, inner)?;
                out.push(')');
            }
        }

        Ok(())
    }

    fn junction(
        &self,
        out: &mut String,
        conditions: &QueryConditions,
        is_and: bool,
    ) -> Result<(), Diagnostic> {
        // An empty conjunction is true and an empty disjunction is false, as in a run.
        if conditions.as_slice().is_empty() {
            out.push_str(if is_and { "true" } else { "false" });
            return Ok(());
        }

        let operator = if is_and { " and " } else { " or " };
        out.push('(');
        for (index, child) in conditions.as_slice().iter().enumerate() {
            if index > 0 {
                out.push_str(operator);
            }

            out.push('(');
            self.condition(out, child)?;
            out.push(')');
        }
        out.push(')');
        Ok(())
    }

    fn sort(out: &mut String, input: &str, names: &[&str]) {
        out.push_str("Table.Sort(");
        out.push_str(input);
        out.push_str(", {");
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }

            out.push('{');
            text(out, name);
            out.push_str(", Order.Ascending}");
        }
        out.push_str("})");
    }

    fn step(&self, step: &QueryStep) -> Result<String, Diagnostic> {
        let mut out = String::new();
        self.write_step(&mut out, step)?;
        Ok(out)
    }

    fn write_step(&self, out: &mut String, step: &QueryStep) -> Result<(), Diagnostic> {
        match step {
            QueryStep::Filter(condition) => {
                // A null condition drops the row, in M as in a run.
                out.push_str("Table.SelectRows(");
                out.push_str(self.input);
                out.push_str(", each ");
                self.condition(out, condition)?;
                out.push(')');
            }
            QueryStep::Select(ids) => {
                out.push_str("Table.SelectColumns(");
                out.push_str(self.input);
                out.push_str(", ");
                name_list(out, &column_names(self.table, ids)?);
                out.push(')');
            }
            QueryStep::Rename(renames) => self.rename(out, renames)?,
            QueryStep::ChangeType(QueryTypeChange {
                column_id,
                column_type,
                turns_errors_into_null,
            }) => {
                let name = column_name(self.table, column_id)?;
                let conversion = type_conversion(self.input, name, *column_type);

                if *turns_errors_into_null {
                    out.push_str("Table.ReplaceErrorValues(");
                    out.push_str(&conversion);
                    out.push_str(", {{");
                    text(out, name);
                    out.push_str(", null}})");
                } else {
                    out.push_str(&conversion);
                }
            }
            QueryStep::Join(join) => self.join(out, join)?,
            QueryStep::Group(grouping) => self.group(out, grouping)?,
            QueryStep::Unpivot(QueryUnpivot {
                column_ids,
                name_column,
                value_column,
            }) => {
                out.push_str("Table.Unpivot(");
                out.push_str(self.input);
                out.push_str(", ");
                name_list(out, &column_names(self.table, column_ids)?);
                out.push_str(", ");
                text(out, name_column.name.as_str());
                out.push_str(", ");
                text(out, value_column.name.as_str());
                out.push(')');
            }
        }

        Ok(())
    }

    fn rename(&self, out: &mut String, renames: &QueryRenames) -> Result<(), Diagnostic> {
        out.push_str("Table.RenameColumns(");
        out.push_str(self.input);
        out.push_str(", {");
        for (position, QueryRename { column_id, name }) in renames.as_slice().iter().enumerate() {
            if position > 0 {
                out.push_str(", ");
            }

            out.push('{');
            text(out, column_name(self.table, column_id)?);
            out.push_str(", ");
            text(out, name.as_str());
            out.push('}');
        }
        out.push_str("})");
        Ok(())
    }

    fn group(&self, out: &mut String, grouping: &QueryGrouping) -> Result<(), Diagnostic> {
        let keys = column_names(self.table, &grouping.key_column_ids)?;
        let mut grouped = String::from("Table.Group(");
        grouped.push_str(self.input);
        grouped.push_str(", ");
        name_list(&mut grouped, &keys);
        grouped.push_str(", {");

        for (position, aggregate) in grouping.aggregates.as_slice().iter().enumerate() {
            if position > 0 {
                grouped.push_str(", ");
            }

            let (function, source) = match &aggregate.summary {
                QuerySummary::RowCount(_) => ("Table.RowCount", None),
                QuerySummary::ValueCount(id) => ("List.NonNullCount", Some(id)),
                QuerySummary::Sum(id) => ("List.Sum", Some(id)),
                QuerySummary::Average(id) => ("List.Average", Some(id)),
                QuerySummary::Min(id) => ("List.Min", Some(id)),
                QuerySummary::Max(id) => ("List.Max", Some(id)),
            };
            grouped.push('{');
            text(&mut grouped, aggregate.name.as_str());
            grouped.push_str(", each ");
            grouped.push_str(function);
            grouped.push('(');
            match source {
                Some(id) => field(&mut grouped, column_name(self.table, id)?),
                None => grouped.push('_'),
            }
            grouped.push_str(")}");
        }
        grouped.push_str("})");

        Self::sort(out, &grouped, &keys);
        Ok(())
    }

    fn join(&self, out: &mut String, step: &QueryJoin) -> Result<(), Diagnostic> {
        let (join, keys) = (step.kind, step.keys.as_slice());
        let other = self
            .written
            .joinable(&step.query_id)
            .ok_or_else(|| Diagnostic::new("input"))?;
        let mut member = String::new();
        identifier(&mut member, other.member);
        let left_names: Vec<&str> = keys
            .iter()
            .map(|key| column_name(self.table, &key.left_column_id))
            .collect::<Result<_, _>>()?;
        let right_names: Vec<&str> = keys
            .iter()
            .map(|key| column_name(other.table, &key.right_column_id))
            .collect::<Result<_, _>>()?;
        let left = (self.input, left_names.as_slice());
        let right_side = (member.as_str(), right_names.as_slice());
        let (joined, keys_kept, helpers) = match join_form(join) {
            JoinForm::Both(kind) => (
                indexed_join(left, right_side, kind),
                &left_names,
                [LEFT_ROW, RIGHT_ROW].as_slice(),
            ),
            JoinForm::KeepsLeft(kind) => (
                filtering_join(left, right_side, kind),
                &left_names,
                [LEFT_ROW].as_slice(),
            ),
            JoinForm::KeepsRight(kind) => (
                filtering_join(right_side, left, kind),
                &right_names,
                [LEFT_ROW].as_slice(),
            ),
        };
        let order: Vec<&str> = keys_kept.iter().chain(helpers).copied().collect();
        let mut sorted = String::new();
        Self::sort(&mut sorted, &joined, &order);
        out.push_str("Table.RemoveColumns(");
        out.push_str(&sorted);
        out.push_str(", ");
        if matches!(join_form(join), JoinForm::Both(_)) {
            name_list(out, helpers);
        } else {
            name_list(out, &[LEFT_ROW, MATCHES]);
        }
        out.push(')');
        Ok(())
    }
}

fn step_loss(step: &QueryStep, table: &Batch) -> Result<Option<&'static str>, Diagnostic> {
    Ok(match step {
        QueryStep::ChangeType(change) => {
            let own = column(table, &change.column_id)?.column_type();
            conversion_loss(own, change.column_type)
        }
        // Unmatched right rows have null left keys in M, so they sort first instead of by key.
        QueryStep::Join(join) => matches!(join.kind, QueryJoinKind::Right | QueryJoinKind::Full)
            .then_some("outer-join-order"),
        QueryStep::Filter(_)
        | QueryStep::Select(_)
        | QueryStep::Rename(_)
        | QueryStep::Group(_)
        | QueryStep::Unpivot(_) => None,
    })
}

type JoinSide<'a> = (&'a str, &'a [&'a str]);

fn indexed_side(out: &mut String, side: JoinSide<'_>, helper: &str) {
    out.push_str("Table.AddIndexColumn(");
    out.push_str(side.0);
    out.push_str(", ");
    text(out, helper);
    out.push_str(", 0, 1), ");
    name_list(out, side.1);
}

fn indexed_join(left: JoinSide<'_>, right: JoinSide<'_>, kind: &str) -> String {
    let mut joined = String::from("Table.Join(");
    indexed_side(&mut joined, left, LEFT_ROW);
    joined.push_str(", ");
    indexed_side(&mut joined, right, RIGHT_ROW);
    joined.push_str(", ");
    joined.push_str(kind);
    joined.push(')');
    joined
}

fn filtering_join(kept: JoinSide<'_>, other: JoinSide<'_>, kind: &str) -> String {
    let mut joined = String::from("Table.NestedJoin(");
    indexed_side(&mut joined, kept, LEFT_ROW);
    joined.push_str(", ");
    joined.push_str(other.0);
    joined.push_str(", ");
    name_list(&mut joined, other.1);
    joined.push_str(", ");
    text(&mut joined, MATCHES);
    joined.push_str(", ");
    joined.push_str(kind);
    joined.push(')');
    joined
}

/// Returns the loss of a source that M has no connector for.
fn source_steps(source: &QuerySource, bindings: &mut Bindings<'_>) -> Option<&'static str> {
    let columns = source.columns();
    let names: Vec<&str> = columns
        .as_slice()
        .iter()
        .map(|column| column.name.as_str())
        .collect();

    // Without a connector, the query evaluates to an error that names the source, and refresh
    // in Excel reports it.
    let without_connector = |bindings: &mut Bindings<'_>, source_id: &SourceId| {
        let detail = ("SourceId", source_id.as_str());
        let error = error_record(HOST_SOURCE_REASON, HOST_SOURCE_MESSAGE, detail);
        bindings.push("Source", error);
    };
    let mut loss = None;
    match source {
        QuerySource::Host(host) => {
            loss = Some("host-source");
            without_connector(bindings, &host.source_id);
        }
        QuerySource::Csv(csv) => {
            if let Some(contents) = fetched(csv.locator.as_ref()) {
                csv_steps(&contents, csv, &names, bindings);
            } else {
                loss = Some("source-locator");
                without_connector(bindings, &csv.source_id);
            }
        }
        QuerySource::Json(json) => {
            if let Some(contents) = fetched(json.locator.as_ref()) {
                json_steps(&contents, &json.path, &names, bindings);
            } else {
                loss = Some("source-locator");
                without_connector(bindings, &json.source_id);
            }
        }
    }

    typed_binding(columns, bindings);
    loss
}

/// M reads a file from the web, and nothing from an address of another kind.
fn fetched(locator: Option<&PublicLocator>) -> Option<String> {
    let address = locator?.as_str();
    if !address.starts_with("https://") && !address.starts_with("http://") {
        return None;
    }

    let mut contents = String::from("Web.Contents(");
    text(&mut contents, address);
    contents.push(')');
    Some(contents)
}

fn csv_steps(contents: &str, source: &CsvSource, names: &[&str], bindings: &mut Bindings<'_>) {
    // Csv.Document options record: https://learn.microsoft.com/powerquery-m/csv-document
    let mut document = String::from("Csv.Document(");
    document.push_str(contents);
    document.push_str(", [Delimiter = ");
    let delimiter = char::from(source.delimiter.character());
    text(&mut document, &delimiter.to_string());
    if source.has_no_header_row {
        // Declared columns pad short records with null and drop extra fields, as a run does.
        document.push_str(&format!(", Columns = {}", names.len()));
    }
    document.push_str(&format!(
        ", Encoding = {UTF8_CODE_PAGE}, QuoteStyle = QuoteStyle.Csv])"
    ));
    bindings.push("Source", document);

    if source.has_no_header_row {
        let renamed = numbered_renames(&bindings.last(), names);
        bindings.push("Selected", renamed);
    } else {
        let promoted = format!(
            "Table.PromoteHeaders({}, [PromoteAllScalars = true])",
            bindings.last()
        );
        bindings.push("Promoted", promoted);
        let mut selected = format!("Table.SelectColumns({}, ", bindings.last());
        name_list(&mut selected, names);
        selected.push(')');
        bindings.push("Selected", selected);
    }

    if !source.keeps_empty_text {
        let mut blanks = format!(
            "Table.ReplaceValue({}, \"\", null, Replacer.ReplaceValue, ",
            bindings.last()
        );
        name_list(&mut blanks, names);
        blanks.push(')');
        bindings.push("Blanks", blanks);
    }
}

fn error_record(reason: &str, message: &str, (detail, value): (&str, &str)) -> String {
    let mut expression = String::from("error Error.Record(");
    text(&mut expression, reason);
    expression.push_str(", ");
    text(&mut expression, message);
    expression.push_str(&format!(", [{detail} = "));
    text(&mut expression, value);
    expression.push_str("])");
    expression
}

/// What stands in place of a step that can't run. Without the step, Excel would show rows that
/// it leaves out.
fn failure_error(issue: &Diagnostic) -> String {
    let message = "This query does not run in Sheetwrite either.";
    let column = issue.column.as_deref().unwrap_or_default();
    let cause = format!("{} {column}", issue.code);
    error_record(FAILURE_REASON, message, ("Cause", cause.trim_end()))
}

fn numbered_renames(input: &str, names: &[&str]) -> String {
    let mut named = format!("Table.RenameColumns({input}, {{");
    for (position, name) in names.iter().enumerate() {
        if position > 0 {
            named.push_str(", ");
        }

        named.push('{');
        text(&mut named, &format!("Column{}", position + 1));
        named.push_str(", ");
        text(&mut named, name);
        named.push('}');
    }
    named.push_str("})");
    named
}

fn json_steps(contents: &str, path: &RecordPath, names: &[&str], bindings: &mut Bindings<'_>) {
    bindings.push("Source", format!("Json.Document({contents})"));
    let mut records = bindings.last();
    for member in path.as_slice() {
        field(&mut records, member);
    }

    // Missing fields are null, and fields outside the schema are ignored, as in a run.
    let mut table = String::from("Table.FromRecords(");
    table.push_str(&records);
    table.push_str(", ");
    name_list(&mut table, names);
    table.push_str(", MissingField.UseNull)");
    bindings.push("Selected", table);
}

fn typed_binding(columns: &QueryColumns, bindings: &mut Bindings<'_>) {
    let mut typed = format!("Table.TransformColumnTypes({}, {{", bindings.last());
    for (position, column) in columns.as_slice().iter().enumerate() {
        if position > 0 {
            typed.push_str(", ");
        }

        typed.push('{');
        text(&mut typed, column.name.as_str());
        typed.push_str(", ");
        typed.push_str(type_value(column.column_type));
        typed.push('}');
    }
    typed.push_str("}, ");
    text(&mut typed, CULTURE);
    typed.push(')');
    bindings.push("Typed", typed);
}

fn joined_queries(query: &SavedQuery, queries: &[SavedQuery]) -> Vec<usize> {
    query
        .joined_query_ids()
        .filter_map(|id| queries.iter().position(|candidate| candidate.id == *id))
        .collect()
}

/// No two members have one name, also without case. A name that had to change is a loss.
fn member_names(queries: &[SavedQuery], losses: &mut Vec<Loss>) -> Vec<String> {
    let mut members: Vec<String> = Vec::with_capacity(queries.len());
    let mut keys: Vec<String> = Vec::with_capacity(queries.len());

    for (index, query) in queries.iter().enumerate() {
        let base = member_name(query.name.as_str());
        let mut candidate = base.clone();
        let mut key = name_key(&candidate);
        let mut suffix = 2;
        while keys.contains(&key) {
            candidate = format!("{base} ({suffix})");
            key = name_key(&candidate);
            suffix += 1;
        }

        if candidate != query.name.as_str() {
            losses.push(Loss {
                query: index,
                step: None,
                code: "member-name",
            });
        }

        keys.push(key);
        members.push(candidate);
    }

    members
}

fn let_body(bindings: &Bindings<'_>) -> String {
    let mut body = String::from("let\n");
    for (position, (name, expression)) in bindings.list.iter().enumerate() {
        body.push_str("    ");
        identifier(&mut body, name);
        body.push_str(" = ");
        body.push_str(expression);
        body.push_str(if position + 1 < bindings.list.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    body.push_str("in\n    ");
    body.push_str(&bindings.last());
    body
}

/// The queries of a section that are written already, with the columns that each gives.
struct Written<'a> {
    queries: &'a [SavedQuery],
    members: &'a [String],
    tables: Vec<(ObjectId, Batch)>,
    losses: &'a mut Vec<Loss>,
}

/// Why a query has no text.
struct Unwritable {
    /// The step that can't run; `None` for the source.
    step: Option<usize>,
    issue: Diagnostic,
}

impl Written<'_> {
    fn joinable(&self, query_id: &ObjectId) -> Option<Joinable<'_>> {
        let position = self
            .queries
            .iter()
            .position(|query| query.id == *query_id)?;
        let table = self.tables.iter().find(|entry| entry.0 == *query_id)?;

        Some(Joinable {
            member: self.members.get(position)?,
            table: &table.1,
        })
    }

    /// Writes the steps up to the first one that can't run.
    fn write_query(
        &mut self,
        index: usize,
        query: &SavedQuery,
        bindings: &mut Bindings<'_>,
    ) -> Result<Batch, Unwritable> {
        let limits = Limits::default();
        let connector_loss = source_steps(&query.source, bindings);
        let source_losses = connector_loss.into_iter().chain(source_loss(&query.source));
        self.losses.extend(source_losses.map(|code| Loss {
            query: index,
            step: None,
            code,
        }));

        let mut table = table_without_rows(query.source.columns())
            .map_err(|issue| Unwritable { step: None, issue })?;
        for (position, step) in query.steps.as_slice().iter().enumerate() {
            let in_step = |issue| Unwritable {
                step: Some(position),
                issue,
            };
            let writer = StepWriter {
                input: &bindings.last(),
                table: &table,
                written: self,
            };
            let expression = writer.step(step).map_err(in_step)?;
            let loss = step_loss(step, &table).map_err(in_step)?;
            table = columns_after(table, step, &self.tables, &limits).map_err(in_step)?;

            bindings.push(&format!("Step {}", position + 1), expression);
            self.losses.extend(loss.map(|code| Loss {
                query: index,
                step: Some(position),
                code,
            }));
        }

        Ok(table)
    }
}

#[must_use]
pub fn emit_section(queries: &[SavedQuery]) -> Section {
    let mut losses = Vec::new();
    let members = member_names(queries, &mut losses);
    let mut written = Written {
        queries,
        members: &members,
        tables: Vec::new(),
        losses: &mut losses,
    };
    let mut bodies: Vec<String> = vec![String::new(); queries.len()];
    let inputs: Vec<Vec<usize>> = queries
        .iter()
        .map(|query| joined_queries(query, queries))
        .collect();

    for index in dependency_order(&inputs) {
        let (Some(query), Some(body)) = (queries.get(index), bodies.get_mut(index)) else {
            continue;
        };

        let mut bindings = Bindings {
            members: &members,
            list: Vec::new(),
        };
        match written.write_query(index, query, &mut bindings) {
            Ok(table) => written.tables.push((query.id.clone(), table)),
            Err(Unwritable { step, issue }) => {
                bindings.push("Failure", failure_error(&issue));
                written.losses.push(Loss {
                    query: index,
                    step,
                    code: FAILURE_LOSS,
                });
            }
        }
        *body = let_body(&bindings);
    }

    let mut text = String::from("section Section1;\n");
    for (member, body) in members.iter().zip(bodies) {
        text.push_str("\nshared ");
        identifier(&mut text, member);
        text.push_str(" = ");
        text.push_str(&body);
        text.push_str(";\n");
    }

    Section {
        text,
        members,
        losses,
    }
}
