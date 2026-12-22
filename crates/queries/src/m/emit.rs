//! Writes saved queries as one Power Query section. Each step becomes one `let`
//! binding, built only from functions documented in the M function reference:
//! <https://learn.microsoft.com/powerquery-m/power-query-m-function-reference>
//!
//! Where an M default differs from the engine, the binding says so explicitly.
//! `Table.Group` and `Table.Join` do not promise a row order, and `Table.Sort`
//! does not promise to keep the order of equal keys. So joins sort by keys and
//! then by added row-index columns, and groups sort by their keys, which gives
//! the engine's order.

use super::text::{field, identifier, member_name, text};
use super::{
    dependency_order, join_form, JoinForm, Loss, MQuery, MSourceKind, CULTURE, HOST_SOURCE_MESSAGE,
    HOST_SOURCE_REASON, LEFT_ROW, MATCHES, RIGHT_ROW, UTF8_CODE_PAGE,
};
use crate::column::number_text_family;
use crate::name_key::{nfc, same_lower};
use crate::plan::{
    Aggregate, AggregateOp, ColumnType, CompareOp, ErrorPolicy, JoinKind, Literal, Predicate, Step,
};

/// The output of [`emit_section`].
#[derive(Debug)]
pub struct Section {
    /// The whole `section Section1;` document.
    pub text: String,
    /// The member name of each query, in input order.
    pub members: Vec<String>,
    /// Every difference found while writing.
    pub losses: Vec<Loss>,
}

#[derive(Clone)]
struct Column {
    id: String,
    name: String,
}

const fn type_value(kind: ColumnType) -> &'static str {
    match kind {
        ColumnType::Number => "type number",
        ColumnType::Logical => "type logical",
        ColumnType::Text => "type text",
        ColumnType::Date => "type date",
        ColumnType::DateTime => "type datetime",
        ColumnType::Mixed => "type any",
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

/// A written query's member name and output columns, for joins in later queries.
struct MemberSchema {
    member: String,
    columns: Vec<Column>,
    /// The query's stable id, which join steps name.
    query: String,
}

struct JoinStep<'s> {
    other: &'s str,
    keys: &'s [(String, String)],
    join: JoinKind,
}

/// `Table.TransformColumnTypes` of one column, in the fixed culture.
fn type_conversion(input: &str, name: &str, column_type: ColumnType) -> String {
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

/// The bindings of one `let` expression, as names and M expressions.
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

    /// The identifier of the last binding, which the next step reads and the `in` clause returns.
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
    fn name<'b>(&'b self, id: &'b str) -> &'b str {
        self.columns
            .iter()
            .find(|column| column.id == id)
            .map_or(id, |column| column.name.as_str())
    }

    fn literal(out: &mut String, literal: &Literal) {
        match literal {
            Literal::Null => out.push_str("null"),
            Literal::Logical(true) => out.push_str("true"),
            Literal::Logical(false) => out.push_str("false"),
            Literal::Number(value) => number_text_family(out, *value),
            Literal::Text(value) => text(out, value),
        }
    }

    fn predicate(&self, out: &mut String, predicate: &Predicate) {
        match predicate {
            Predicate::Compare { column, op, value } => {
                field(out, self.name(column));
                out.push_str(match op {
                    CompareOp::Eq => " = ",
                    CompareOp::Neq => " <> ",
                    CompareOp::Lt => " < ",
                    CompareOp::Lte => " <= ",
                    CompareOp::Gt => " > ",
                    CompareOp::Gte => " >= ",
                });
                Self::literal(out, value);
            }
            Predicate::IsNull { column } => {
                field(out, self.name(column));
                out.push_str(" = null");
            }
            Predicate::IsTrue { column } => field(out, self.name(column)),
            Predicate::Contains {
                column,
                text: needle,
            } => {
                out.push_str("Text.Contains(");
                field(out, self.name(column));
                out.push_str(", ");
                text(out, needle);
                out.push(')');
            }
            Predicate::And { predicates } => self.junction(out, predicates, true),
            Predicate::Or { predicates } => self.junction(out, predicates, false),
            Predicate::Not { predicate: inner } => {
                out.push_str("not (");
                self.predicate(out, inner);
                out.push(')');
            }
        }
    }

    /// `predicates` joined by `and` when `is_and`, else by `or`, each in
    /// parentheses.
    fn junction(&self, out: &mut String, predicates: &[Predicate], is_and: bool) {
        // An empty conjunction is true and an empty disjunction is false, as in the engine.
        if predicates.is_empty() {
            out.push_str(if is_and { "true" } else { "false" });
            return;
        }

        let operator = if is_and { " and " } else { " or " };
        out.push('(');
        for (index, child) in predicates.iter().enumerate() {
            if index > 0 {
                out.push_str(operator);
            }

            out.push('(');
            self.predicate(out, child);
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

    /// Writes one step as an expression over `input` and updates the tracked schema.
    fn step(&mut self, out: &mut String, input: &str, step: &Step, index: usize) {
        match step {
            Step::Filter { predicate } => {
                // Only logical true selects a row, so null predicates drop rows as in the engine.
                out.push_str("Table.SelectRows(");
                out.push_str(input);
                out.push_str(", each (");
                self.predicate(out, predicate);
                out.push_str(") = true)");
            }
            Step::Select { columns } => self.select(out, input, columns),
            Step::Rename { columns } => self.rename(out, input, columns),
            Step::ChangeType {
                column,
                column_type,
                on_error,
            } => {
                let name = self.name(column).to_owned();
                let conversion = type_conversion(input, &name, *column_type);

                if *on_error == ErrorPolicy::Null {
                    // Table.ReplaceErrorValues also replaces errors that existed before this step.
                    self.loss(Some(index), "error-policy-scope");
                    out.push_str("Table.ReplaceErrorValues(");
                    out.push_str(&conversion);
                    out.push_str(", {{");
                    text(out, &name);
                    out.push_str(", null}})");
                } else {
                    out.push_str(&conversion);
                }
            }
            Step::Join {
                input: other,
                keys,
                join,
            } => self.join(
                out,
                input,
                JoinStep {
                    other,
                    keys,
                    join: *join,
                },
                index,
            ),
            Step::Group { keys, aggregates } => self.group(out, input, keys, aggregates),
            Step::Unpivot {
                columns,
                attribute,
                value,
            } => {
                let names: Vec<&str> = columns.iter().map(|id| self.name(id)).collect();
                out.push_str("Table.Unpivot(");
                out.push_str(input);
                out.push_str(", ");
                name_list(out, &names);
                out.push_str(", ");
                text(out, &attribute.name);
                out.push_str(", ");
                text(out, &value.name);
                out.push(')');

                self.columns.retain(|column| !columns.contains(&column.id));
                self.columns.push(Column {
                    id: attribute.id.clone(),
                    name: attribute.name.clone(),
                });
                self.columns.push(Column {
                    id: value.id.clone(),
                    name: value.name.clone(),
                });
            }
        }
    }

    fn select(&mut self, out: &mut String, input: &str, columns: &[String]) {
        let names: Vec<&str> = columns.iter().map(|id| self.name(id)).collect();
        out.push_str("Table.SelectColumns(");
        out.push_str(input);
        out.push_str(", ");
        name_list(out, &names);
        out.push(')');

        self.columns = columns
            .iter()
            .filter_map(|id| self.columns.iter().find(|column| &column.id == id).cloned())
            .collect();
    }

    fn rename(&mut self, out: &mut String, input: &str, columns: &[(String, String)]) {
        out.push_str("Table.RenameColumns(");
        out.push_str(input);
        out.push_str(", {");
        for (position, (id, name)) in columns.iter().enumerate() {
            if position > 0 {
                out.push_str(", ");
            }

            out.push('{');
            text(out, self.name(id));
            out.push_str(", ");
            text(out, name);
            out.push('}');
        }
        out.push_str("})");

        for (id, name) in columns {
            if let Some(column) = self.columns.iter_mut().find(|column| &column.id == id) {
                column.name.clone_from(name);
            }
        }
    }

    fn group(&mut self, out: &mut String, input: &str, keys: &[String], aggregates: &[Aggregate]) {
        let key_names: Vec<String> = keys.iter().map(|id| self.name(id).to_owned()).collect();
        let key_refs: Vec<&str> = key_names.iter().map(String::as_str).collect();
        let mut grouped = String::from("Table.Group(");
        grouped.push_str(input);
        grouped.push_str(", ");
        name_list(&mut grouped, &key_refs);
        grouped.push_str(", {");

        let mut next: Vec<Column> = keys
            .iter()
            .filter_map(|id| self.columns.iter().find(|column| &column.id == id).cloned())
            .collect();

        for (position, aggregate) in aggregates.iter().enumerate() {
            if position > 0 {
                grouped.push_str(", ");
            }

            let source = aggregate
                .column
                .as_deref()
                .map(|id| self.name(id).to_owned());
            grouped.push('{');
            text(&mut grouped, &aggregate.name);
            grouped.push_str(", each ");
            grouped.push_str(match aggregate.op {
                AggregateOp::CountRows => "Table.RowCount",
                AggregateOp::Count => "List.NonNullCount",
                AggregateOp::Sum => "List.Sum",
                AggregateOp::Average => "List.Average",
                AggregateOp::Min => "List.Min",
                AggregateOp::Max => "List.Max",
            });
            grouped.push('(');
            match &source {
                Some(name) => field(&mut grouped, name),
                None => grouped.push('_'),
            }
            grouped.push_str(")}");

            next.push(Column {
                id: aggregate.id.clone(),
                name: aggregate.name.clone(),
            });
        }
        grouped.push_str("})");

        Self::sort(out, &grouped, &key_refs);
        self.columns = next;
    }

    fn join(&mut self, out: &mut String, input: &str, step: JoinStep<'_>, index: usize) {
        let JoinStep { other, keys, join } = step;
        let Some(schema) = self.schemas.iter().find(|entry| entry.query == other) else {
            // The engine rejects a join to a missing input before export.
            self.loss(Some(index), "join-input");
            out.push_str(input);
            return;
        };
        let mut member = String::new();
        identifier(&mut member, &schema.member);
        let right = schema.columns.clone();
        let right_name = |id: &str| -> String {
            right
                .iter()
                .find(|column| column.id == id)
                .map_or_else(|| id.to_owned(), |column| column.name.clone())
        };
        let left_keys: Vec<String> = keys
            .iter()
            .map(|pair| self.name(&pair.0).to_owned())
            .collect();
        let right_keys: Vec<String> = keys.iter().map(|pair| right_name(&pair.1)).collect();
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
        // Key order, then the row positions of the tables whose rows it keeps, as in the engine.
        let order: Vec<&str> = keys_kept.iter().chain(helpers).copied().collect();

        if matches!(join, JoinKind::Right | JoinKind::Full) {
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

/// One table of a join: its identifier and the names of its key columns.
type JoinSide<'a> = (&'a str, &'a [&'a str]);

/// The table with an added row-index column, so the result can be sorted back to the engine's
/// row order, then its keys.
fn indexed_side(out: &mut String, side: JoinSide<'_>, helper: &str) {
    out.push_str("Table.AddIndexColumn(");
    out.push_str(side.0);
    out.push_str(", ");
    text(out, helper);
    out.push_str(", 0, 1), ");
    name_list(out, side.1);
}

/// `Table.Join` of both sides, which returns the columns of both.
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

/// `Table.NestedJoin`, which keeps or drops the rows of `kept` by whether `other` matches them.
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

fn source_steps(writer: &mut Writer<'_>, query: &MQuery, bindings: &mut Bindings<'_>) {
    let source = &query.source;
    let names: Vec<&str> = source
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    let web = source
        .locator
        .as_deref()
        .filter(|locator| locator.starts_with("https://") || locator.starts_with("http://"));

    let Some(locator) = web.filter(|_| !matches!(source.kind, MSourceKind::Host)) else {
        // A host source, or a file source without an http(s) locator, has no M connector.
        // The query evaluates to an error that names the source, and refresh in Excel
        // reports it. The loss names which of the two causes applies.
        writer.loss(
            None,
            if matches!(source.kind, MSourceKind::Host) {
                "host-source"
            } else {
                "source-locator"
            },
        );
        bindings.push("Source", host_source_error(&source.source_id));
        typed_binding(writer, query, bindings);
        return;
    };

    let mut fetched = String::from("Web.Contents(");
    text(&mut fetched, locator);
    fetched.push(')');

    match &source.kind {
        MSourceKind::Csv {
            delimiter,
            headers,
            empty_is_null,
        } => {
            // Csv.Document options record: https://learn.microsoft.com/powerquery-m/csv-document
            let mut document = String::from("Csv.Document(");
            document.push_str(&fetched);
            document.push_str(", [Delimiter = ");
            text(&mut document, &char::from(*delimiter).to_string());
            if !*headers {
                // Declared columns pad short records with null and drop extra fields, as the engine does.
                document.push_str(&format!(", Columns = {}", names.len()));
            }
            document.push_str(&format!(
                ", Encoding = {UTF8_CODE_PAGE}, QuoteStyle = QuoteStyle.Csv])"
            ));
            bindings.push("Source", document);

            if *headers {
                let promoted = format!(
                    "Table.PromoteHeaders({}, [PromoteAllScalars = true])",
                    bindings.last()
                );
                bindings.push("Promoted", promoted);
                let mut selected = format!("Table.SelectColumns({}, ", bindings.last());
                name_list(&mut selected, &names);
                selected.push(')');
                bindings.push("Selected", selected);
            } else {
                let renamed = numbered_renames(&bindings.last(), &names);
                bindings.push("Selected", renamed);
            }

            if *empty_is_null {
                let mut blanks = format!(
                    "Table.ReplaceValue({}, \"\", null, Replacer.ReplaceValue, ",
                    bindings.last()
                );
                name_list(&mut blanks, &names);
                blanks.push(')');
                bindings.push("Blanks", blanks);
            }
        }
        MSourceKind::Json { path } => json_steps(&fetched, path, &names, bindings),
        MSourceKind::Host => {}
    }

    typed_binding(writer, query, bindings);
}

/// An M error that names a host-supplied source, which no M connector can read.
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

/// Renames the `Column1`, `Column2`, ... columns of a CSV document without headers.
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

/// Reads the records at `path` of a fetched JSON document as a table of the declared columns.
fn json_steps(fetched: &str, path: &[String], names: &[&str], bindings: &mut Bindings<'_>) {
    bindings.push("Source", format!("Json.Document({fetched})"));
    let mut records = bindings.last();
    for member in path {
        field(&mut records, member);
    }

    // Missing fields are null, and fields outside the schema are ignored, as in the engine.
    let mut table = String::from("Table.FromRecords(");
    table.push_str(&records);
    table.push_str(", ");
    name_list(&mut table, names);
    table.push_str(", MissingField.UseNull)");
    bindings.push("Selected", table);
}

/// The explicit typed schema. Every conversion uses one fixed culture, which is reported as
/// a `conversion-culture` difference.
fn typed_binding(writer: &mut Writer<'_>, query: &MQuery, bindings: &mut Bindings<'_>) {
    let source = &query.source;
    let mut typed = format!("Table.TransformColumnTypes({}, {{", bindings.last());
    for (position, column) in source.columns.iter().enumerate() {
        if position > 0 {
            typed.push_str(", ");
        }

        typed.push('{');
        text(&mut typed, &column.name);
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

/// The positions of the queries that `query` joins. An id outside the list has none.
fn joined_queries(query: &MQuery, queries: &[MQuery]) -> Vec<usize> {
    query
        .steps
        .iter()
        .filter_map(|step| {
            if let Step::Join { input, .. } = step {
                queries.iter().position(|candidate| &candidate.id == input)
            } else {
                None
            }
        })
        .collect()
}

/// Member names for every query, unique as Excel requires for query names: compared in NFC
/// with letter case ignored in every alphabet, as core compares saved query names
/// (`normalize("NFC").toLowerCase()`). A name that had to change is reported as a difference.
fn member_names(queries: &[MQuery], losses: &mut Vec<Loss>) -> Vec<String> {
    let mut members: Vec<String> = Vec::with_capacity(queries.len());
    let mut keys: Vec<String> = Vec::with_capacity(queries.len());

    for (index, query) in queries.iter().enumerate() {
        let base = member_name(&query.name);
        let mut candidate = base.clone();
        let mut key = nfc(&candidate).into_owned();
        let mut suffix = 2;
        while keys.iter().any(|taken| same_lower(taken, &key)) {
            candidate = format!("{base} ({suffix})");
            key = nfc(&candidate).into_owned();
            suffix += 1;
        }

        if candidate != query.name {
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

/// A `let` expression with one line per binding that returns the last binding.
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

/// Writes every query as a shared member of `Section1`.
#[must_use]
pub fn emit_section(queries: &[MQuery]) -> Section {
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
                .columns
                .iter()
                .map(|column| Column {
                    id: column.id.clone(),
                    name: column.name.clone(),
                })
                .collect(),
            losses: &mut losses,
            schemas: &schemas,
        };

        let mut bindings = Bindings {
            members: &members,
            list: Vec::new(),
        };
        source_steps(&mut writer, query, &mut bindings);

        for (position, step) in query.steps.iter().enumerate() {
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
