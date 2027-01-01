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
fn rows_that_somebody_has_deleted_are_missing_with_a_word_when_the_rest_goes_back() {
    let mut workbook = after_two_moves();
    assert_eq!(column_a(&workbook), [8., 1., 6., 7., 2., 3., 4., 5., 0.]);

    remove_row_as_other(&mut workbook, 2);
    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed);
    assert_eq!(column_a(&workbook), [1., 2., 3., 4., 5., 7., 8., 0., 0.]);
    assert_eq!(undone.problems.len(), 1, "{undone:?}");
}
