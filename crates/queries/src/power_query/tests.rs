//! Exported M must read back to the same steps, and unsupported M must stay text.

use std::collections::BTreeSet;

use sheetwrite_document::{from_json, to_json, QuerySteps, SavedQuery};

use super::{emit_section, import_section, Loss, SectionImport, CONVERSION_LOSS};

/// Member, reason and detail of one unsupported member.
type ReasonRow<'a> = (&'a str, &'a str, &'a str);

/// A saved query whose id is its name.
fn query(name: &str, source: &str, steps: &[&str]) -> SavedQuery {
    let json = format!(r#"{{"id":"{name}","name":"{name}","source":{source},"steps":[]}}"#);
    let without_steps: SavedQuery =
        from_json(&json).unwrap_or_else(|error| panic!("{error:?}: {json}"));
    let parsed = steps
        .iter()
        .map(|step| from_json(step).unwrap_or_else(|error| panic!("{error:?}: {step}")));

    SavedQuery {
        steps: QuerySteps::in_this_order(parsed.collect()).unwrap(),
        ..without_steps
    }
}

/// One step of every kind, over the sales columns.
const SALES_STEPS: [&str; 7] = [
    r##"{"filter":{"and":[
        {"compare":{"columnId":"Total","operator":"greaterOrEqual","value":-2.5}},
        {"not":{"or":[{"isNull":"Region"},{"contains":{"columnId":"Region","text":"x\"#(y"}}]}}
    ]}}"##,
    r#"{"changeType":{"columnId":"Total","type":"text","turnsErrorsIntoNull":true}}"#,
    r#"{"join":{"queryId":"Regions","kind":"left","keys":[{"leftColumnId":"Region","rightColumnId":"Code"}]}}"#,
    r#"{"rename":[{"columnId":"Day","name":"Date"}]}"#,
    r#"{"group":{"keyColumnIds":["Region"],"aggregates":[
        {"id":"Rows","name":"Rows","summary":{"rowCount":true}},
        {"id":"Latest","name":"Latest","summary":{"max":"Day"}}
    ]}}"#,
    r#"{"unpivot":{"columnIds":["Rows"],"nameColumn":{"id":"Field","name":"Field"},"valueColumn":{"id":"Value","name":"Value"}}}"#,
    r#"{"select":["Field","Value"]}"#,
];

const ONE_HOST_COLUMN: &str =
    r#"{"host":{"sourceId":"s","columns":[{"id":"A","name":"A","type":"number"}]}}"#;

/// Queries whose identities equal their names, so an import must reproduce their sources and
/// steps exactly.
fn fixtures() -> [SavedQuery; 4] {
    [
        query(
            "Sales.report",
            r#"{"csv":{"sourceId":"https://example.test/sales.csv","locator":"https://example.test/sales.csv","delimiter":";","columns":[
                {"id":"Region","name":"Region","type":"text"},
                {"id":"Total","name":"Total","type":"number"},
                {"id":"Day","name":"Day","type":"date"}
            ]}}"#,
            &SALES_STEPS,
        ),
        query(
            "Regions",
            r#"{"json":{"sourceId":"https://example.test/regions.json","locator":"https://example.test/regions.json","path":["data","items"],"columns":[
                {"id":"Code","name":"Code","type":"text"},
                {"id":"Area \"North\"","name":"Area \"North\"","type":"text"}
            ]}}"#,
            &[],
        ),
        query(
            "Budget",
            r#"{"host":{"sourceId":"Budget","columns":[{"id":"Amount","name":"Amount","type":"number"}]}}"#,
            &[],
        ),
        query(
            "Positional",
            r#"{"csv":{"sourceId":"https://example.test/plain.csv","locator":"https://example.test/plain.csv","hasNoHeaderRow":true,"keepsEmptyText":true,"columns":[
                {"id":"A","name":"A","type":"text"},
                {"id":"B","name":"B","type":"logical"}
            ]}}"#,
            &[],
        ),
    ]
}

#[test]
#[expect(
    clippy::indexing_slicing,
    reason = "a fixture index past the end fails the test"
)]
fn exported_sections_import_to_the_same_queries() {
    let queries = fixtures();
    let section = emit_section(&queries);
    let SectionImport {
        queries: imported,
        losses: import_losses,
        unsupported,
    } = import_section(&section.text).unwrap();
    assert_eq!(unsupported, vec![], "{}", section.text);
    assert_eq!(imported.len(), queries.len());

    // Both ways name the same conversions that M can do differently.
    let conversions = |losses: &[Loss], name_of: &dyn Fn(usize) -> String| -> BTreeSet<_> {
        let converted = losses.iter().filter(|loss| loss.code == CONVERSION_LOSS);
        converted
            .map(|loss| (name_of(loss.query), loss.step))
            .collect()
    };
    assert_eq!(
        conversions(&import_losses, &|query| imported[query]
            .name
            .as_str()
            .to_owned()),
        conversions(&section.losses, &|query| section.members[query].clone())
    );

    // Member names drop characters M forbids; the app keeps the original name.
    for (original, member) in queries.iter().zip(&section.members) {
        let found = imported
            .iter()
            .find(|query| query.name.as_str() == member)
            .unwrap();

        assert_eq!(found.source, original.source, "{member}");
        assert_eq!(found.steps, original.steps, "{member}");
    }

    // Differences the export cannot carry name their query and step.
    let reported = |query, step, code| section.losses.contains(&Loss { query, step, code });
    assert!(reported(0, None, "member-name"));
    assert!(reported(2, None, "host-source"));
    assert_eq!(section.members[0], "Sales_report");

    // Query names that differ only in letter case clash, for every alphabet.
    let cased = emit_section(&[
        query("Ä", ONE_HOST_COLUMN, &[]),
        query("ä", ONE_HOST_COLUMN, &[]),
    ]);
    assert_eq!(cased.members, ["Ä", "ä (2)"]);

    // A file source without a web locator is written as an error too, for a different reason.
    let local = emit_section(&[query(
        "Local",
        r#"{"csv":{"sourceId":"sales","locator":"sales.csv","columns":[{"id":"Region","name":"Region","type":"text"}]}}"#,
        &[],
    )]);
    assert!(local.losses.contains(&Loss {
        query: 0,
        step: None,
        code: "source-locator",
    }));
}

/// Without the join, Excel would show the rows that it leaves out.
#[test]
fn a_query_with_a_step_that_cannot_run_is_exported_as_an_error() {
    let join = r#"{"join":{"queryId":"Rates","kind":"inner","keys":[{"leftColumnId":"A","rightColumnId":"A"}]}}"#;
    for step in [join, r#"{"select":["B"]}"#] {
        let section = emit_section(&[query("Q", ONE_HOST_COLUMN, &[step])]);

        assert!(section.losses.contains(&Loss {
            query: 0,
            step: Some(0),
            code: "query-error",
        }));
        assert!(section.text.ends_with("in\n    #\"Failure\";\n"), "{step}");
    }
}

/// Workbook queries in the forms the M documentation shows, plus members outside the subset.
const WORKBOOK_SECTION: &str = r#"section Section1;

shared Orders = let
    Source = Excel.CurrentWorkbook(){[Name="Orders"]}[Content],
    #"Changed Type" = Table.TransformColumnTypes(Source,{{"Region", type text}, {"Amount", Int64.Type}}),
    #"Filtered Rows" = Table.SelectRows(#"Changed Type", each [Amount] > 10 and [Region] <> null),
    #"Grouped Rows" = Table.Group(#"Filtered Rows", {"Region"}, {{"Total", each List.Sum([Amount]), type nullable number}}),
    #"Kept" = Table.RemoveColumns(#"Grouped Rows", {"Region"})
in
    #"Kept";

shared Files = let
    Source = Folder.Files("C:\data")
in
    Source;

shared Lambda = let
    Source = Orders,
    Added = Table.AddColumn(Source, "Flag", each if [Total] > 1 then "y" else "n")
in
    Added;

shared Joined = let
    Source = Excel.CurrentWorkbook(){[Name="Keys"]}[Content],
    Typed = Table.TransformColumnTypes(Source, {{"Region", type text}}),
    Merged = Table.Join(Typed, {"Region"}, Files, {"Name"}, JoinKind.Inner)
in
    Merged;

shared Unfiltered = let
    Source = Excel.CurrentWorkbook(){[Name="Keys"]}[Content],
    Typed = Table.TransformColumnTypes(Source, {{"Amount", type number}}),
    Positive = Table.SelectRows(Typed, each [Amount] > 0),
    Merged = Table.RemoveColumns(Table.Sort(Table.Join(Table.AddIndexColumn(Typed, "Sheetwrite.LeftRow", 0, 1), {"Amount"}, Table.AddIndexColumn(Orders, "Sheetwrite.RightRow", 0, 1), {"Total"}, JoinKind.Inner), {{"Amount", Order.Ascending}}), {"Sheetwrite.LeftRow", "Sheetwrite.RightRow"})
in
    Merged;

shared Narrow = let
    Source = Csv.Document(Web.Contents("https://example.test/wide.csv"), [Delimiter = ",", Columns = 3, Encoding = 65001, QuoteStyle = QuoteStyle.Csv]),
    Named = Table.PromoteHeaders(Source),
    Typed = Table.TransformColumnTypes(Named, {{"Region", type text}, {"Amount", type number}})
in
    Typed;
"#;

#[test]
#[expect(
    clippy::indexing_slicing,
    reason = "a fixture index past the end fails the test"
)]
fn workbook_queries_from_m_documentation_forms_import() {
    let text = WORKBOOK_SECTION;
    let SectionImport {
        queries,
        losses,
        unsupported,
    } = import_section(text).unwrap();
    // The amounts are whole numbers in M, which rounds them; a step does not.
    let loss = |code| Loss {
        query: 0,
        step: None,
        code,
    };
    assert_eq!(losses, [loss("number-type"), loss(CONVERSION_LOSS)]);

    let imported: Vec<String> = queries.iter().map(to_json).collect();
    assert_eq!(
        imported,
        [concat!(
            r#"{"id":"Orders","name":"Orders","source":{"host":{"sourceId":"Orders","columns":["#,
            r#"{"id":"Region","name":"Region","type":"text"},{"id":"Amount","name":"Amount","type":"number"}]}},"#,
            r#""steps":[{"id":"1","order":0,"step":{"filter":{"and":[{"compare":{"columnId":"Amount","operator":"greater","value":10}},{"not":{"isNull":"Region"}}]}}},"#,
            r#"{"id":"2","order":1048576,"step":{"group":{"keyColumnIds":["Region"],"aggregates":[{"id":"Total","name":"Total","summary":{"sum":"Amount"}}]}}},"#,
            r#"{"id":"3","order":2097152,"step":{"select":["Total"]}}]}"#
        )]
    );

    let reasons: Vec<ReasonRow<'_>> = unsupported
        .iter()
        .map(|entry| (entry.member.as_str(), entry.reason, entry.detail.as_str()))
        .collect();
    assert_eq!(
        reasons,
        vec![
            ("Files", "source", "Folder.Files"),
            ("Lambda", "syntax", "syntax"),
            ("Joined", "dependency", "Files"),
            ("Unfiltered", "step", "Table.Join"),
            ("Narrow", "source", "Csv.Document Columns"),
        ]
    );

    let files = &unsupported[0];
    assert!(text[files.span.clone()].starts_with("shared Files = let"));
    assert!(text[files.span.clone()].ends_with("Source;"));
}

#[test]
#[expect(
    clippy::indexing_slicing,
    reason = "a fixture index past the end fails the test"
)]
fn malformed_or_hostile_text_fails_without_evaluation() {
    assert_eq!(
        import_section("section Other; shared A = 1;").unwrap_err(),
        "section"
    );
    assert!(import_section("shared A = 1;").is_err());
    assert!(import_section("section Section1; shared A = \"open;").is_err());

    let deep = format!(
        "section Section1;\nshared Deep = {}1{};\n",
        "(".repeat(500),
        ")".repeat(500)
    );
    // A chain without brackets makes a tree as deep as the text is long.
    let accesses = format!(
        "section Section1;\nshared Deep = Source{};\n",
        "[A]".repeat(100_000)
    );
    let sums = format!(
        "section Section1;\nshared Deep = 1{};\n",
        " + 1".repeat(100_000)
    );
    for text in [deep, accesses, sums] {
        let section = import_section(&text).unwrap();
        assert!(section.queries.is_empty());
        assert_eq!(section.unsupported[0].reason, "limit");
    }
}

/// A saved condition is nested 48 times at most.
#[test]
fn a_condition_too_deep_to_be_saved_stays_text() {
    let section = |depth: usize| {
        let condition = format!("{}[A]{}", "not (".repeat(depth), ")".repeat(depth));
        let text = format!(
            r#"section Section1;
shared Deep = let
    Source = Excel.CurrentWorkbook(){{[Name="T"]}}[Content],
    Typed = Table.TransformColumnTypes(Source, {{{{"A", type logical}}}}),
    Kept = Table.SelectRows(Typed, each {condition})
in
    Kept;
"#
        );
        import_section(&text).unwrap()
    };

    assert_eq!(section(47).queries.len(), 1);
    let refused = section(48);
    assert!(refused.queries.is_empty());
    assert_eq!(
        refused.unsupported.first().map(|entry| entry.reason),
        Some("limit")
    );
}
