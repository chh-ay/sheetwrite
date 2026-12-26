//! Writes saved queries as one Power Query section. Each step becomes one `let`
//! binding, built only from functions documented in the M function reference:
//! <https://learn.microsoft.com/powerquery-m/power-query-m-function-reference>
//!
//! Where an M default differs from the engine, the binding says so explicitly.
//! `Table.Group` and `Table.Join` do not promise a row order, and `Table.Sort`
//! does not promise to keep the order of equal keys. So joins sort by keys and
//! then by added row-index columns, and groups sort by their keys, which gives
//! the engine's order.

use sheetwrite_base::name_key;
use sheetwrite_document::address::ColumnId;
use sheetwrite_document::cells::ScalarValue;
use sheetwrite_document::document::ObjectId;
use sheetwrite_document::query::{
    CsvSource, PublicLocator, QueryColumnIds, QueryColumnType, QueryColumns, QueryCondition,
    QueryConditions, QueryGrouping, QueryJoin, QueryJoinKind, QueryOperator, QueryRename,
    QueryRenames, QuerySource, QueryStep, QuerySummary, QueryTypeChange, QueryUnpivot, RecordPath,
    SavedQuery, SourceId,
};

use super::literal_text::{field, identifier, member_name, text};
use super::{
    dependency_order, join_form, JoinForm, Loss, CULTURE, HOST_SOURCE_MESSAGE, HOST_SOURCE_REASON,
    LEFT_ROW, MATCHES, RIGHT_ROW, UTF8_CODE_PAGE,
};
use crate::column::number_text_family;

#[derive(Debug)]
pub struct Section {
    pub text: String,
    pub members: Vec<String>,
    pub losses: Vec<Loss>,
}

#[derive(Clone)]
struct Column {
    id: ColumnId,
    name: String,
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

struct MemberSchema {
    member: String,
    columns: Vec<Column>,
    query: ObjectId,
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

struct Writer<'a> {
    query: usize,
    columns: Vec<Column>,
    losses: &'a mut Vec<Loss>,
    schemas: &'a [MemberSchema],
}

impl Writer<'_> {
    fn loss(&mut self, step: Option<usize>, code: &'static str) {
        self.losses.push(Loss {
            query: self.query,
            step,
            code,
        });
    }

    /// Display name of a column identity; unknown identities fail in the engine
    /// before export, so the identity itself is the fallback.
    fn name<'b>(&'b self, id: &'b ColumnId) -> &'b str {
        self.columns
            .iter()
            .find(|column| column.id == *id)
            .map_or_else(|| id.as_str(), |column| column.name.as_str())
    }

    fn column(&self, id: &ColumnId) -> Option<Column> {
        self.columns.iter().find(|column| column.id == *id).cloned()
    }

    fn literal(out: &mut String, literal: &ScalarValue) {
        match literal {
            ScalarValue::Null => out.push_str("null"),
            ScalarValue::Logical(true) => out.push_str("true"),
            ScalarValue::Logical(false) => out.push_str("false"),
            ScalarValue::Number(value) => number_text_family(out, value.get()),
            ScalarValue::Text(value) => text(out, value.as_str()),
        }
    }

    fn condition(&self, out: &mut String, condition: &QueryCondition) {
        match condition {
            QueryCondition::Compare(comparison) => {
                field(out, self.name(&comparison.column_id));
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
                field(out, self.name(id));
                out.push_str(" = null");
            }
            QueryCondition::IsTrue(id) => field(out, self.name(id)),
            QueryCondition::Contains(search) => {
                out.push_str("Text.Contains(");
                field(out, self.name(&search.column_id));
                out.push_str(", ");
                text(out, &search.text);
                out.push(')');
            }
            QueryCondition::And(conditions) => self.junction(out, conditions, true),
            QueryCondition::Or(conditions) => self.junction(out, conditions, false),
            QueryCondition::Not(inner) => {
                out.push_str("not (");
                self.condition(out, inner);
                out.push(')');
            }
        }
    }

    fn junction(&self, out: &mut String, conditions: &QueryConditions, is_and: bool) {
        // An empty conjunction is true and an empty disjunction is false, as in a run.
        if conditions.as_slice().is_empty() {
            out.push_str(if is_and { "true" } else { "false" });
            return;
        }

        let operator = if is_and { " and " } else { " or " };
        out.push('(');
        for (index, child) in conditions.as_slice().iter().enumerate() {
            if index > 0 {
                out.push_str(operator);
            }

            out.push('(');
            self.condition(out, child);
            out.push(')');
        }
        out.push(')');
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

    fn step(&mut self, out: &mut String, input: &str, step: &QueryStep, index: usize) {
        match step {
            QueryStep::Filter(condition) => {
                // A null condition drops the row, in M as in a run.
                out.push_str("Table.SelectRows(");
                out.push_str(input);
                out.push_str(", each ");
                self.condition(out, condition);
                out.push(')');
            }
            QueryStep::Select(ids) => self.select(out, input, ids),
            QueryStep::Rename(renames) => self.rename(out, input, renames),
            QueryStep::ChangeType(QueryTypeChange {
                column_id,
                column_type,
                turns_errors_into_null,
            }) => {
                let name = self.name(column_id).to_owned();
                let conversion = type_conversion(input, &name, *column_type);

                if *turns_errors_into_null {
                    out.push_str("Table.ReplaceErrorValues(");
                    out.push_str(&conversion);
                    out.push_str(", {{");
                    text(out, &name);
                    out.push_str(", null}})");
                } else {
                    out.push_str(&conversion);
                }
            }
            QueryStep::Join(join) => self.join(out, input, join, index),
            QueryStep::Group(grouping) => self.group(out, input, grouping),
            QueryStep::Unpivot(QueryUnpivot {
                column_ids,
                name_column,
                value_column,
            }) => {
                let ids = column_ids.as_slice();
                let names: Vec<&str> = ids.iter().map(|id| self.name(id)).collect();
                out.push_str("Table.Unpivot(");
                out.push_str(input);
                out.push_str(", ");
                name_list(out, &names);
                out.push_str(", ");
                text(out, name_column.name.as_str());
                out.push_str(", ");
                text(out, value_column.name.as_str());
                out.push(')');

                self.columns.retain(|column| !ids.contains(&column.id));
                for made in [name_column, value_column] {
                    self.columns.push(Column {
                        id: made.id.clone(),
                        name: made.name.as_str().to_owned(),
                    });
                }
            }
        }
    }

    fn select(&mut self, out: &mut String, input: &str, ids: &QueryColumnIds) {
        let names: Vec<&str> = ids.as_slice().iter().map(|id| self.name(id)).collect();
        out.push_str("Table.SelectColumns(");
        out.push_str(input);
        out.push_str(", ");
        name_list(out, &names);
        out.push(')');

        self.columns = ids
            .as_slice()
            .iter()
            .filter_map(|id| self.column(id))
            .collect();
    }

    fn rename(&mut self, out: &mut String, input: &str, renames: &QueryRenames) {
        out.push_str("Table.RenameColumns(");
        out.push_str(input);
        out.push_str(", {");
        for (position, QueryRename { column_id, name }) in renames.as_slice().iter().enumerate() {
            if position > 0 {
                out.push_str(", ");
            }

            out.push('{');
            text(out, self.name(column_id));
            out.push_str(", ");
            text(out, name.as_str());
            out.push('}');
        }
        out.push_str("})");

        for QueryRename { column_id, name } in renames.as_slice() {
            if let Some(column) = self
                .columns
                .iter_mut()
                .find(|column| column.id == *column_id)
            {
                name.as_str().clone_into(&mut column.name);
            }
        }
    }

    fn group(&mut self, out: &mut String, input: &str, grouping: &QueryGrouping) {
        let keys = grouping.key_column_ids.as_slice();
        let key_names: Vec<String> = keys.iter().map(|id| self.name(id).to_owned()).collect();
        let key_refs: Vec<&str> = key_names.iter().map(String::as_str).collect();
        let mut grouped = String::from("Table.Group(");
        grouped.push_str(input);
        grouped.push_str(", ");
        name_list(&mut grouped, &key_refs);
        grouped.push_str(", {");

        let mut next: Vec<Column> = keys.iter().filter_map(|id| self.column(id)).collect();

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
                Some(id) => field(&mut grouped, self.name(id)),
                None => grouped.push('_'),
            }
            grouped.push_str(")}");

            next.push(Column {
                id: aggregate.id.clone(),
                name: aggregate.name.as_str().to_owned(),
            });
        }
        grouped.push_str("})");

        Self::sort(out, &grouped, &key_refs);
        self.columns = next;
    }

    fn join(&mut self, out: &mut String, input: &str, step: &QueryJoin, index: usize) {
        let (join, keys) = (step.kind, step.keys.as_slice());
        let Some(schema) = self
            .schemas
            .iter()
            .find(|entry| entry.query == step.query_id)
        else {
            self.loss(Some(index), "join-input");
            out.push_str(input);
            return;
        };
        let mut member = String::new();
        identifier(&mut member, &schema.member);
        let right = schema.columns.clone();
        let right_name = |id: &ColumnId| -> String {
            right
                .iter()
                .find(|column| column.id == *id)
                .map_or_else(|| id.as_str().to_owned(), |column| column.name.clone())
        };
        let left_keys: Vec<String> = keys
            .iter()
            .map(|key| self.name(&key.left_column_id).to_owned())
            .collect();
        let right_keys: Vec<String> = keys
            .iter()
            .map(|key| right_name(&key.right_column_id))
            .collect();
        let left_names: Vec<&str> = left_keys.iter().map(String::as_str).collect();
        let right_names: Vec<&str> = right_keys.iter().map(String::as_str).collect();
        let left = (input, left_names.as_slice());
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

        if matches!(join, QueryJoinKind::Right | QueryJoinKind::Full) {
            // Unmatched right rows have null left keys in M, so they sort first instead of by key.
            self.loss(Some(index), "outer-join-order");
        }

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

        if !join.keeps_left() {
            self.columns.clear();
        }
        if join.keeps_right() {
            self.columns.extend(right);
        }
    }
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

fn source_steps(writer: &mut Writer<'_>, source: &QuerySource, bindings: &mut Bindings<'_>) {
    let columns = source.columns();
    let names: Vec<&str> = columns
        .as_slice()
        .iter()
        .map(|column| column.name.as_str())
        .collect();

    // Without a connector, the query evaluates to an error that names the source, and refresh
    // in Excel reports it.
    let mut without_connector = |loss, source_id: &SourceId| {
        writer.loss(None, loss);
        bindings.push("Source", host_source_error(source_id.as_str()));
    };
    match source {
        QuerySource::Host(host) => without_connector("host-source", &host.source_id),
        QuerySource::Csv(csv) => match fetched(csv.locator.as_ref()) {
            Some(contents) => csv_steps(&contents, csv, &names, bindings),
            None => without_connector("source-locator", &csv.source_id),
        },
        QuerySource::Json(json) => match fetched(json.locator.as_ref()) {
            Some(contents) => json_steps(&contents, &json.path, &names, bindings),
            None => without_connector("source-locator", &json.source_id),
        },
    }

    typed_binding(writer, columns, bindings);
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

fn host_source_error(source_id: &str) -> String {
    let mut expression = String::from("error Error.Record(");
    text(&mut expression, HOST_SOURCE_REASON);
    expression.push_str(", ");
    text(&mut expression, HOST_SOURCE_MESSAGE);
    expression.push_str(", [SourceId = ");
    text(&mut expression, source_id);
    expression.push_str("])");
    expression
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

fn typed_binding(writer: &mut Writer<'_>, columns: &QueryColumns, bindings: &mut Bindings<'_>) {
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
    writer.loss(None, "conversion-culture");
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

#[must_use]
pub fn emit_section(queries: &[SavedQuery]) -> Section {
    let mut losses = Vec::new();
    let members = member_names(queries, &mut losses);
    let mut schemas: Vec<MemberSchema> = Vec::new();
    let mut bodies: Vec<String> = vec![String::new(); queries.len()];
    let inputs: Vec<Vec<usize>> = queries
        .iter()
        .map(|query| joined_queries(query, queries))
        .collect();

    for index in dependency_order(&inputs) {
        let (Some(query), Some(member)) = (queries.get(index), members.get(index)) else {
            continue;
        };
        let mut writer = Writer {
            query: index,
            columns: query
                .source
                .columns()
                .as_slice()
                .iter()
                .map(|column| Column {
                    id: column.id.clone(),
                    name: column.name.as_str().to_owned(),
                })
                .collect(),
            losses: &mut losses,
            schemas: &schemas,
        };

        let mut bindings = Bindings {
            members: &members,
            list: Vec::new(),
        };
        source_steps(&mut writer, &query.source, &mut bindings);

        for (position, step) in query.steps.as_slice().iter().enumerate() {
            let input = bindings.last();
            let mut expression = String::new();
            writer.step(&mut expression, &input, step, position);
            bindings.push(&format!("Step {}", position + 1), expression);
        }

        let columns = writer.columns;
        if let Some(slot) = bodies.get_mut(index) {
            *slot = let_body(&bindings);
        }
        schemas.push(MemberSchema {
            member: member.clone(),
            columns,
            query: query.id.clone(),
        });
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
