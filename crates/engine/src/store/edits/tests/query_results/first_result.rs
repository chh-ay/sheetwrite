//! The first result of a query makes its table, where there is room and under a name for one.

use super::*;

#[test]
fn it_makes_no_table_that_is_named_like_a_cell() {
    let mut store = store();
    let query = save("a").replace(r#""tableName":"Signups""#, r#""tableName":"AB12""#);
    let answer = store.change_objects(&format!("[{query}]"));
    assert!(!answer.contains("\"code\""), "{answer}");

    let refused = apply(&mut store, &refresh(&NAMES, TWO_ROWS)).0;

    let expected = [(ProblemCode::InvalidEdit, "Data!B2:D4".to_owned())];
    assert_eq!(codes(&refused), expected);
    assert!(grid(&store).is_empty());
}

#[test]
fn it_makes_the_table_only_on_blank_cells() {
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
