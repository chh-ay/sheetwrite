//! Formulas from a file that read a workbook table.

use sheetwrite_document::{MadeBy, ProblemCode};

use super::{formula, load, problems, read, shown, write_workbook_with, Extras, MAIN};
use crate::store::names::{NameInput, NameTarget};
use crate::store::CellStore;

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

/// Sheetwrite 0.8.1 saved a table without a row of data when somebody had deleted them all.
#[test]
fn a_file_with_a_table_that_cannot_be_used_opens_with_its_cells() {
    for (area, columns) in [("A1:B1", ["Price", "Twice"]), ("A1:B2", ["Price", ""])] {
        let [first, second] = columns;
        let table = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"{area}\">\
             <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"{first}\"/>\
             <tableColumn id=\"2\" name=\"{second}\"/></tableColumns></table>"
        );
        let file = write_workbook_with(
            &["<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Price</v></c>\
                 <c r=\"D1\"><f>SUM(Sales[Price])</f><v>7</v></c><c r=\"E1\"><f>A2*2</f></c></row>\
                 <row r=\"2\"><c r=\"A2\"><v>3</v></c></row>"],
            &Extras {
                table: Some(&table),
                ..Extras::default()
            },
        );

        let opened = read(file.clone(), 1_000_000).unwrap();
        let codes: Vec<_> = opened
            .problems()
            .flatten()
            .map(|problem| problem.code)
            .collect();
        assert!(codes.contains(&ProblemCode::TableNotLoaded), "{codes:?}");

        let (store, attached) = load(file);
        let sheet = attached.sheets[0];
        assert_eq!(shown(&store, sheet, 0, 0), "Price");
        let total = formula(&store, sheet, 0, 3);
        assert_eq!(total.as_deref(), Some("=SUM(Sales[Price])"));
        assert_eq!(shown(&store, sheet, 0, 3), "#NAME?");
        assert_eq!(shown(&store, sheet, 0, 4), "6");
        let tables = store.sheet_objects(sheet, "table").unwrap_or_default();
        assert!(!tables.contains("Sales"), "{tables}");
    }
}

#[test]
fn a_table_that_two_sheets_share_belongs_to_the_first_and_is_named() {
    let table = format!(
        "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"A1:A2\">\
         <tableColumns count=\"1\"><tableColumn id=\"1\" name=\"Price\"/></tableColumns></table>"
    );
    let rows = "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Price</v></c></row>\
                <row r=\"2\"><c r=\"A2\"><v>3</v></c></row>";
    let file = write_workbook_with(
        &[rows, rows],
        &Extras {
            table: Some(&table),
            shares_table: true,
            ..Extras::default()
        },
    );

    let opened = read(file.clone(), 1_000_000).unwrap();
    let message = "A table is in the file twice. The cells of the second were kept.";
    let mut named = opened.problems().flatten();
    let is_named = named.any(|problem| problem.message == message);
    let (store, attached) = load(file);
    let tables = [0, 1].map(|index| {
        let own = store.sheet_objects(attached.sheets[index], "table");
        own.is_some_and(|list| list.contains("Sales"))
    });

    assert!(is_named);
    assert_eq!(tables, [true, false]);
    assert_eq!(shown(&store, attached.sheets[1], 1, 0), "3");
}

/// Excel 16.0.20625 takes all of these, and changes none.
#[test]
fn a_table_has_a_name_in_any_script() {
    for name in [
        "ទំនិញ",
        "ខ្មែរ",
        "ราคา",
        "ที่",
        "मूल्य",
        "سِعْر",
        "gia\u{301}",
        "gi\u{E1}",
        "Doanh_thu",
        "😀",
        "\u{E35}a",
        "→",
        "½",
    ] {
        let table = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"{name}\" displayName=\"{name}\" ref=\"A1:A3\">\
             <tableColumns count=\"1\"><tableColumn id=\"1\" name=\"តម្លៃ\"/></tableColumns></table>"
        );
        let file = write_workbook_with(
            &[&format!(
                "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>តម្លៃ</v></c>\
                 <c r=\"C1\"><f>SUM({name}[តម្លៃ])</f></c></row>\
                 <row r=\"2\"><c r=\"A2\"><v>3</v></c></row><row r=\"3\"><c r=\"A3\"><v>4</v></c></row>"
            )],
            &Extras {
                table: Some(&table),
                ..Extras::default()
            },
        );

        let (store, attached) = load(file);
        assert_eq!(problems(&attached), [], "{name}");
        let sheet = attached.sheets[0];
        assert_eq!(shown(&store, sheet, 0, 2), "7", "{name}");
        let text = format!("=SUM({name}[តម្លៃ])");
        assert_eq!(formula(&store, sheet, 0, 2), Some(text));
    }
}

/// As the grid does it, which gives a table of its own files their old ids.
#[test]
fn what_the_store_has_already_keeps_its_ids_and_its_value() {
    let table = format!(
        "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"A1:B3\">\
         <autoFilter ref=\"A1:B3\"><filterColumn colId=\"1\"><filters><filter val=\"6\"/></filters>\
         </filterColumn></autoFilter>\
         <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Price\"/>\
         <tableColumn id=\"2\" name=\"Twice\"><calculatedColumnFormula>\
         Sales[[#This Row],[Price]]*2</calculatedColumnFormula></tableColumn></tableColumns></table>"
    );
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Price</v></c>\
             <c r=\"B1\" t=\"str\"><v>Twice</v></c><c r=\"D1\"><f>Rate+New</f></c></row>"],
        &Extras {
            names: "<definedName name=\"New\">1</definedName><definedName name=\"Rate\">7</definedName>",
            table: Some(&table),
            ..Extras::default()
        },
    );

    let mut store = CellStore::new();
    let sheet = store.try_add_sheet(4, 4).unwrap().raw();
    assert!(store.set_sheet_name(sheet, "one", "Sheet1"));
    let rate = NameInput {
        name: "Rate",
        scope: -1,
        target: NameTarget::Formula("=5"),
    };
    assert_eq!(store.set_names(&[rate]), []);
    let set = |store: &mut CellStore, last_row| {
        let ids = vec!["first".to_owned(), "second".to_owned()];
        let names = vec!["Price".to_owned(), "Twice".to_owned()];
        let by = MadeBy::Peer;
        store.set_table(
            "own", "Sales", sheet, 0, 0, last_row, 1, true, false, ids, names, by,
        )
    };
    assert!(set(&mut store, 2));

    let workbook = read(file, 1000).unwrap();
    let found = workbook.fill(&mut store, &[Some(sheet)], &[]).unwrap();

    assert!(found.iter().all(|list| list.as_slice().is_empty()));
    assert_eq!(shown(&store, sheet, 0, 3), "6");
    let has_all_of_the_file = |store: &CellStore| {
        let tables = store.sheet_objects(sheet, "table").unwrap();
        for part in [
            "\"id\":\"own\"",
            "\"id\":\"first\"",
            "\"columnId\":\"second\"",
            "\"formula\":\"=[@Price]*2\"",
        ] {
            assert!(tables.contains(part), "{part} in {tables}");
        }
    };
    has_all_of_the_file(&store);

    // The grid makes it larger, and knows neither formula nor filter.
    assert!(set(&mut store, 3));
    has_all_of_the_file(&store);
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
