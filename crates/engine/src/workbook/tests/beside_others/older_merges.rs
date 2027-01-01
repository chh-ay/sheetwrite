//! Merges that were there before the edit, and that somebody has changed without touching them,
//! such as by pushing cells down.

use super::*;

/// Inserts two cells into the column, so a merge around them gets longer.
pub(super) fn push_down_as_other(workbook: &mut Workbook, row: u32, column: u32) {
    let pushed = LineShift::Insert(Lines::new(Axis::Row, row, 2).unwrap());
    let across = Lines::new(Axis::Column, column, 1).unwrap();
    let push = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Part(PartShift::new(pushed, across).unwrap()),
    });
    workbook.make_confirmed(vec![push]).unwrap();
}

fn merges(workbook: &Workbook) -> String {
    workbook.store().sheet_objects(0, "merge").unwrap()
}

fn with_merge(area: &str) -> Workbook {
    let mut workbook = empty();
    let rows = "[[1],[2],[3],[4],[5],[6],[7],[8]]";
    write(&mut workbook, "Data!A1:A8", rows);
    let merge = format!(r#"{{"id":"m9","area":"{area}"}}"#);
    put_as_other(&mut workbook, "merge", &merge);
    workbook
}

#[test]
fn a_merge_that_has_grown_is_not_torn_by_a_row_that_comes_back_into_it() {
    let to_the_end = r#"{"action":"moveCells","source":"Data!4:4","startCell":"Data!A9","destinationMode":"insert"}"#;
    for (edit, is_redo, their_rows, merge) in [
        (
            r#"{"action":"moveCells","source":"Data!8:8","startCell":"Data!A4","destinationMode":"insert"}"#,
            true,
            &[][..],
            "B2:B5",
        ),
        (to_the_end, false, &[], "B2:B5"),
        // Two cells are left, and apart they aren't a merge.
        (to_the_end, false, &[3, 1], "B2:B3"),
    ] {
        let mut workbook = with_merge("B2:B3");
        make(&mut workbook, edit);
        if is_redo {
            workbook.undo(&UndoOptions::default());
        }
        push_down_as_other(&mut workbook, 2, 1);
        for &row in their_rows {
            remove_row_as_other(&mut workbook, row);
        }
        assert!(merges(&workbook).contains(merge), "{}", merges(&workbook));

        let result = if is_redo {
            workbook.redo(&UndoOptions::default())
        } else {
            workbook.undo(&UndoOptions::default())
        };

        assert_eq!(result.status, EditStatus::Refused, "{edit}: {result:?}");
        // A redo names its own row, which it would have moved.
        let named = if is_redo { "8:8" } else { merge };
        assert_eq!(places_named(&result), [(format!("Data!{named}"), 1)]);
        assert!(merges(&workbook).contains(merge), "{edit}");
    }
}

#[test]
fn a_value_is_named_when_it_would_come_back_under_a_merge_that_has_grown() {
    for row in [4, 5] {
        let mut workbook = with_merge("A2:A3");
        let edit = format!(r#"{{"action":"deleteCells","target":"Data!{row}:{row}"}}"#);
        make(&mut workbook, &edit);
        push_down_as_other(&mut workbook, 2, 0);

        let undone = workbook.undo(&UndoOptions::default());

        assert!(merges(&workbook).contains("A2:A6"), "{undone:?}");
        assert_eq!(workbook.store().get_cell(0, row - 1, 0).num(), 0.0);
        assert_eq!(places_named(&undone), [(format!("Data!A{row}"), 1)]);
    }
}

/// It was hidden when I deleted its row, so nothing changes for anybody.
#[test]
fn a_value_that_a_merge_hid_already_comes_back_without_a_word() {
    for has_others in [false, true] {
        let mut workbook = with_merge("A2:A5");
        make(
            &mut workbook,
            r#"{"action":"deleteCells","target":"Data!4:4"}"#,
        );
        if has_others {
            insert_row_as_other(&mut workbook, 0);
        }

        let undone = workbook.undo(&UndoOptions::default());

        let row = 3 + usize::from(has_others);
        assert_eq!(codes(&undone), [], "{undone:?}");
        assert_eq!(workbook.store().get_cell(0, row, 0).num(), 4.0);
    }
}
