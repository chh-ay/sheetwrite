//! An imported step gives the rows Excel gives, and a part the plan cannot hold is reported.

use super::super::{import_section, Loss, SectionImport};
use crate::column::{Batch, Column, Value};
use crate::execute::execute;
use crate::plan::{ColumnSpec, Limits};

/// Member, reason and detail of one unsupported member.
type ReasonRow<'a> = (&'a str, &'a str, &'a str);

/// A section whose member `Q` applies `step` to the table `T` with the columns Key (text),
/// B (logical) and N (number). Key was renamed from A, which the other queries have too. Their
/// names need quotes, except `Named`, which a binding of `Q` hides.
fn section_with(step: &str) -> String {
    let rates = r#"let
    Source = Excel.CurrentWorkbook(){[Name = "Rates"]}[Content],
    Typed = Table.TransformColumnTypes(Source, {{"A", type text}, {"Rate", type number}})
in
    Typed"#;
    format!(
        r##"section Section1;

shared Q = let
    Source = Excel.CurrentWorkbook(){{[Name = "T"]}}[Content],
    Typed = Table.TransformColumnTypes(Source, {{{{"A", type text}}, {{"B", type logical}}, {{"N", type number}}}}),
    Named = Table.RenameColumns(Typed, {{"A", "Key"}}),
    Result = {step}
in
    Result;

shared #"type" = {rates};

shared #"#1 rates" = {rates};

shared Named = {rates};
"##
    )
}

/// The table a query's source supplies, with the ids that the import gave its columns.
fn source_batch(section: &SectionImport, name: &str, rows: &[&[Value<'_>]]) -> Batch {
    let query = section
        .queries
        .iter()
        .find(|query| query.name == name)
        .unwrap();
    let declared: &[ColumnSpec] = &query.source.columns;
    let mut columns: Vec<Column> = declared.iter().cloned().map(Column::new).collect();
    for row in rows {
        for (column, value) in columns.iter_mut().zip(*row) {
            column.push(*value).unwrap();
        }
    }
    Batch::new(columns, rows.len(), &Limits::default()).unwrap()
}

/// The header line and the rows of `batch`, with `|` between cells.
fn lines(batch: &Batch) -> Vec<String> {
    let header: Vec<&str> = batch.columns().iter().map(Column::name).collect();
    let mut lines = vec![header.join("|")];
    for row in 0..batch.row_count() {
        let cells: Vec<String> = (0..header.len())
            .map(|index| match batch.value(index, row).unwrap() {
                Value::Text(text) => text.to_owned(),
                Value::Number(number) => number.to_string(),
                Value::Logical(logical) => logical.to_string(),
                other @ (Value::Null | Value::Error(_) | Value::Date(_) | Value::DateTime(_)) => {
                    format!("{other:?}")
                }
            })
            .collect();
        lines.push(cells.join("|"));
    }
    lines
}

fn reasons(section: &SectionImport) -> Vec<ReasonRow<'_>> {
    section
        .unsupported
        .iter()
        .map(|entry| (entry.member.as_str(), entry.reason, entry.detail.as_str()))
        .collect()
}

#[test]
fn imported_steps_give_the_rows_that_excel_gives() {
    for (step, expected) in [
        (
            r#"Table.RenameColumns(Named, {{"Key", "N"}, {"N", "Key"}})"#,
            &["N|B|Key", "x|true|1", "y|false|2", "x|Null|4"][..],
        ),
        (
            r#"Table.Join(Named, {"Key"}, #"type", {"A"}, JoinKind.Inner)"#,
            &["Key|B|N|A|Rate", "x|true|1|x|9", "x|Null|4|x|9"],
        ),
        (
            r##"Table.Join(Named, "Key", #"#1 rates", "A", JoinKind.LeftOuter)"##,
            &[
                "Key|B|N|A|Rate",
                "x|true|1|x|9",
                "x|Null|4|x|9",
                "y|false|2|Null|Null",
            ],
        ),
        (
            r#"Table.Group(Named, {"Key"}, {{"A", each List.Sum([N]), type nullable number}})"#,
            &["Key|A", "x|5", "y|2"],
        ),
        (
            "Table.SelectRows(Named, each ([B] = true))",
            &["Key|B|N", "x|true|1"],
        ),
        (
            "Table.SelectRows(Named, each not [B])",
            &["Key|B|N", "y|false|2"],
        ),
        (
            "Table.SelectRows(Named, each not ([B] = true))",
            &["Key|B|N", "y|false|2", "x|Null|4"],
        ),
    ] {
        let section = import_section(&section_with(step)).unwrap();
        assert_eq!(reasons(&section), vec![], "{step}");

        let source = source_batch(
            &section,
            "Q",
            &[
                &[Value::Text("x"), Value::Logical(true), Value::Number(1.0)],
                &[Value::Text("y"), Value::Logical(false), Value::Number(2.0)],
                &[Value::Text("x"), Value::Null, Value::Number(4.0)],
            ],
        );
        let inputs = ["type", "#1 rates"].map(|name| {
            let rates = source_batch(&section, name, &[&[Value::Text("x"), Value::Number(9.0)]]);
            (name.to_owned(), rates)
        });
        let query = section
            .queries
            .iter()
            .find(|query| query.name == "Q")
            .unwrap();
        let output = execute(source, &query.steps, &inputs, &Limits::default()).unwrap();
        assert_eq!(lines(&output), expected, "{step}");
    }
}

#[test]
fn a_part_of_a_step_that_the_plan_cannot_hold_is_reported() {
    for (step, reason, detail) in [
        (
            r#"Table.ReplaceErrorValues(Table.TransformColumnTypes(Named, {{"Key", type number}}), {{"Key", 0}})"#,
            "argument",
            "Table.ReplaceErrorValues",
        ),
        (
            r#"Table.TransformColumnTypes(Named, {{"Key", type number}}, "de-DE")"#,
            "culture",
            "de-DE",
        ),
        (
            r#"Table.Sort(Table.Group(Named, {"Key"}, {{"T", each List.Sum([N])}}), {{"T", Order.Descending}})"#,
            "argument",
            "Table.Sort",
        ),
        (
            r#"Table.SelectColumns(Named, {"Key"}, MissingField.Ignore)"#,
            "argument",
            "Table.SelectColumns",
        ),
        (r#"Table.RemoveColumns(Named, {"Z"})"#, "column", "Z"),
        // Excel refuses a repeated name here, but not in `Table.UnpivotOtherColumns`.
        (
            r#"Table.RemoveColumns(Named, {"Key", "Key"})"#,
            "argument",
            "Table.RemoveColumns",
        ),
        (
            r#"Table.ReplaceErrorValues(Table.TransformColumnTypes(Named, {{"Key", type number}}), {{"Key", null}, {"Key", null}})"#,
            "argument",
            "Table.ReplaceErrorValues",
        ),
        (
            r#"Table.Group(Named, {"Key"}, {{"T", each List.Sum([N]), type text}})"#,
            "argument",
            "Table.Group",
        ),
        // A local binding hides the query of that name, and it is no table the plan can join.
        (
            r#"Table.Join(Named, {"Key"}, Named, {"Key"}, JoinKind.Inner)"#,
            "step",
            "Table.Join",
        ),
        // The result also has the other table's columns, all null.
        (
            r#"Table.Join(Named, {"Key"}, #"type", {"A"}, JoinKind.LeftSemi)"#,
            "step",
            "JoinKind.LeftSemi",
        ),
        (
            "Table.SelectRows(Named, each [Key] > 1)",
            "plan",
            "Table.SelectRows: type",
        ),
    ] {
        let section = import_section(&section_with(step)).unwrap();
        assert_eq!(reasons(&section), vec![("Q", reason, detail)], "{step}");
    }
}

#[test]
fn source_bindings_import_only_in_an_order_the_plan_can_hold() {
    let import = |bindings: &str, input: &str| {
        let text = format!(
            r#"section Section1;
[Description = "Weekly file"] shared Q = let
    Source = Csv.Document(Web.Contents("https://example.test/a.csv"), [Delimiter = ";", Columns = 2]),
    {bindings}
    Typed = Table.TransformColumnTypes({input}, {{{{"Column1", type text}}, {{"Column2", type text}}}})
in
    Typed;
"#
        );
        import_section(&text).unwrap()
    };
    let blanks = r#"Blanks = Table.ReplaceValue(Source, "", null, Replacer.ReplaceValue"#;

    for (bindings, input) in [
        (String::new(), "Source"),
        (
            String::from("Promoted = Table.PromoteHeaders(Source, [PromoteAllScalars = true]),"),
            "Promoted",
        ),
        (format!(r#"{blanks}, {{"Column2", "Column1"}}),"#), "Blanks"),
    ] {
        let section = import(&bindings, input);
        assert_eq!(reasons(&section), vec![], "{bindings}");
        // The description has no place in a saved query, which the import says.
        assert_eq!(
            section.losses,
            vec![Loss {
                query: 0,
                step: None,
                code: "attributes",
            }]
        );
    }

    for (bindings, input, reason, detail) in [
        (
            format!(r#"{blanks}, {{"Column1"}}),"#),
            "Blanks",
            "argument",
            "Table.ReplaceValue",
        ),
        (
            String::from(
                "Once = Table.PromoteHeaders(Source), Twice = Table.PromoteHeaders(Once),",
            ),
            "Twice",
            "schema",
            "Table.PromoteHeaders",
        ),
        (
            String::from(r#"Second = Table.SelectColumns(Source, {"Column2"}),"#),
            "Second",
            "schema",
            "Table.SelectColumns",
        ),
    ] {
        let section = import(&bindings, input);
        assert_eq!(reasons(&section), vec![("Q", reason, detail)], "{bindings}");
    }
}
