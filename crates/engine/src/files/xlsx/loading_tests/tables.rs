//! Formulas from a file that read a workbook table.

use super::{formula, load, problems, shown, write_workbook_with, Extras, MAIN};

#[test]
fn formulas_read_a_table() {
    let table = format!(
        "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"A1:B3\">\
         <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Price\"/>\
         <tableColumn id=\"2\" name=\"Twice\"/></tableColumns></table>"
    );
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Price</v></c>\
             <c r=\"B1\" t=\"str\"><v>Twice</v></c><c r=\"D1\"><f>SUM(Sales[Price])</f></c></row>\
             <row r=\"2\"><c r=\"A2\"><v>3</v></c>\
             <c r=\"B2\"><f>Sales[[#This Row],[Price]]*2</f></c></row>\
             <row r=\"3\"><c r=\"A3\"><v>4</v></c></row>"],
        &Extras {
            table: Some(&table),
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(problems(&attached), []);
    let sheet = attached.sheets[0];
    assert_eq!(shown(&store, sheet, 0, 3), "7");
    assert_eq!(shown(&store, sheet, 1, 1), "6");
    assert_eq!(formula(&store, sheet, 1, 1).as_deref(), Some("=[@Price]*2"));
}

/// As Excel 16.0.20625 saves a column's formula, and what a new row got from it there. Only
/// `array` says that whole columns are meant.
#[test]
fn a_column_keeps_the_formula_for_new_rows() {
    for (saved, expected) in [
        (" array=\"1\">SUM(T[A]*T[B])", Some("=SUM([A]*[B])")),
        (
            ">SUM(T[[#This Row],[A]]*T[[#This Row],[B]])",
            Some("=SUM([@A]*[@B])"),
        ),
        (">F2*2", Some("=F2*2")),
        (
            ">_xlfn.XLOOKUP(T[[#This Row],[A]],T[A],T[B])",
            Some("=XLOOKUP([@A],[A],[B])"),
        ),
        (">SUM(", None),
    ] {
        let table = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"T\" displayName=\"T\" ref=\"A1:C3\">\
             <tableColumns count=\"3\"><tableColumn id=\"1\" name=\"A\"/>\
             <tableColumn id=\"2\" name=\"B\"/><tableColumn id=\"3\" name=\"C\">\
             <calculatedColumnFormula{saved}</calculatedColumnFormula></tableColumn>\
             </tableColumns></table>"
        );
        let header = ["A", "B", "C"]
            .map(|name| format!("<c r=\"{name}1\" t=\"str\"><v>{name}</v></c>"))
            .concat();
        let file = write_workbook_with(
            &[&format!("<row r=\"1\">{header}</row>")],
            &Extras {
                table: Some(&table),
                ..Extras::default()
            },
        );

        let (store, attached) = load(file);
        let tables = store.sheet_objects(attached.sheets[0], "table").unwrap();
        assert!(tables.contains("\"name\":\"T\""), "{tables}");
        let found = tables
            .split_once("\"formula\":\"")
            .and_then(|(_, rest)| rest.split('"').next());
        assert_eq!(found, expected, "{saved}");
        assert_eq!(problems(&attached).is_empty(), expected.is_some());
    }
}

/// As recorded in Excel 16.0.20625: one data row is one value wherever the formula is, and only
/// several rows are read beside it.
#[test]
fn an_old_style_formula_reads_a_column_by_the_rows_of_its_table() {
    let with_rows = |last_row: u32| {
        let table = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Rates\" displayName=\"Rates\" ref=\"A1:B{last_row}\">\
             <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Code\"/>\
             <tableColumn id=\"2\" name=\"Rate\"/></tableColumns></table>"
        );
        let formulas = |row: u32| {
            format!(
                "<c r=\"D{row}\"><f>Rates[Rate]</f></c><c r=\"E{row}\"><f>SUM(Rates[Rate]*2)</f></c>\
                 <c r=\"F{row}\"><f>Rates[[#This Row],[Rate]]</f></c><c r=\"G{row}\"><f>SUM(Rates[Rate])</f></c>"
            )
        };
        let (beside, below) = (formulas(2), formulas(6));
        let file = write_workbook_with(
            &[&format!(
                "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Code</v></c><c r=\"B1\" t=\"str\"><v>Rate</v></c></row>\
                 <row r=\"2\"><c r=\"A2\"><v>1</v></c><c r=\"B2\"><v>5</v></c>{beside}</row>\
                 <row r=\"3\"><c r=\"A3\"><v>2</v></c><c r=\"B3\"><v>8</v></c></row>\
                 <row r=\"6\">{below}</row>"
            )],
            &Extras {
                table: Some(&table),
                ..Extras::default()
            },
        );

        let (store, attached) = load(file);
        let sheet = attached.sheets[0];
        [1, 5].map(|row| {
            [3, 4, 5, 6].map(|column| {
                let text = formula(&store, sheet, row, column).unwrap_or_default();
                format!("{text} {}", shown(&store, sheet, row, column))
            })
        })
    };

    assert_eq!(
        with_rows(2),
        [
            [
                "=@Rates[Rate] 5",
                "=SUM(@Rates[Rate]*2) 10",
                "=Rates[@Rate] 5",
                "=SUM(Rates[Rate]) 5"
            ],
            [
                "=@Rates[Rate] 5",
                "=SUM(@Rates[Rate]*2) 10",
                "=Rates[@Rate] #VALUE!",
                "=SUM(Rates[Rate]) 5"
            ],
        ]
    );
    assert_eq!(
        with_rows(3),
        [
            [
                "=Rates[@Rate] 5",
                "=SUM(Rates[@Rate]*2) 10",
                "=Rates[@Rate] 5",
                "=SUM(Rates[Rate]) 13"
            ],
            [
                "=Rates[@Rate] #VALUE!",
                "=SUM(Rates[@Rate]*2) #VALUE!",
                "=Rates[@Rate] #VALUE!",
                "=SUM(Rates[Rate]) 13"
            ],
        ]
    );
}
