//! A step that moves rows is made whole or not at all.

use super::redo::whole_sheet;
use super::*;

/// Rows 6 and 7 go before row 2, and then row 8 before row 1.
const TWO_MOVES: &str = r#"{"action":"moveCells","source":"Data!6:7","startCell":"Data!A2","destinationMode":"insert"},
    {"action":"moveCells","source":"Data!8:8","startCell":"Data!A1","destinationMode":"insert"}"#;

fn after_two_moves() -> Workbook {
    let mut workbook = empty();
    let rows = "[[1],[2],[3],[4],[5],[6],[7],[8]]";
    write(&mut workbook, "Data!A1:A8", rows);
    make(&mut workbook, TWO_MOVES);
    workbook
}

fn column_a(workbook: &Workbook) -> Vec<f64> {
    let cells = (0..9).map(|row| workbook.store().get_cell(0, row, 0).num());
    cells.collect()
}

#[test]
fn a_step_is_not_made_in_half_when_somebody_has_parted_rows_that_it_moves() {
    for (is_redo, row, first_place) in [(false, 3, "Data!1:1"), (true, 6, "Data!6:6")] {
        let mut workbook = after_two_moves();
        if is_redo {
            workbook.undo(&UndoOptions::default());
        }
        insert_row_as_other(&mut workbook, row);
        let before = whole_sheet(&workbook);

        let result = if is_redo {
            workbook.redo(&UndoOptions::default())
        } else {
            workbook.undo(&UndoOptions::default())
        };

        assert_eq!(whole_sheet(&workbook), before, "redo: {is_redo}");
        assert_eq!(codes(&result), [ProblemCode::ChangedByOther]);
        assert_eq!(places_named(&result), [(first_place.to_owned(), 3)]);
    }
}

#[test]
fn an_object_that_somebody_has_moved_stays_there_when_i_take_my_deletion_back() {
    let table = r#"{"id":"o9","name":"Theirs","area":"A2:C3","columns":[
        {"id":"a","name":"a"},{"id":"b","name":"b"},{"id":"c","name":"c"}]}"#;
    let rule = r#"{"id":"o9","areas":["A2:C3"],"priority":1,"condition":{"formula":"=TRUE"}}"#;
    for (kind, json, deleted, to, area) in [
        ("table", table, "A:A", at(5, 0), r#""B6:C7""#),
        (
            "conditionalFormat",
            rule,
            "B:B",
            at(0, 0),
            r#""A1:A2","C1:C2""#,
        ),
    ] {
        let mut workbook = empty();
        put_as_other(&mut workbook, kind, json);
        make(
            &mut workbook,
            &format!(r#"{{"action":"deleteCells","target":"Data!{deleted}"}}"#),
        );
        cut_as_other(&mut workbook, Area::new(at(1, 0), at(2, 1)), to);

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(undone.status, EditStatus::Changed, "{kind}");
        let after = workbook.store().sheet_objects(0, kind).unwrap();
        assert!(after.contains(area), "{after}");
        assert!(!undone.problems.is_empty(), "{kind}");
    }
}

#[test]
fn a_rule_that_i_have_pasted_over_comes_back_beside_an_edit_of_others() {
    let mut workbook = empty();
    let rule = r#"{"id":"c1","areas":["B2:B4"],"priority":1,"condition":{"formula":"=TRUE"}}"#;
    put_as_other(&mut workbook, "conditionalFormat", rule);
    make(
        &mut workbook,
        r#"{"action":"moveCells","source":"Data!D1:D2","startCell":"Data!B2"}"#,
    );
    write_as_other(&mut workbook, (7, 0), Content::Number(1.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.problems, []);
    let rules = workbook.store().sheet_objects(0, "conditionalFormat");
    assert!(
        rules.as_ref().is_some_and(|own| own.contains("B2:B4")),
        "{rules:?}"
    );
}

/// An edit that changes one of two equal rules makes one of them.
#[test]
fn an_undo_keeps_a_rule_that_equals_one_it_brings_back() {
    let rule = |id: &str, area: &str| {
        format!(
            r#"{{"id":"{id}","areas":["{area}"],"priority":1,"condition":{{"formula":"=TRUE"}}}}"#
        )
    };
    for (mine, theirs) in [
        (r#"{"action":"deleteCells","target":"Data!C:C"}"#, "D6:E7"),
        (r#"{"action":"deleteCells","target":"Data!2:2"}"#, "C7:D8"),
    ] {
        let mut workbook = empty();
        put_as_other(&mut workbook, "conditionalFormat", &rule("o1", "B1:C3"));
        make(&mut workbook, mine);
        put_as_other(&mut workbook, "conditionalFormat", &rule("o2", "C6:D7"));

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
        let rules = workbook.store().sheet_objects(0, "conditionalFormat");
        let rules = rules.unwrap();
        assert!(rules.contains("B1:C3") && rules.contains(theirs), "{rules}");
    }
}

#[test]
fn cells_that_somebody_has_cut_and_then_deleted_are_missing_with_a_word() {
    let mut workbook = empty();
    write(&mut workbook, "Data!C4", "[[1,2]]");
    make(
        &mut workbook,
        r#"{"action":"clearCells","target":"Data!C4:D4"}"#,
    );
    cut_as_other(&mut workbook, Area::new(at(3, 2), at(3, 3)), at(1, 0));
    remove_row_as_other(&mut workbook, 1);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther], "{undone:?}");
}

#[test]
fn rows_that_somebody_has_deleted_are_missing_with_a_word_when_the_rest_goes_back() {
    let mut workbook = after_two_moves();
    assert_eq!(column_a(&workbook), [8., 1., 6., 7., 2., 3., 4., 5., 0.]);

    remove_row_as_other(&mut workbook, 2);
    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed);
    assert_eq!(column_a(&workbook), [1., 2., 3., 4., 5., 7., 8., 0., 0.]);
    assert_eq!(undone.problems.len(), 1, "{undone:?}");
}
