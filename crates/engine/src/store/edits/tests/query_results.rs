//! A query's result in its table, as recorded in Excel 16.0 (build 20625).

use sheetwrite_document::{
    apply_edits, check_edits, edits_from_json, EditOptions, EditStatus, NewIds, OnRefusedCell,
    ProblemCode, Undo,
};

use super::{apply, codes, open, paged_store, put, size, store, without_numbers, write};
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
    assert_eq!(grid(&store)[3..], [" Cem 2a Soup 3", " Dea 2b Rice 3"]);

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

/// Readers go by a column's id. Once, the columns took their new names by place, and a formula
/// that read the meals showed a name, without an error.
#[test]
fn a_result_in_another_order_fills_each_column_where_it_is() {
    let first_meal = r#"[[{"formula":"=INDEX(Signups[Meal],1)"}]]"#;
    for (names, row, expected, meal) in [
        (
            &["Meal", "Class", "Name"][..],
            r#"["Soup","2b","Ana"]"#,
            [" Name Class Meal Len", " Ana 2b Soup 3"],
            "Soup",
        ),
        (
            &["Class", "New", "Meal", "Name", "Last"],
            r#"["2b","n","Soup","Ana","l"]"#,
            [" Name Class New Meal Last Len", " Ana 2b n Soup l 3"],
            "Soup",
        ),
        (
            &["Meal", "New", "Name"],
            r#"["Soup","n","Ana"]"#,
            [" New Name Meal Len", " n Ana Soup 3"],
            "Soup",
        ),
        (
            &["Class", "Name"],
            r#"["2b","Ana"]"#,
            [" Name Class Len", " Ana 2b 3"],
            "#REF!",
        ),
    ] {
        let mut store = store_with_own_column();
        made(&mut store, &write("Data!A8", first_meal));
        let before = whole_store(&store);

        let edits = refresh(names, &format!("[{row},{row}]"));
        let (result, made_edit) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{names:?}");
        assert_eq!(grid(&store)[..2], expected, "{names:?}");
        assert_eq!(shown(&store, 0, 7, 0), meal, "{names:?}");
        check_way_back(
            &mut store,
            &before,
            &made_edit.unwrap().changes.undo,
            &edits,
        );
    }
}

/// An opened file doesn't say which columns came from the query, so their headers do.
#[test]
fn the_first_refresh_after_opening_a_file_finds_the_columns_by_their_headers() {
    let mut store = store_with_own_column();
    let answer = store.change_objects(&format!("[{}]", save("a")));
    assert!(!answer.contains("\"code\""), "{answer}");

    made(&mut store, &refresh(&NAMES, FOUR_ROWS));
    assert_eq!(grid(&store)[0], " Name Class Meal Len");
    assert_eq!(grid(&store)[3..], [" Cem 2a Soup 3", " Dea 2b Rice 3"]);
    assert_eq!(shown(&store, 0, 0, 0), "2");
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

/// Without the columns, the next refresh would go by the header names and could overwrite a
/// person's own column.
#[test]
fn only_a_refresh_says_which_columns_belong_to_the_query() {
    let mut store = store_with_result();
    let before = whole_store(&store);
    for (object_type, id, sheet, object) in [
        (
            "savedQuery",
            "q1",
            "",
            r#"{"output":{"tableId":"t1","tableName":"Signups","startCell":{"sheetId":"s1","cell":"B2"}}}"#,
        ),
        (
            "savedQuery",
            "q1",
            "",
            r#"{"output":{"tableId":"t1","tableName":"Signups","startCell":{"sheetId":"s1","cell":"B2"},"columns":[{"name":"Name","columnId":"c9"}]}}"#,
        ),
        (
            "table",
            "t1",
            r#""sheetName":"Data","#,
            r#"{"lastRemovedNumber":9}"#,
        ),
    ] {
        let edit = format!(
            r#"[{{"action":"setObject",{sheet}"type":"{object_type}","id":"{id}","object":{object}}}]"#
        );
        let (result, _) = apply(&mut store, &edit);
        let found: Vec<_> = codes(&result).into_iter().map(|(code, _)| code).collect();
        assert_eq!(found, [ProblemCode::InvalidEdit], "{edit}");
        assert_eq!(whole_store(&store), before, "{edit}");
    }

    let renamed =
        r#"[{"action":"setObject","type":"savedQuery","id":"q1","object":{"name":"Meals"}}]"#;
    made(&mut store, renamed);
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
        // Two go that aren't neighbors.
        (&["Class"], "#REF!"),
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
        check_way_back(
            &mut store,
            &before,
            &made_edit.unwrap().changes.undo,
            &edits,
        );
    }
}

/// The undo of a refresh that was just made, its redo, and a refresh after another undo.
fn check_way_back(store: &mut CellStore, before: &[String], undo: &Undo, edits: &str) {
    let after = whole_store(store);
    let shown_after = grid(store);

    let redo = store.make_undo(undo).unwrap().undo;
    assert_eq!(
        but_for_counts(whole_store(store)),
        but_for_counts(before.to_vec()),
        "undo of {edits}"
    );
    let second_undo = store.make_undo(&redo).unwrap().undo;
    assert_eq!(
        but_for_counts(whole_store(store)),
        but_for_counts(after),
        "redo of {edits}"
    );

    store.make_undo(&second_undo).unwrap();
    made(store, edits);
    assert_eq!(
        grid(store),
        shown_after,
        "a refresh after the undo of {edits}"
    );
}

/// The first line counts the edits, and an undo is one.
fn but_for_counts(lines: Vec<String>) -> Vec<String> {
    let rest = lines.into_iter().skip(1);
    rest.map(|line| without_numbers(&line)).collect()
}

/// It stays right after the column to its left, whichever columns of the query go.
#[test]
fn an_own_column_between_those_of_the_query_outlives_them() {
    for (names, expected) in [
        (&["Class", "Meal"][..], " Own Class Meal"),
        (&["Name", "Class"], " Name Own Class"),
        (&["X", "Class"], " Own X Class"),
        (&["X", "Y"], " Own X Y"),
    ] {
        let mut store = store_with_result();
        let insert = r#"[{"action":"insertCells","target":"Data!C2:C4","shift":"right"}]"#;
        made(&mut store, insert);
        made(
            &mut store,
            &write("Data!C2:C4", r#"[["Own"],["o1"],["o2"]]"#),
        );
        let before = whole_store(&store);

        let row = |number: u32| -> Vec<_> {
            names.iter().map(|name| format!("{name}{number}")).collect()
        };
        let edits = refresh(names, &format!("[{:?},{:?}]", row(1), row(2)));
        let (result, made_edit) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{names:?}");
        assert_eq!(grid(&store)[0], expected);
        for (line, own) in [(1, "o1"), (2, "o2")] {
            assert!(
                grid(&store)[line].contains(own),
                "{names:?}: {:?}",
                grid(&store)
            );
        }
        check_way_back(
            &mut store,
            &before,
            &made_edit.unwrap().changes.undo,
            &edits,
        );
    }
}

/// The saved query still names the column that was deleted.
#[test]
fn a_column_added_after_a_deleted_one_is_a_persons_own() {
    let mut store = store_with_result();
    made(
        &mut store,
        r#"[{"action":"deleteCells","target":"Data!D2:D4","shift":"left"}]"#,
    );
    made(&mut store, &resize("B2:D4"));
    made(
        &mut store,
        &write("Data!D2:D4", r#"[["Paid"],["p1"],["p2"]]"#),
    );

    made(&mut store, &refresh(&NAMES, TWO_ROWS));
    assert_eq!(
        grid(&store),
        [
            " Name Class Meal Paid",
            " Ana 2b Soup p1",
            " Ben 2a Rice p2"
        ]
    );
    made(&mut store, &refresh(&["Name"], r#"[["Ana"],["Ben"]]"#));
    assert_eq!(grid(&store), [" Name Paid", " Ana p1", " Ben p2"]);
}

fn resize(area: &str) -> String {
    format!(r#"[{{"action":"resizeTable","name":"Signups","target":"Data!{area}"}}]"#)
}

fn column_numbers(store: &CellStore) -> Vec<u32> {
    let table = store.sheet_objects(0, "table").unwrap();
    let ids = table.split(r#""id":"column-"#).skip(1);
    ids.map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn no_column_gets_the_number_of_one_that_was_there() {
    let mut store = store_with_result();
    assert_eq!(column_numbers(&store), [2, 3, 4]);
    let (_, added) = apply(&mut store, &resize("B2:E4"));
    assert_eq!(column_numbers(&store), [2, 3, 4, 5]);

    // Others add one more and remove it before this person's undo.
    made(&mut store, &resize("B2:F4"));
    made(&mut store, &resize("B2:E4"));
    store.make_undo(&added.unwrap().changes.undo).unwrap();
    assert_eq!(column_numbers(&store), [2, 3, 4]);
    made(&mut store, &resize("B2:E4"));
    assert_eq!(column_numbers(&store), [2, 3, 4, 7]);

    let (_, removed) = apply(&mut store, &resize("B2:D4"));
    store.make_undo(&removed.unwrap().changes.undo).unwrap();
    assert_eq!(
        column_numbers(&store),
        [2, 3, 4, 7],
        "the same one comes back"
    );

    // Somebody puts the whole table, and doesn't know of the removed ones.
    made(&mut store, &resize("B2:D4"));
    let number = r#","lastRemovedNumber":7"#;
    change_table(&mut store, &[(number, "")]);
    assert!(store.sheet_objects(0, "table").unwrap().contains(number));
    made(&mut store, &resize("B2:E4"));
    assert_eq!(column_numbers(&store), [2, 3, 4, 8]);
}

/// Neither becomes the same as another header of the table.
#[test]
fn a_taken_header_gets_a_number_that_no_other_one_has() {
    let mut store = store_with_own_column();
    made(&mut store, &refresh(&["Len", "Len2"], r#"[["a","b"]]"#));
    assert_eq!(grid(&store)[0], " Len3 Len2 Len");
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

    let of_other_source = refresh_as("a", &NAMES, FOUR_ROWS).replace(r#""form""#, r#""other""#);
    for (edit, code) in [
        (of_other_source, ProblemCode::WorkbookChanged),
        (refresh_as("a", &["A", "B", "a"], FOUR_ROWS), ProblemCode::InvalidEdit),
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
    for changed in [
        refresh(&NAMES, &TWO_ROWS.replace("Ana", "Eva")),
        refresh(&NAMES, &FOUR_ROWS.replace("Ana", "Eva")),
        refresh(&["No", "Name", "Class", "Meal"], r#"[["1","a","b","c"]]"#),
        refresh(&["Name", "Meal"], r#"[["a","c"],["d","e"]]"#),
        refresh(&["X"], r#"[["a"],["d"]]"#),
    ] {
        for options in [&EditOptions::default(), &skipping] {
            let list = edits_from_json(&changed).unwrap();
            let refused = open(&mut store, &NewIds::new(1), |workbook| {
                apply_edits(list, workbook, options)
            });
            assert_eq!(refused.0.status, EditStatus::Refused, "{changed}");
            assert_eq!(whole_store(&store), before, "{changed}");
        }
    }
}

#[test]
fn a_locked_cell_in_an_own_column_keeps_the_result_out_too() {
    let mut store = store_with_own_column();
    let range = r#"{"id":"r1","areas":["E3"],"permission":"office"}"#;
    put(&mut store, &[("protectedRange", range)]);
    let before = whole_store(&store);

    let refused = apply(
        &mut store,
        &refresh(&NAMES, &TWO_ROWS.replace("Ana", "Eva")),
    )
    .0;

    assert_eq!(
        codes(&refused),
        [(ProblemCode::Protected, "Data!E3".to_owned())]
    );
    assert_eq!(whole_store(&store), before);
}

#[test]
fn a_result_has_values_and_no_formulas() {
    let with_formula = refresh(&["Name"], r#"[[{"formula":"=1+1"}]]"#);
    assert!(edits_from_json(&with_formula).is_err());
}

/// Nobody knows what is in them.
#[test]
fn the_first_result_waits_for_cells_that_are_not_loaded() {
    let (columns, rows) = size();
    let mut not_loaded = CellStore::new();
    let sheet = not_loaded
        .new_paged_sheet(columns, rows, 0, 1 << 20, 1 << 20)
        .unwrap();
    not_loaded.set_sheet_name(sheet, "s1", "Data");

    for (mut store, status) in [
        (not_loaded, EditStatus::Refused),
        (paged_store(1 << 20, |_| ()), EditStatus::Changed),
    ] {
        let answer = store.change_objects(&format!("[{}]", save("a")));
        assert!(!answer.contains("\"code\""), "{answer}");
        let result = apply(&mut store, &refresh(&NAMES, TWO_ROWS)).0;
        assert_eq!(result.status, status, "{:?}", result.problems);
    }
}

#[test]
fn the_first_result_is_undone_to_blank_cells() {
    let mut store = store_with_query();
    let before = whole_store(&store);
    let edits = refresh(&NAMES, TWO_ROWS);

    let (_, made_edit) = apply(&mut store, &edits);

    check_way_back(
        &mut store,
        &before,
        &made_edit.unwrap().changes.undo,
        &edits,
    );
}

/// A new column is called after the one to its left at first, here `Q2`.
#[test]
fn a_renamed_column_gets_its_name_back_and_stays_the_same_one() {
    let mut store = store_with_query();
    made(&mut store, &refresh(&["Q1", "Q2"], "[[1,2],[10,20]]"));
    made(&mut store, &write("Data!C2", r#"[["Mine"]]"#));
    let sum = r#"[[{"formula":"=SUM(Signups[Mine])"}]]"#;
    made(&mut store, &write("Data!A1", sum));
    let [first, second] = column_numbers(&store)[..] else {
        panic!("two columns");
    };
    let before = whole_store(&store);

    let edits = refresh(&["Q1", "New", "Q2"], "[[1,5,2],[10,50,20]]");
    let (result, made_edit) = apply(&mut store, &edits);

    assert_eq!(codes(&result), []);
    assert_eq!(grid(&store), [" Q1 New Q2", " 1 5 2", " 10 50 20"]);
    assert_eq!(shown(&store, 0, 0, 0), "22");
    let numbers = column_numbers(&store);
    assert_eq!((numbers[0], numbers[2]), (first, second));
    check_way_back(
        &mut store,
        &before,
        &made_edit.unwrap().changes.undo,
        &edits,
    );
}

/// Each takes a name that another column of the table has until then.
#[test]
fn columns_can_take_each_others_names_there_and_back() {
    for names in [["Column1", "Name2", "Q1"], ["Q1", "Name2", "Column1"]] {
        let mut store = store_with_query();
        made(&mut store, &refresh(&["Q1"], "[[1]]"));
        made(&mut store, &write("Data!B2", r#"[["Column1"]]"#));
        let before = whole_store(&store);

        let edits = refresh(&names, "[[7,8,9]]");
        let (result, made_edit) = apply(&mut store, &edits);

        assert_eq!(codes(&result), []);
        let headers = format!(" {}", names.join(" "));
        assert_eq!(grid(&store), [headers.as_str(), " 7 8 9"]);
        check_way_back(
            &mut store,
            &before,
            &made_edit.unwrap().changes.undo,
            &edits,
        );
    }
}

/// Each got the other's name from a person. A header that looks like a number stays a text.
#[test]
fn renamed_headers_come_back_as_the_texts_that_they_were() {
    for [one, other] in [["Q1", "Q2"], ["2024", "1/2"]] {
        let mut store = store_with_query();
        let edits = refresh(&[one, other], "[[1,2],[10,20]]");
        made(&mut store, &edits);
        made(&mut store, &write("Data!B2:C2", r#"[["a","b"]]"#));
        made(
            &mut store,
            &write("Data!B2:C2", &format!(r#"[["{other}","{one}"]]"#)),
        );
        made(
            &mut store,
            &write("Data!A1", r#"[[{"formula":"=TYPE(B2)"}]]"#),
        );
        let numbers = column_numbers(&store);
        let before = whole_store(&store);

        let (result, made_edit) = apply(&mut store, &edits);

        assert_eq!(codes(&result), []);
        assert_eq!(grid(&store)[0], format!(" {one} {other}"));
        assert_eq!(shown(&store, 0, 0, 0), "2");
        assert_eq!(column_numbers(&store), numbers);
        check_way_back(
            &mut store,
            &before,
            &made_edit.unwrap().changes.undo,
            &edits,
        );
    }
}
#[test]
fn a_hidden_header_is_not_written() {
    let mut store = store_with_result();
    made(
        &mut store,
        r#"[{"action":"setTableRows","name":"Signups","header":false}]"#,
    );
    made(&mut store, &write("Data!B2", r#"[["mine"]]"#));

    made(
        &mut store,
        &refresh(&["Class", "Age"], r#"[["2b",8],["2a",7]]"#),
    );

    assert_eq!(grid(&store), [" mine", " 2b 8", " 2a 7"]);
    let table = store.sheet_objects(0, "table").unwrap();
    assert!(
        table.contains(r#""name":"Class"},"#) && table.contains(r#""name":"Age"}"#),
        "{table}"
    );
}

/// Starting over would give a removed column's number again.
#[test]
fn a_number_past_the_limit_is_refused_or_only_a_text() {
    let mut store = store_with_result();
    let table = store.sheet_objects(0, "table").unwrap();
    let only = table.trim_start_matches('[').strip_suffix(']').unwrap();
    for (number, is_read) in [(1_000_000_000_u32, true), (1_000_000_001, false)] {
        let end = format!(r#"}}],"lastRemovedNumber":{number}}}"#);
        let changed = only.replace("}]}", &end);
        let answer = store.change_objects(&format!(
            r#"[{{"type":"table","sheetId":"s1","put":{changed}}}]"#
        ));
        assert_eq!(!answer.contains("\"code\""), is_read, "{answer}");
    }

    let mut store = store_with_result();
    change_table(&mut store, &[("column-3", "column-4294967295")]);
    made(&mut store, &resize("B2:F4"));
    assert!(store
        .sheet_objects(0, "table")
        .unwrap()
        .contains(r#""column-6""#));
}

/// Its automatic name and id would be the same as before, but the number isn't free any more.
#[test]
fn a_column_deleted_from_the_middle_comes_back_with_its_id() {
    let mut store = store_with_query();
    made(&mut store, &refresh(&["Q1", "Q3", "Q2"], "[]"));
    // The highest number in the middle, with the name that a new column gets there.
    let (q2, q3) = (
        r#"{"id":"column-4","name":"Q2"}"#,
        r#"{"id":"column-3","name":"Q3"}"#,
    );
    change_table(
        &mut store,
        &[(&format!("{q3},{q2}"), &format!("{q2},{q3}"))],
    );
    made(&mut store, &write("Data!B2:D2", r#"[["Q1","Q2","Q3"]]"#));
    let before = column_numbers(&store);
    assert_eq!(before, [2, 4, 3]);

    let delete = r#"[{"action":"deleteCells","target":"Data!C:C"}]"#;
    let (_, made_edit) = apply(&mut store, delete);
    store.make_undo(&made_edit.unwrap().changes.undo).unwrap();

    assert_eq!(column_numbers(&store), before);
}

/// One whose rows are all beside the query's moves along both ways, as recorded. One that is only
/// half beside would be torn when a column goes.
#[test]
fn a_table_beside_the_result_moves_whole_or_nothing_does() {
    let with_age = [NAMES.as_slice(), &["Age"]].concat();
    for (area, is_torn) in [("F3:G4", false), ("F3:G6", true), ("F8:G9", false)] {
        let mut store = store_with_result();
        let second = format!(
            r#"{{"id":"t2","name":"Second","area":"{area}","columns":[{{"id":"a","name":"P"}},{{"id":"b","name":"Q"}}]}}"#
        );
        put(&mut store, &[("table", &second)]);
        if is_torn {
            // Excel refuses this as well, but leaves the new column at the end.
            let between = refresh(&["Name", "Age", "Class", "Meal"], r#"[["a",1,"b","c"]]"#);
            let before = whole_store(&store);
            let (result, _) = apply(&mut store, &between);
            assert_eq!(result.status, EditStatus::Refused, "{area}");
            assert_eq!(whole_store(&store), before, "{area}");
        }
        made(
            &mut store,
            &refresh(&with_age, r#"[["a","b","c",1],["d","e","f",2]]"#),
        );
        let moved = store.sheet_objects(0, "table").unwrap();
        assert!(
            moved.contains(&area.replace('G', "H").replace('F', "G")),
            "{moved}"
        );

        let before = whole_store(&store);
        let (result, _) = apply(&mut store, &refresh(&NAMES, TWO_ROWS));
        if is_torn {
            assert_eq!(result.status, EditStatus::Refused, "{area}");
            assert_eq!(whole_store(&store), before, "{area}");
            continue;
        }
        assert_eq!(codes(&result), [], "{area}");
        let back = store.sheet_objects(0, "table").unwrap();
        let expected = if area == "F8:G9" { "G8:H9" } else { area };
        assert!(back.contains(expected), "{back}");
    }
}

/// Nobody else hears of such an edit, and everybody numbers the next column alone.
#[test]
fn a_checked_or_a_refused_edit_uses_no_number() {
    let columns = r#"{"action":"insertCells","target":"Data!C:C"}"#;
    let cells = r#"{"action":"insertCells","target":"Data!C2:C4","shift":"right"}"#;
    let nowhere = r#"{"action":"clearCells","target":"Missing!A1"}"#;
    // Other code moves a table that has formulas.
    for (mut store, wider) in [
        (store_with_result(), "B2:E4"),
        (store_with_own_column(), "B2:F4"),
    ] {
        let list_of_one = resize(wider);
        let resized = list_of_one.trim_start_matches('[').trim_end_matches(']');
        let before = whole_store(&store);
        for edit in [columns, cells, resized] {
            let list = edits_from_json(&format!("[{edit}]")).unwrap();
            let checked = open(&mut store, &NewIds::new(1), |workbook| {
                check_edits(list, workbook, &EditOptions::default())
            });
            assert_eq!(checked.0.status, EditStatus::Changed, "{edit}");
            assert_eq!(whole_store(&store), before, "{edit} checked");

            let refused = apply(&mut store, &format!("[{edit},{nowhere}]")).0;
            assert_eq!(refused.status, EditStatus::Refused, "{edit}");
            assert_eq!(whole_store(&store), before, "{edit} refused");
        }

        made(&mut store, &resize(wider));
        assert_eq!(column_numbers(&store), [2, 3, 4, 5]);
    }
}

/// Only the number is left of it, so the next column gets a new one.
#[test]
fn a_column_that_comes_and_goes_in_one_list_leaves_its_number() {
    let both = r#"[{"action":"insertCells","target":"Data!C:C"},{"action":"deleteCells","target":"Data!C:C"}]"#;
    // Other code moves a table that has formulas.
    for (mut store, wider) in [
        (store_with_result(), "B2:E4"),
        (store_with_own_column(), "B2:F4"),
    ] {
        let (result, made_edit) = apply(&mut store, both);
        assert_eq!(
            (result.status, codes(&result)),
            (EditStatus::Changed, Vec::new())
        );
        assert!(made_edit.is_some());
        assert_eq!(column_numbers(&store), [2, 3, 4]);

        made(&mut store, &resize(wider));
        assert_eq!(column_numbers(&store), [2, 3, 4, 6]);
    }
}
