//! Exported M must read back to the same plans, and unsupported M must stay text.

use super::{
    emit_section, import_section, Loss, QuerySource, QuerySourceKind, SavedQuery, SectionImport,
};
use crate::plan::{
    Aggregate, AggregateOp, ColumnSpec, ColumnType, CompareOp, ErrorPolicy, JoinKind, Literal,
    OutputColumn, Predicate, Step,
};

/// Member, reason and detail of one unsupported member.
type ReasonRow<'a> = (&'a str, &'a str, &'a str);

fn column(name: &str, column_type: ColumnType) -> ColumnSpec {
    ColumnSpec {
        id: name.to_owned(),
        name: name.to_owned(),
        column_type,
    }
}

fn query(
    name: &str,
    kind: QuerySourceKind,
    locator: Option<&str>,
    columns: Vec<ColumnSpec>,
    steps: Vec<Step>,
) -> SavedQuery {
    SavedQuery {
        id: name.to_owned(),
        name: name.to_owned(),
        source: QuerySource {
            kind,
            source_id: locator.map_or_else(|| name.to_owned(), str::to_owned),
            locator: locator.map(str::to_owned),
            columns,
        },
        steps,
        output: None,
    }
}

/// One step of every kind, over the sales columns.
fn sales_steps() -> Vec<Step> {
    vec![
        Step::Filter {
            predicate: Predicate::And {
                predicates: vec![
                    Predicate::Compare {
                        column: String::from("Total"),
                        op: CompareOp::Gte,
                        value: Literal::Number(-2.5),
                    },
                    Predicate::Not {
                        predicate: Box::new(Predicate::Or {
                            predicates: vec![
                                Predicate::IsNull {
                                    column: String::from("Region"),
                                },
                                Predicate::Contains {
                                    column: String::from("Region"),
                                    text: String::from("x\"#(y"),
                                },
                            ],
                        }),
                    },
                ],
            },
        },
        Step::ChangeType {
            column: String::from("Total"),
            column_type: ColumnType::Text,
            on_error: ErrorPolicy::Null,
        },
        Step::Join {
            input: String::from("Regions"),
            keys: vec![(String::from("Region"), String::from("Code"))],
            join: JoinKind::Left,
        },
        Step::Rename {
            columns: vec![(String::from("Day"), String::from("Date"))],
        },
        Step::Group {
            keys: vec![String::from("Region")],
            aggregates: vec![
                Aggregate {
                    id: String::from("Rows"),
                    name: String::from("Rows"),
                    op: AggregateOp::CountRows,
                    column: None,
                },
                Aggregate {
                    id: String::from("Latest"),
                    name: String::from("Latest"),
                    op: AggregateOp::Max,
                    column: Some(String::from("Day")),
                },
            ],
        },
        Step::Unpivot {
            columns: vec![String::from("Rows")],
            attribute: OutputColumn {
                id: String::from("Field"),
                name: String::from("Field"),
            },
            value: OutputColumn {
                id: String::from("Value"),
                name: String::from("Value"),
            },
        },
        Step::Select {
            columns: vec![String::from("Field"), String::from("Value")],
        },
    ]
}

/// Queries whose identities equal their names, so an import must reproduce their sources and
/// steps exactly.
fn fixtures() -> Vec<SavedQuery> {
    let regions = query(
        "Regions",
        QuerySourceKind::Json {
            path: vec![String::from("data"), String::from("items")],
        },
        Some("https://example.test/regions.json"),
        vec![
            column("Code", ColumnType::Text),
            column("Area \"North\"", ColumnType::Text),
        ],
        vec![],
    );
    let sales = query(
        "Sales.report",
        QuerySourceKind::Csv {
            delimiter: b';',
            headers: true,
            empty_is_null: true,
        },
        Some("https://example.test/sales.csv"),
        vec![
            column("Region", ColumnType::Text),
            column("Total", ColumnType::Number),
            column("Day", ColumnType::Date),
        ],
        sales_steps(),
    );
    let host = query(
        "Budget",
        QuerySourceKind::Host,
        None,
        vec![column("Amount", ColumnType::Number)],
        vec![],
    );
    let positional = query(
        "Positional",
        QuerySourceKind::Csv {
            delimiter: b',',
            headers: false,
            empty_is_null: false,
        },
        Some("https://example.test/plain.csv"),
        vec![
            column("A", ColumnType::Text),
            column("B", ColumnType::Logical),
        ],
        vec![],
    );

    vec![sales, regions, host, positional]
}

#[test]
#[expect(
    clippy::indexing_slicing,
    reason = "a fixture index past the end fails the test"
)]
fn exported_sections_import_to_the_same_plans() {
    let queries = fixtures();
    let section = emit_section(&queries);
    let SectionImport {
        queries: imported,
        losses: import_losses,
        unsupported,
    } = import_section(&section.text).unwrap();
    assert_eq!(
        (unsupported, import_losses),
        (vec![], vec![]),
        "{}",
        section.text
    );
    assert_eq!(imported.len(), queries.len());

    for original in &queries {
        // Member names drop characters M forbids; the host keeps the original name.
        let member = &section.members[queries
            .iter()
            .position(|query| query.id == original.id)
            .unwrap()];
        let found = imported.iter().find(|query| &query.name == member).unwrap();

        assert_eq!(
            format!("{:?}", found.source.kind),
            format!("{:?}", original.source.kind)
        );
        assert_eq!(found.source.locator, original.source.locator);
        assert_eq!(
            format!("{:?}", found.source.columns),
            format!("{:?}", original.source.columns)
        );
        assert_eq!(
            format!("{:?}", found.steps),
            format!("{:?}", original.steps),
            "{member}"
        );
    }

    // Differences the export cannot carry name their query and step.
    let reported = |query, step, code| section.losses.contains(&Loss { query, step, code });
    assert!(reported(0, None, "member-name"));
    assert!(reported(2, None, "host-source"));
    assert_eq!(section.members[0], "Sales_report");

    // Query names that differ only in letter case or in Unicode form clash, for every alphabet.
    for (first, second) in [("Ä", "ä"), ("\u{00C4}", "A\u{0308}")] {
        let cased = emit_section(&[
            query(first, QuerySourceKind::Host, None, vec![], vec![]),
            query(second, QuerySourceKind::Host, None, vec![], vec![]),
        ]);
        assert_eq!(
            cased.members,
            [first.to_owned(), format!("{second} (2)")],
            "{first:?} and {second:?}"
        );
    }

    // A file source without a web locator is written as an error too, for a different reason.
    let local = emit_section(&[query(
        "Local",
        QuerySourceKind::Csv {
            delimiter: b',',
            headers: true,
            empty_is_null: false,
        },
        Some("sales.csv"),
        vec![column("Region", ColumnType::Text)],
        vec![],
    )]);
    assert!(local.losses.contains(&Loss {
        query: 0,
        step: None,
        code: "source-locator",
    }));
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
    // The amounts are whole numbers in M, which rounds them; the plan does not.
    assert_eq!(
        losses,
        vec![Loss {
            query: 0,
            step: None,
            code: "number-type",
        }]
    );

    assert_eq!(queries.len(), 1);
    assert!(matches!(queries[0].source.kind, QuerySourceKind::Host));
    assert_eq!(queries[0].source.source_id, "Orders");
    assert_eq!(
        format!("{:?}", queries[0].steps),
        format!(
            "{:?}",
            vec![
                Step::Filter {
                    predicate: Predicate::And {
                        predicates: vec![
                            Predicate::Compare {
                                column: String::from("Amount"),
                                op: CompareOp::Gt,
                                value: Literal::Number(10.0),
                            },
                            Predicate::Not {
                                predicate: Box::new(Predicate::IsNull {
                                    column: String::from("Region"),
                                }),
                            },
                        ],
                    },
                },
                Step::Group {
                    keys: vec![String::from("Region")],
                    aggregates: vec![Aggregate {
                        id: String::from("Total"),
                        name: String::from("Total"),
                        op: AggregateOp::Sum,
                        column: Some(String::from("Amount")),
                    }],
                },
                Step::Select {
                    columns: vec![String::from("Total")],
                },
            ]
        )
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

#[test]
#[expect(
    clippy::indexing_slicing,
    reason = "a fixture index past the end fails the test"
)]
fn query_lists_round_trip_through_host_lanes() {
    let mut queries = fixtures();
    queries[1].output = Some(String::from("Regions table"));

    let mut writer = crate::plan_wire::PlanWriter::default();
    super::encode_queries(&queries, &mut writer);
    let lanes = writer.finish();
    let decoded = super::decode_queries(
        crate::plan_wire::PlanWire {
            codes: &lanes.codes,
            numbers: &lanes.numbers,
            text: &lanes.text,
            offsets: &lanes.offsets,
        },
        &crate::plan::Limits::default(),
    )
    .unwrap();

    assert_eq!(format!("{decoded:?}"), format!("{queries:?}"));

    let mut padded = lanes.codes.clone();
    padded.push(0);
    let issue = super::decode_queries(
        crate::plan_wire::PlanWire {
            codes: &padded,
            numbers: &lanes.numbers,
            text: &lanes.text,
            offsets: &lanes.offsets,
        },
        &crate::plan::Limits::default(),
    )
    .unwrap_err();
    assert_eq!(issue.code, "definition");

    // A list longer than any saved plan may be is refused before it is read, as a plan is.
    let fixture_copies_past_the_code_bound = 4_000;
    let many: Vec<SavedQuery> = std::iter::repeat_with(fixtures)
        .take(fixture_copies_past_the_code_bound)
        .flatten()
        .collect();
    let mut long = crate::plan_wire::PlanWriter::default();
    super::encode_queries(&many, &mut long);
    let long_lanes = long.finish();
    let oversized = super::decode_queries(
        crate::plan_wire::PlanWire {
            codes: &long_lanes.codes,
            numbers: &long_lanes.numbers,
            text: &long_lanes.text,
            offsets: &long_lanes.offsets,
        },
        &crate::plan::Limits::default(),
    )
    .unwrap_err();
    assert_eq!(oversized.code, "limit");
}
