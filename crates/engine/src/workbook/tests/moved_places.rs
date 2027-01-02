use super::*;

const SORT_COLUMN_A_DOWN: &str = r#"{"action":"sortRows","target":"Data!A1:B2","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;

/// Numbers in A1:B2 of "Data", and the blank sheet "My sheet".
fn two_sheets() -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "My sheet")] {
        let sheet = store.add_sheet(8, 4);
        store.set_sheet_name(sheet, id, name);
    }
    let mut workbook = workbook_of(store);
    write(&mut workbook, "Data!A1:B2", "[[1,2],[3,4]]");
    workbook
}

fn places_in(workbook: &Workbook, result: &EditResult, places: &str) -> Option<String> {
    let now = workbook.places_after(places, result);
    now.map(Result::unwrap)
}

/// `after` is where the places are after the edits and after their redo, `back` where those
/// are after the undo.
#[track_caller]
fn check(edits: &str, places: &str, after: &str, back: &str) {
    let mut workbook = two_sheets();
    let list = edits_from_json(&format!("[{edits}]")).unwrap();
    let options = UndoOptions::default();

    let made = workbook.edit(list, &EditOptions::default());
    assert_eq!(made.status, EditStatus::Changed, "{edits}: {made:?}");
    let now = places_in(&workbook, &made, places);
    assert_eq!(now.as_deref(), Some(after), "{edits}");
    let undone = workbook.undo(&options);
    let now = places_in(&workbook, &undone, after);
    assert_eq!(now.as_deref(), Some(back), "undo of {edits}");
    let redone = workbook.redo(&options);
    let now = places_in(&workbook, &redone, places);
    assert_eq!(now.as_deref(), Some(after), "redo of {edits}");
}

/// The grid sends its places with the names from before the edit.
#[test]
fn a_place_goes_along_with_the_name_of_its_sheet() {
    let places = r#"[["Data!B2"],["'My sheet'!A1"]]"#;
    let rename =
        r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"name":"It's new"}}"#;
    check(
        rename,
        places,
        r#"[["'It''s new'!B2"],["'My sheet'!A1"]]"#,
        places,
    );

    let and_insert = format!(r#"{rename},{{"action":"insertCells","target":"'It''s new'!1:1"}}"#);
    check(
        &and_insert,
        places,
        r#"[["'It''s new'!B3"],["'My sheet'!A1"]]"#,
        places,
    );

    // What is gone stays gone for the grid, also when the sheet comes back.
    check(
        r#"{"action":"removeSheet","sheetName":"Data"}"#,
        places,
        r#"[[],["'My sheet'!A1"]]"#,
        r#"[[],["'My sheet'!A1"]]"#,
    );
}

#[test]
fn a_place_goes_along_with_its_cells_in_an_edit_its_undo_and_its_redo() {
    for (edit, places, after, back) in [
        // No cell is stored in these rows, so `moved_cells` names none.
        (
            r#"{"action":"insertCells","target":"Data!5:5"}"#,
            r#"[["Data!A7"],["Data!4:5","Data!C:D"]]"#,
            r#"[["Data!A8"],["Data!4:6","Data!C:D"]]"#,
            r#"[["Data!A7"],["Data!4:5","Data!C:D"]]"#,
        ),
        // What was deleted stays deleted.
        (
            r#"{"action":"deleteCells","target":"Data!7:7"}"#,
            r#"[["Data!A7"],["Data!A6:B8"],["Data!A8"],["Data!6:8"],["Data!7:7","Data!B:B"]]"#,
            r#"[[],["Data!A6:B7"],["Data!A7"],["Data!6:7"],["Data!B:B"]]"#,
            r#"[[],["Data!A6:B8"],["Data!A8"],["Data!6:8"],["Data!B:B"]]"#,
        ),
        (
            r#"{"action":"insertCells","target":"Data!6:6"}"#,
            r#"[["Data!B7:E9"]]"#,
            r#"[["Data!B8:E10"]]"#,
            r#"[["Data!B7:E9"]]"#,
        ),
        (
            r#"{"action":"insertCells","target":"Data!8:8"}"#,
            r#"[["Data!B7:E9"]]"#,
            r#"[["Data!B7:E10"]]"#,
            r#"[["Data!B7:E9"]]"#,
        ),
        // A range that is pushed only in part stays, and the cell goes.
        (
            r#"{"action":"insertCells","target":"Data!A1","shift":"down"}"#,
            r#"[["Data!A2"],["Data!A1:B2"],["Data!B2"],["Data!2:2","Data!A:A"]]"#,
            r#"[["Data!A3"],["Data!A1:B2"],["Data!B2"],["Data!2:2","Data!A:A"]]"#,
            r#"[["Data!A2"],["Data!A1:B2"],["Data!B2"],["Data!2:2","Data!A:A"]]"#,
        ),
        (
            SORT_COLUMN_A_DOWN,
            r#"[["Data!B1"],["Data!A1:B2"],["Data!A:A","Data!1:1"]]"#,
            r#"[["Data!B2"],["Data!A1:B2"],["Data!A:A","Data!1:1"]]"#,
            r#"[["Data!B1"],["Data!A1:B2"],["Data!A:A","Data!1:1"]]"#,
        ),
        // A formula over rows 5 to 7 would now read all rows down to 8.
        (
            r#"{"action":"moveCells","source":"Data!6:6","startCell":"Data!A9","destinationMode":"insert"}"#,
            r#"[["Data!5:6"],["Data!B6"]]"#,
            r#"[["Data!5:5","Data!8:8"],["Data!B8"]]"#,
            r#"[["Data!5:5","Data!6:6"],["Data!B6"]]"#,
        ),
        // A cell on the target stays, so two places are on one cell now.
        (
            r#"{"action":"moveCells","source":"Data!A1","startCell":"Data!C3"}"#,
            r#"[["Data!A1"],["Data!A1:B2"],["Data!C3"],["Data!B2:D4"]]"#,
            r#"[["Data!C3"],["Data!A1:B2"],["Data!C3"],["Data!B2:D4"]]"#,
            r#"[["Data!A1"],["Data!A1:B2"],["Data!A1"],["Data!B2:D4"]]"#,
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:B2","startCell":"'My sheet'!B2"}"#,
            r#"[["Data!B2","Data!D4"],["'My sheet'!B2"],["Data!1:2","'My sheet'!B:B"]]"#,
            r#"[["'My sheet'!C3","Data!D4"],["'My sheet'!B2"],["Data!1:2","'My sheet'!B:B"]]"#,
            r#"[["Data!B2","Data!D4"],["Data!A1"],["Data!1:2","'My sheet'!B:B"]]"#,
        ),
    ] {
        check(edit, places, after, back);
    }
}

#[test]
fn a_place_goes_through_all_moves_of_one_edit_in_their_order() {
    let insert_and_sort = r#"{"action":"insertCells","target":"Data!1:1"},
        {"action":"sortRows","target":"Data!A2:B3","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;
    check(
        insert_and_sort,
        r#"[["Data!B1"],["Data!B2"]]"#,
        r#"[["Data!B3"],["Data!B2"]]"#,
        r#"[["Data!B1"],["Data!B2"]]"#,
    );
}

#[test]
fn an_edit_that_moves_nothing_says_nothing_about_places() {
    let mut workbook = two_sheets();
    let places = Some(r#"[["Data!A1"]]"#);
    let delete_row_8 = r#"{"action":"deleteCells","target":"Data!8:8"}"#;
    let says = |workbook: &Workbook, result: &EditResult| {
        let json = workbook.result_to_json(result, places);
        json.contains(r#""places""#)
    };

    let typed = make(
        &mut workbook,
        r#"{"action":"enterText","target":"Data!A1","text":"5"}"#,
    );
    assert!(!says(&workbook, &typed));
    let undone = workbook.undo(&UndoOptions::default());
    assert!(!says(&workbook, &undone));
    let list = format!("[{delete_row_8}]");
    let checked = workbook.check(edits_from_json(&list).unwrap(), &EditOptions::default());
    assert!(!says(&workbook, &checked));
    let refused = format!(r#"[{delete_row_8},{{"action":"clearCells","target":"Nowhere!A1"}}]"#);
    let result = workbook.edit(edits_from_json(&refused).unwrap(), &EditOptions::default());
    assert_eq!(result.status, EditStatus::Refused);
    assert!(!says(&workbook, &result));

    let deleted = make(&mut workbook, delete_row_8);
    assert!(says(&workbook, &deleted));
    // The edit is made all the same.
    let json = workbook.result_to_json(&deleted, Some(r#"[["Data!?"]]"#));
    assert!(json.contains(r#""status":"changed""#), "{json}");
    assert!(
        json.contains(r#""placesError":"invalid-address at [0][0]""#),
        "{json}"
    );
}
