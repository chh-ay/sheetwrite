//! Somebody sorts rows while a column of them is deleted.

use super::*;
use crate::workbook::tests::undo::put_on_sheet;

/// In each of rows 2 to 4, A and D hold the row's letter, C its number, and B a formula that
/// reads C and that no other row has.
fn with_records() -> Workbook {
    let mut workbook = empty();
    write(
        &mut workbook,
        "Data!A2:D4",
        r#"[["x",{"formula":"=C2+100"},1,"x"],["y",{"formula":"=C3+200"},2,"y"],["z",{"formula":"=C4+300"},3,"z"]]"#,
    );
    workbook
}

fn records(workbook: &Workbook) -> [String; 3] {
    [1, 2, 3].map(|row| {
        let store = workbook.store();
        let text = |column| store.get_cell(0, row, column).string().unwrap_or_default();
        let number = |column| store.get_cell(0, row, column).num();
        format!("{} {} {} {}", text(0), number(1), number(2), text(3))
    })
}

/// Rows 2 to 4 of these columns, from the last one to the first.
fn turn_rows_as_other(workbook: &mut Workbook, last_column: usize) {
    let cells = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: Area::new(at(1, 0), at(3, last_column)),
    };
    let order = RowOrder::from_permutation(vec![2, 1, 0]).unwrap();
    let sort = MoveChange::Permute(RowSort::new(&cells, order).unwrap());
    workbook.make_confirmed(vec![Change::Move(sort)]).unwrap();
}

#[test]
fn a_column_comes_back_between_sorted_ones_beside_its_own_rows() {
    let mut workbook = with_records();
    let before = records(&workbook);
    assert_eq!(before, ["x 101 1 x", "y 202 2 y", "z 303 3 z"]);
    let delete = r#"{"action":"deleteCells","target":"Data!B:B"}"#;
    make(&mut workbook, delete);
    turn_rows_as_other(&mut workbook, 2);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(records(&workbook), ["z 303 3 z", "y 202 2 y", "x 101 1 x"]);
    assert_eq!(formula(&workbook, 1, 1), "=C2+300");
    assert!(undone.problems.is_empty(), "{:?}", undone.problems);

    // His undo of the sort takes the column along, too.
    turn_rows_as_other(&mut workbook, 3);
    assert_eq!(records(&workbook), before);
    workbook.redo(&UndoOptions::default());
    workbook.undo(&UndoOptions::default());
    assert_eq!(records(&workbook), before);
}

/// Nobody can tell whether a column right beside the sorted ones belongs to them.
#[test]
fn a_column_that_comes_back_right_beside_sorted_ones_is_named() {
    for (column, is_filled) in [("D", true), ("E", false)] {
        let mut workbook = with_records();
        make(
            &mut workbook,
            &format!(r#"{{"action":"deleteCells","target":"Data!{column}:{column}"}}"#),
        );
        turn_rows_as_other(&mut workbook, if is_filled { 2 } else { 3 });

        let undone = workbook.undo(&UndoOptions::default());

        let named = codes(&undone).contains(&ProblemCode::ChangedByOther);
        assert_eq!(named, is_filled, "{column}: {undone:?}");
        let last = if is_filled { "x" } else { "z" };
        assert!(records(&workbook)[0].ends_with(last), "{column}");
    }
}

/// The note comes back where it was, and its record is in another row now.
#[test]
fn a_note_that_comes_back_beside_another_row_is_named() {
    for (cell, is_sorted) in [("B2", true), ("B7", false)] {
        let mut workbook = with_records();
        put_on_sheet(
            &mut workbook,
            "s1",
            "note",
            &format!(r#"{{"id":"n1","cell":"{cell}","text":"mine"}}"#),
        );
        let delete = r#"{"action":"deleteCells","target":"Data!B:B"}"#;
        make(&mut workbook, delete);
        turn_rows_as_other(&mut workbook, 2);

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
        let notes = workbook.store().sheet_objects(0, "note").unwrap();
        assert!(notes.contains(cell), "{notes}");
        let named = codes(&undone).contains(&ProblemCode::ChangedByOther);
        assert_eq!(named, is_sorted, "{cell}: {undone:?}");
    }
}
