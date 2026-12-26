//! A query's result in its table, as recorded in Excel 16.0 (build 20625).

use sheetwrite_document::{
    apply_edits, edits_from_json, EditOptions, EditStatus, NewIds, OnRefusedCell, ProblemCode,
};

use super::{apply, codes, open, put, store, write};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;
use crate::tests::support::shown;

const NAMES: [&str; 3] = ["Name", "Class", "Meal"];
const TWO_ROWS: &str = r#"[["Ana","2b","Soup"],["Ben","2a","Rice"]]"#;
const FOUR_ROWS: &str =
    r#"[["Ana","2b","Soup"],["Ben","2a","Rice"],["Cem","2a","Soup"],["Dea","2b","Rice"]]"#;

/// The filter tells one definition from another.
fn definition(filtered_by: &str) -> String {
    format!(
        r#"{{"name":"Signups","source":{{"host":{{"sourceId":"form","columns":[{{"id":"a","name":"A","type":"text"}}]}}}},"steps":[{{"id":"1","order":0,"step":{{"filter":{{"isNull":"{filtered_by}"}}}}}}]}}"#
    )
}

fn save(filtered_by: &str) -> String {
    let own = definition(filtered_by);
    let output = r#","output":{"tableId":"t1","tableName":"Signups","startCell":{"sheetId":"s1","cell":"B2"}}}"#;
    let whole = format!("{}{output}", own.strip_suffix('}').unwrap());
    format!(
        r#"{{"type":"savedQuery","put":{}}}"#,
        whole.replacen('{', r#"{"id":"q1","#, 1)
    )
}

fn refresh_as(filtered_by: &str, names: &[&str], rows: &str) -> String {
    let own = definition(filtered_by);
    format!(
        r#"{{"action":"setQueryResult","id":"q1","definitions":[{{"id":"q1","object":{own}}}],"columnNames":{names:?},"rows":{rows}}}"#
    )
}

fn refresh(names: &[&str], rows: &str) -> String {
    format!("[{}]", refresh_as("a", names, rows))
}

fn store_with_query() -> CellStore {
    let mut store = store();
    let answer = store.change_objects(&format!("[{}]", save("a")));
    assert!(!answer.contains("\"code\""), "{answer}");
    store
}

fn made(store: &mut CellStore, edits: &str) {
    let result = apply(store, edits).0;
    assert_eq!(codes(&result), [], "{edits}");
}

/// With the first result in B2:D4, and H1 that counts the soups.
fn store_with_result() -> CellStore {
    let mut store = store_with_query();
    made(&mut store, &refresh(&NAMES, TWO_ROWS));
    let count = r#"[[{"formula":"=COUNTIF(Signups[Meal],\"Soup\")"}]]"#;
    made(&mut store, &write("Data!A1", count));
    store
}

/// The cells of the rows from the second one on, up to the last that shows something.
fn grid(store: &CellStore) -> Vec<String> {
    let mut rows: Vec<String> = (1..12)
        .map(|row| {
            let cells: Vec<_> = (0..8).map(|column| shown(store, 0, row, column)).collect();
            cells.join(" ").trim_end().to_owned()
        })
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// Changes the table as another edit would, with the ids that its columns have.
fn change_table(store: &mut CellStore, changes: &[(&str, &str)]) {
    let listed = store.sheet_objects(0, "table").unwrap();
    let only = listed.trim_start_matches('[').strip_suffix(']').unwrap();
    let table = changes.iter().fold(only.to_owned(), |json, (from, to)| {
        assert!(json.contains(from), "{json}");
        json.replace(from, to)
    });
    put(store, &[("table", &table)]);
}

/// Somebody adds a column at the end, with a formula.
fn store_with_own_column() -> CellStore {
    let mut store = store_with_result();
    let own = r#""name":"Meal"},{"id":"own","name":"Len","formula":"=LEN([@Name])"}"#;
    change_table(
        &mut store,
        &[("B2:D4", "B2:E4"), (r#""name":"Meal"}"#, own)],
    );
    let formula = r#"{"formula":"=LEN([@Name])"}"#;
    let values = format!(r#"[["Len"],[{formula}],[{formula}]]"#);
    made(&mut store, &write("Data!E2:E4", &values));
    store
}

#[test]
fn the_first_result_makes_the_table_only_on_blank_cells() {
    let mut store = store_with_query();
    made(&mut store, &write("Data!D4", r#"[["mine"]]"#));

    let refused = apply(&mut store, &refresh(&NAMES, TWO_ROWS)).0;
    let expected = [(ProblemCode::InvalidEdit, "Data!B2:D4".to_owned())];
    assert_eq!(codes(&refused), expected);
    assert_eq!(refused.status, EditStatus::Refused);

    made(
        &mut store,
        r#"[{"action":"clearCells","target":"Data!D4"}]"#,
    );
    made(&mut store, &refresh(&NAMES, TWO_ROWS));
    assert_eq!(
        grid(&store),
        [" Name Class Meal", " Ana 2b Soup", " Ben 2a Rice"]
    );
    let table = store.sheet_objects(0, "table").unwrap();
    assert!(
        table.contains(r#""name":"Signups","area":"B2:D4""#),
        "{table}"
    );
}

#[test]
fn rows_come_and_go_inside_the_table_and_take_the_cells_below_along() {
    let mut store = store_with_result();
    made(&mut store, &write("Data!B6", r#"[["below"]]"#));
    made(&mut store, &write("Data!H6", r#"[["beside"]]"#));
    let last = r#"[[{"formula":"=B4"}]]"#;
    made(&mut store, &write("Data!H1", last));

    made(&mut store, &refresh(&NAMES, FOUR_ROWS));
    assert_eq!(shown(&store, 0, 7, 1), "below");
    assert_eq!(shown(&store, 0, 5, 7), "beside");
    assert_eq!(shown(&store, 0, 0, 0), "2");
    assert_eq!(
        shown(&store, 0, 0, 7),
        "Dea",
        "the last row stays the last one"
    );

    made(&mut store, &refresh(&NAMES, r#"[["Eva","2c","Soup"]]"#));
    assert_eq!(shown(&store, 0, 4, 1), "below");
    assert_eq!(shown(&store, 0, 0, 7), "Eva");

    made(&mut store, &refresh(&NAMES, "[]"));
    assert_eq!(grid(&store)[..2], [" Name Class Meal", ""]);
    assert_eq!(shown(&store, 0, 0, 0), "0");
}

#[test]
fn an_own_column_stays_and_its_formula_fills_the_new_rows() {
    let with_age = r#"[["Ana",8,"2b","Soup"],["Ben",7,"2a","Rice"]]"#;
    let age_names = ["Name", "Age", "Class", "Meal"];

    let mut store = store_with_own_column();
    made(&mut store, &refresh(&NAMES, FOUR_ROWS));
    assert_eq!(grid(&store)[0], " Name Class Meal Len");
    assert_eq!(grid(&store)[4], " Dea 2b Rice 3");

    let mut store = store_with_own_column();
    made(&mut store, &refresh(&age_names, with_age));
    assert_eq!(
        grid(&store)[..2],
        [" Name Age Class Meal Len", " Ana 8 2b Soup 3"]
    );

    // In the middle, it stays right after the column to its left.
    let mut store = store_with_result();
    let insert = r#"[{"action":"insertCells","target":"Data!C2:C4","shift":"right"}]"#;
    made(&mut store, insert);
    made(&mut store, &write("Data!C2:C4", r#"[["Len"],[3],[3]]"#));
    made(&mut store, &refresh(&age_names, with_age));
    assert_eq!(
        grid(&store)[..2],
        [" Name Len Age Class Meal", " Ana 3 8 2b Soup"]
    );

    // Without its meals, the count can't find them again when they come back.
    let mut store = store_with_own_column();
    made(
        &mut store,
        &refresh(&["Name", "Class"], r#"[["Ana","2b"],["Ben","2a"]]"#),
    );
    assert_eq!(grid(&store)[..2], [" Name Class Len", " Ana 2b 3"]);
    assert_eq!(shown(&store, 0, 0, 0), "#REF!");
    made(&mut store, &refresh(&NAMES, TWO_ROWS));
    assert_eq!(
        grid(&store)[..2],
        [" Name Class Meal Len", " Ana 2b Soup 3"]
    );
    assert_eq!(shown(&store, 0, 0, 0), "#REF!");
}

#[test]
fn definition_result_and_formulas_change_together_and_come_back_together() {
    let mut store = store_with_result();
    let before = whole_store(&store);
    let change = |filtered_by: &str, rows: &str| {
        let steps = format!(
            r#"{{"action":"setObject","type":"savedQuery","id":"q1","object":{{"steps":[{{"put":{{"id":"1","order":0,"step":{{"filter":{{"isNull":"{filtered_by}"}}}}}}}}]}}}}"#
        );
        format!("[{steps},{}]", refresh_as(filtered_by, &NAMES, rows))
    };

    let (result, made_edit) = apply(&mut store, &change("b", FOUR_ROWS));
    assert_eq!(codes(&result), []);
    assert_eq!(shown(&store, 0, 0, 0), "2");

    store.make_undo(&made_edit.unwrap().changes.undo).unwrap();
    // The first line counts the edits, and an undo is one.
    assert_eq!(whole_store(&store)[1..], before[1..]);
    assert_eq!(shown(&store, 0, 0, 0), "1");

    made(&mut store, &change("b", FOUR_ROWS));
    made(&mut store, &change("a", TWO_ROWS));
    assert_eq!(shown(&store, 0, 0, 0), "1");
}

/// A whole column of the sheet comes in, and only the table's own rows move back.
#[test]
fn cells_around_the_table_move_as_in_excel() {
    let mut store = store_with_query();
    made(&mut store, &refresh(&NAMES, TWO_ROWS));
    for (target, text) in [
        ("D1", "b"),
        ("E1", "c"),
        ("E3", "e"),
        ("D8", "h"),
        ("E8", "i"),
    ] {
        made(
            &mut store,
            &write(&format!("Data!{target}"), &format!(r#"[["{text}"]]"#)),
        );
    }
    let around = |store: &CellStore| {
        let row = |row| (3..6).map(move |column| shown(store, 0, row, column));
        [0, 2, 7].map(|at| row(at).collect::<Vec<_>>().join("|"))
    };

    let ages = r#"[["Ana",8,"2b","Soup"],["Ben",7,"2a","Rice"]]"#;
    made(
        &mut store,
        &refresh(&["Name", "Age", "Class", "Meal"], ages),
    );
    assert_eq!(around(&store), ["b||c", "2b|Soup|e", "h||i"]);
    made(&mut store, &refresh(&NAMES, TWO_ROWS));
    assert_eq!(around(&store), ["b||c", "Soup|e|", "h||i"]);
}

/// The table keeps its first cell, whichever of its columns come and go.
#[test]
fn new_columns_anywhere_leave_the_cells_beside_alone() {
    let beside = r#"[["e2","f2"],["e3","f3"],["e4","f4"]]"#;
    let count_meals = r#"[[{"formula":"=COUNTIF(Signups[Meal],\"Meal1\")"}]]"#;
    for (names, count) in [
        (&["No", "Name", "Class", "Meal"][..], "1"),
        (&["Name", "No", "Class", "Meal"], "1"),
        (&["Name", "Class", "Meal", "No"], "1"),
        (&["No", "Name", "Class", "Age", "Meal"], "1"),
        (&["Class", "Meal"], "1"),
        (&["X", "Class"], "#REF!"),
        (&["X", "Y"], "#REF!"),
        (&["X"], "#REF!"),
    ] {
        let mut store = store_with_result();
        made(&mut store, &write("Data!E2:F4", beside));
        made(&mut store, &write("Data!E8", r#"[["e8"]]"#));
        made(&mut store, &write("Data!A1", count_meals));
        let before = whole_store(&store);
        let row = |number: u32| names.iter().map(move |name| format!("{name}{number}"));
        let rows: Vec<_> = [1, 2]
            .map(|number| format!("{:?}", row(number).collect::<Vec<_>>()))
            .into();

        let edits = refresh(names, &format!("[{}]", rows.join(",")));
        let (result, made_edit) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{names:?}");
        let shown_row = |cells: String, end: &str| format!(" {cells} {end}");
        let first_row = row(1).collect::<Vec<_>>().join(" ");
        let expected = [
            shown_row(names.join(" "), "e2 f2"),
            shown_row(first_row, "e3 f3"),
        ];
        assert_eq!(grid(&store)[..2], expected, "{names:?}");
        assert_eq!(shown(&store, 0, 0, 0), count, "{names:?}");
        let after = whole_store(&store);

        // The first line counts the edits.
        let redo = store.make_undo(&made_edit.unwrap().changes.undo).unwrap();
        assert_eq!(whole_store(&store)[1..], before[1..], "undo of {names:?}");
        store.make_undo(&redo.undo).unwrap();
        assert_eq!(whole_store(&store)[1..], after[1..], "redo of {names:?}");
    }
}
/// The formula goes on reading the column, and a column that was deleted comes back.
#[test]
fn a_column_gets_the_name_back_that_it_has_in_the_query() {
    let mut store = store_with_result();
    made(&mut store, &write("Data!D2", r#"[["Lunch"]]"#));
    assert_eq!(
        store.formula_source(0, 0, 0).unwrap(),
        r#"=COUNTIF(Signups[Lunch],"Soup")"#
    );

    made(&mut store, &refresh(&NAMES, FOUR_ROWS));
    assert_eq!(grid(&store)[0], " Name Class Meal");
    assert_eq!(
        store.formula_source(0, 0, 0).unwrap(),
        r#"=COUNTIF(Signups[Meal],"Soup")"#
    );
    assert_eq!(shown(&store, 0, 0, 0), "2");

    made(
        &mut store,
        r#"[{"action":"deleteCells","target":"Data!C2:C6","shift":"left"}]"#,
    );
    assert_eq!(grid(&store)[0], " Name Meal");
    made(&mut store, &refresh(&NAMES, TWO_ROWS));
    assert_eq!(grid(&store)[..2], [" Name Class Meal", " Ana 2b Soup"]);
    assert_eq!(shown(&store, 0, 0, 0), "1");
}

#[test]
fn a_result_of_another_definition_is_refused() {
    let mut store = store_with_result();
    let before = whole_store(&store);

    for (edit, code) in [
        (refresh_as("b", &NAMES, FOUR_ROWS), ProblemCode::WorkbookChanged),
        (
            r#"{"action":"setQueryResult","id":"q1","definitions":[],"columnNames":["Name"],"rows":[]}"#.to_owned(),
            ProblemCode::InvalidEdit,
        ),
        (refresh_as("a", &["Name"], FOUR_ROWS), ProblemCode::InvalidEdit),
    ] {
        let refused = apply(&mut store, &format!("[{edit}]")).0;
        assert_eq!(codes(&refused), [(code, String::new())], "{edit}");
        assert_eq!(whole_store(&store), before, "{edit}");
    }
}

/// The result of a query is as old as the oldest query that it joins.
#[test]
fn a_result_needs_the_definition_of_every_joined_query() {
    const JOIN: &str = r#"{"join":{"queryId":"q2","kind":"left","keys":[]}}"#;
    let joining = |text: &str| text.replace(r#"{"filter":{"isNull":"a"}}"#, JOIN);
    let mut store = store();
    let renamed = save("b").replace(
        r#""id":"q1","name":"Signups""#,
        r#""id":"q2","name":"Meals""#,
    );
    let second = renamed.replace(r#""tableId":"t1""#, r#""tableId":"t2""#);
    let answer = store.change_objects(&format!("[{},{second}]", joining(&save("a"))));
    assert!(!answer.contains("\"code\""), "{answer}");

    let first_alone = joining(&refresh(&NAMES, TWO_ROWS));
    let with_second = |filtered_by: &str| {
        let own = definition(filtered_by);
        let end = r#"}],"columnNames""#;
        first_alone.replacen(end, &format!(r#"}},{{"id":"q2","object":{own}{end}"#), 1)
    };
    for (edits, code) in [
        (first_alone.clone(), ProblemCode::InvalidEdit),
        (with_second("c"), ProblemCode::WorkbookChanged),
    ] {
        let refused = apply(&mut store, &edits).0;
        assert_eq!(codes(&refused), [(code, String::new())], "{edits}");
    }
    made(&mut store, &with_second("b"));
}

#[test]
fn a_totals_row_moves_with_the_last_row() {
    let mut store = store_with_result();
    change_table(
        &mut store,
        &[(r#""area":"B2:D4""#, r#""area":"B2:D5","totals":true"#)],
    );
    let count = r#"[["Total",null,{"formula":"=SUBTOTAL(103,Signups[Meal])"}]]"#;
    made(&mut store, &write("Data!B5:D5", count));

    made(&mut store, &refresh(&NAMES, FOUR_ROWS));
    assert_eq!(grid(&store)[4..], [" Dea 2b Rice", " Total  4"]);
    made(&mut store, &refresh(&NAMES, r#"[["Eva","2c","Soup"]]"#));
    assert_eq!(grid(&store)[1..], [" Eva 2c Soup", " Total  1"]);
}

#[test]
fn a_locked_cell_keeps_the_whole_result_out() {
    let mut store = store_with_result();
    let range = r#"{"id":"r1","areas":["C3"],"permission":"office"}"#;
    put(&mut store, &[("protectedRange", range)]);
    let before = whole_store(&store);

    let skipping = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };
    for rows in [TWO_ROWS, FOUR_ROWS] {
        let changed = refresh(&NAMES, &rows.replace("Ana", "Eva"));
        for options in [&EditOptions::default(), &skipping] {
            let list = edits_from_json(&changed).unwrap();
            let refused = open(&mut store, &NewIds::new(1), |workbook| {
                apply_edits(list, workbook, options)
            });
            assert_eq!(refused.0.status, EditStatus::Refused, "{rows}");
            assert_eq!(whole_store(&store), before, "{rows}");
        }
    }
}
