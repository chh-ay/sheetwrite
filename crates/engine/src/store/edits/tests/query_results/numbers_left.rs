//! Which numbers the next columns get after an edit that left none of its columns behind.

use super::*;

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
            let checked = open(&mut store, &NewIds::new(Opening::new(1)), |workbook| {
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

/// Nobody else changes the table here, so only its number tells the next column from the one
/// that was undone.
#[test]
fn the_number_of_an_undone_column_is_not_given_again() {
    let columns = r#"[{"action":"insertCells","target":"Data!C:C"}]"#.to_owned();
    let cells = r#"[{"action":"insertCells","target":"Data!C2:C4","shift":"right"}]"#.to_owned();
    for add in [resize("B2:E4"), columns, cells] {
        let mut store = store_with_result();
        let (_, added) = apply(&mut store, &add);
        assert!(column_numbers(&store).contains(&5), "{add}");

        store.make_undo(&added.unwrap().changes.undo).unwrap();
        assert_eq!(column_numbers(&store), [2, 3, 4], "{add}");

        made(&mut store, &resize("B2:E4"));
        assert_eq!(column_numbers(&store), [2, 3, 4, 6], "{add}");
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
