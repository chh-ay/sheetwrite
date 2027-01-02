//! Edits of which a part alone would be wrong, and objects past the stored cells.

use super::undo::protect_sheet;
use super::*;

const OPEN_CELLS: &str =
    r#"{"action":"setCellStyle","target":"Data!A1:D8","style":{"protection":{"locked":false}}}"#;
const MERGE: &str = r#"{"action":"mergeCells","target":"Data!A1:B2"}"#;
const TABLE: &str = r#"{"id":"t1","name":"Sales","area":"A1:B3","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}"#;

/// Loads to that table, as in an opened file: no refresh has said yet which columns are its own.
const QUERY: &str = r#"[{"type":"savedQuery","put":{"id":"q1","name":"Sales","source":{"host":{"sourceId":"s","columns":[{"id":"a","name":"A","type":"text"}]}},"steps":[],"output":{"tableId":"t1","tableName":"Sales","startCell":{"sheetId":"s1","cell":"A1"}}}}]"#;

fn refresh(names: &str, rows: &str) -> String {
    let source = r#"{"host":{"sourceId":"s","columns":[{"id":"a","name":"A","type":"text"}]}}"#;
    format!(
        r#"{{"action":"setQueryResult","id":"q1","definitions":[{{"id":"q1","object":{{"name":"Sales","source":{source},"steps":[]}}}}],"columnNames":{names},"rows":{rows}}}"#
    )
}

fn put(workbook: &mut Workbook, object_type: &str, json: &str) {
    let change = format!(r#"[{{"type":"{object_type}","sheetId":"s1","put":{json}}}]"#);
    let answer = workbook.store.bound().change_objects(&change);
    assert!(!answer.contains("\"code\""), "{answer}");
}

fn objects(workbook: &Workbook, object_type: &str) -> String {
    workbook
        .store
        .shown()
        .sheet_objects(0, object_type)
        .unwrap()
}

/// Everything that one of these edits can change.
fn seen(workbook: &Workbook) -> (Vec<String>, [String; 3]) {
    let places = (0..6).flat_map(|row| (0..4).map(move |column| (row, column)));
    let cells = places.map(|(row, column)| {
        let cell = workbook.store().get_cell(0, row, column);
        cell.string().unwrap_or_else(|| cell.num().to_string())
    });
    let kinds = ["merge", "table", "note"];
    (cells.collect(), kinds.map(|kind| objects(workbook, kind)))
}

/// Makes the edit with these cells closed, or the whole sheet. A refused one changes nothing.
fn try_with_closed(
    (has_table, edit): (bool, &str),
    closed: &str,
    on_refused_cell: OnRefusedCell,
) -> (EditStatus, (Vec<String>, [String; 3])) {
    let mut workbook = empty();
    write(&mut workbook, "Data!A2:B4", "[[1,2],[3,4],[5,6]]");
    put(
        &mut workbook,
        "note",
        r#"{"id":"n","cell":"B2","text":"T"}"#,
    );
    if has_table {
        put(&mut workbook, "table", TABLE);
        write(&mut workbook, "Data!A1:B1", r#"[["Item","Count"]]"#);
        let answer = workbook.store.bound().change_objects(QUERY);
        assert!(!answer.contains("\"code\""), "{answer}");
    }
    make(&mut workbook, OPEN_CELLS);
    if closed == "sheet" {
        protect_sheet(&mut workbook);
    } else {
        let range = format!(r#"{{"id":"r","areas":["{closed}"]}}"#);
        protect(&mut workbook, &range);
    }

    let before = seen(&workbook);
    let options = EditOptions {
        on_refused_cell,
        ..EditOptions::default()
    };
    let list = edits_from_json(&format!("[{edit}]")).unwrap();
    let status = workbook.edit(list, &options).status;
    let after = seen(&workbook);
    if status == EditStatus::Refused {
        assert_eq!(after, before, "{edit} with {closed} closed");
    }
    (status, after)
}

/// With skipped cells, a merge once emptied its cells and then wasn't made.
#[test]
fn skipping_makes_no_difference_to_an_edit_that_is_one_whole() {
    let refreshes = [
        refresh(r#"["Item","Count"]"#, "[[7,8],[9,10]]"),
        refresh(r#"["Item","New","Count"]"#, "[[7,0,8],[9,0,10]]"),
        refresh(r#"["Item","Count"]"#, "[[7,8],[9,10],[11,12]]"),
        refresh(r#"["Count"]"#, "[[8],[10]]"),
    ];
    let cases = [
        (false, MERGE),
        (
            false,
            r#"{"action":"createTable","target":"Data!A1:B3","hasHeaderRow":true}"#,
        ),
        (
            false,
            r#"{"action":"createTable","target":"Data!A1:B3","hasHeaderRow":false}"#,
        ),
        (
            true,
            r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
        ),
        (
            true,
            r#"{"action":"setTableRows","name":"Sales","header":false}"#,
        ),
        (
            true,
            r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:C3"}"#,
        ),
        (true, r#"{"action":"tableToCells","name":"Sales"}"#),
    ];
    let of_queries = refreshes.iter().map(|edit| (true, edit.as_str()));
    let mut refused_count = 0;
    for case in cases.into_iter().chain(of_queries) {
        for closed in ["sheet", "B1", "B2", "B3"] {
            let whole = try_with_closed(case, closed, OnRefusedCell::RejectBatch);
            let skipping = try_with_closed(case, closed, OnRefusedCell::Skip);
            assert_eq!(skipping, whole, "{} with {closed} closed", case.1);
            refused_count += usize::from(whole.0 == EditStatus::Refused);
        }
    }
    assert!(refused_count >= 30, "only {refused_count} were refused");
}

/// The sheet stores eight rows. A clear that left the rest said "nothing to do" the next time.
#[test]
fn clearing_whole_columns_takes_objects_below_the_stored_rows() {
    let link = r#"{"id":"o","areas":["B:B"],"target":{"web":"https://example.com/"}}"#;
    for (object_type, part, object) in [
        (
            "validationRule",
            "validationRules",
            r#"{"id":"o","areas":["B:B"],"condition":{"formula":"=TRUE"},"alert":{"style":"stop"}}"#,
        ),
        (
            "conditionalFormat",
            "styles",
            r#"{"id":"o","areas":["B:B"],"priority":1,"condition":{"formula":"=TRUE"}}"#,
        ),
        ("link", "links", link),
        ("link", "content", link),
        ("note", "notes", r#"{"id":"o","cell":"B5000","text":"T"}"#),
    ] {
        for target in ["B:B", "A:C", "B5:B6000"] {
            let mut workbook = empty();
            write(&mut workbook, "Data!B1", "5");
            put(&mut workbook, object_type, object);
            let clear =
                format!(r#"{{"action":"clearCells","target":"Data!{target}","parts":["{part}"]}}"#);

            make(&mut workbook, &clear);

            let left = objects(&workbook, object_type);
            if target == "B5:B6000" && object_type != "note" {
                assert!(left.contains("B1:B4"), "{object_type} {target}: {left}");
                assert!(left.contains("B6001:"), "{object_type} {target}: {left}");
            } else {
                assert_eq!(left, "[]", "{object_type} {target}");
            }
            workbook.undo(&UndoOptions::default());
            assert!(objects(&workbook, object_type).contains(r#""id":"o""#));
        }
    }
}

/// `session-clear-formats-merged`: Excel refuses a part of the merged cells.
#[test]
fn clearing_formats_takes_merged_cells_apart() {
    for target in ["B2", "B1:C5"] {
        for options in [OnRefusedCell::RejectBatch, OnRefusedCell::Skip] {
            let mut workbook = empty();
            write(&mut workbook, "Data!A1", "5");
            make(&mut workbook, MERGE);
            let merged = seen(&workbook);
            let clear = format!(
                r#"[{{"action":"clearCells","target":"Data!{target}","parts":["styles"]}}]"#
            );

            let refused = workbook.edit(
                edits_from_json(&clear).unwrap(),
                &EditOptions {
                    on_refused_cell: options,
                    ..EditOptions::default()
                },
            );

            assert_eq!(codes(&refused), [ProblemCode::SplitsMerge], "{target}");
            assert_eq!(seen(&workbook), merged, "{target}");
        }
    }

    for target in ["A1:B2", "A1:D5"] {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1", "5");
        make(&mut workbook, MERGE);
        let merged = seen(&workbook);
        let clear =
            format!(r#"{{"action":"clearCells","target":"Data!{target}","parts":["styles"]}}"#);

        make(&mut workbook, &clear);

        let apart = seen(&workbook);
        assert_eq!(objects(&workbook, "merge"), "[]", "{target}");
        workbook.undo(&UndoOptions::default());
        assert_eq!(seen(&workbook), merged, "{target}");
        workbook.redo(&UndoOptions::default());
        assert_eq!(seen(&workbook), apart, "{target}");
    }
}

/// The values are back under it otherwise, where nobody sees them and a sum counts them.
#[test]
fn a_merge_is_undone_whole_or_not_at_all() {
    for options in [UndoOptions::default(), skipping()] {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:B2", "[[1,2],[3,4]]");
        make(&mut workbook, MERGE);
        protect(&mut workbook, r#"{"id":"r","areas":["B2"]}"#);
        let merged = seen(&workbook);

        let undone = workbook.undo(&options);

        // The value in B2 and the merge each say why.
        assert_eq!(undone.status, EditStatus::Refused);
        assert!(codes(&undone)
            .iter()
            .all(|code| *code == ProblemCode::Protected));
        assert_eq!(seen(&workbook), merged);
    }
}

#[test]
fn a_rule_on_fewer_cells_takes_none_from_another_rule() {
    let rule = |id: &str, area: &str| {
        format!(
            r#"{{"id":"{id}","areas":["{area}"],"condition":{{"formula":"=TRUE"}},"alert":{{"style":"stop"}}}}"#
        )
    };
    let mut workbook = empty();
    put(&mut workbook, "validationRule", &rule("v1", "B2:B5"));
    put(&mut workbook, "validationRule", &rule("v2", "B4:B8"));

    make(
        &mut workbook,
        r#"{"action":"setObject","sheetName":"Data","type":"validationRule","id":"v1","object":{"areas":["B2:B3"]}}"#,
    );

    let rules = objects(&workbook, "validationRule");
    assert!(rules.contains(r#""areas":["B2:B3"]"#), "{rules}");
    assert!(rules.contains(r#""areas":["B4:B8"]"#), "{rules}");
}

/// A1:B1 meets only B1:B3. Grown to A1:B3, it meets A3:A4, and with row 4 also B4:C4.
#[test]
fn a_merge_grows_until_no_other_sticks_out() {
    let mut workbook = empty();
    for (id, area) in [
        ("m1", "B1:B3"),
        ("m2", "A3:A4"),
        ("m3", "B4:C4"),
        ("m4", "D4:D5"),
    ] {
        let merge = format!(r#"{{"id":"{id}","area":"{area}"}}"#);
        put(&mut workbook, "merge", &merge);
    }

    make(
        &mut workbook,
        r#"{"action":"mergeCells","target":"Data!A1:B1"}"#,
    );

    let merges = objects(&workbook, "merge");
    assert_eq!(merges.matches(r#""area""#).count(), 2, "{merges}");
    assert!(merges.contains(r#""area":"A1:C4""#), "{merges}");
    assert!(merges.contains(r#""area":"D4:D5""#), "{merges}");
}

#[test]
fn merging_areas_that_meet_is_refused_or_done_in_turn() {
    let mut workbook = empty();
    let twice =
        edits_from_json(r#"[{"action":"mergeCells","target":"Data!A1:B2,B2:C3"}]"#).unwrap();
    let refused = workbook.edit(twice, &EditOptions::default());
    assert_eq!(codes(&refused), [ProblemCode::InvalidEdit]);

    // Both grow from the merge in B2:C3.
    put(&mut workbook, "merge", r#"{"id":"m","area":"B2:C3"}"#);
    make(
        &mut workbook,
        r#"{"action":"mergeCells","target":"Data!A2:B2,C3:D3"}"#,
    );
    let merges = objects(&workbook, "merge");
    assert!(merges.contains(r#""area":"A2:D3""#), "{merges}");
}
