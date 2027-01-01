//! My deletion of row 3 breaks a formula. Somebody cuts it or writes over it, and I undo.

use super::*;

fn after_deleting_what_is_read(cell: &str, text: &str) -> Workbook {
    let mut workbook = two_sheets();
    write(&mut workbook, "Data!D2:D3", "[[5],[7]]");
    write(
        &mut workbook,
        cell,
        &format!(r#"[[{{"formula":"{text}"}}]]"#),
    );
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!3:3"}"#,
    );
    workbook
}

#[test]
fn a_formula_cut_together_with_a_cell_it_reads_still_reads_both() {
    let mut workbook = after_deleting_what_is_read("Data!C2", "=D3+D2");
    cut_as_other(&mut workbook, Area::new(at(1, 2), at(1, 3)), at(4, 0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(formula(&workbook, 5, 0), "=D3+B6", "{undone:?}");
    assert_eq!(number(&workbook, 0, 5, 0), 12.0);
}

#[test]
fn a_formula_cut_to_another_sheet_reads_my_row_on_the_first() {
    let mut workbook = after_deleting_what_is_read("Data!C2", "=D3");
    let cut = Cut::new(Area::new(at(1, 2), at(1, 2)), at(0, 0)).unwrap();
    let moved = Change::Move(MoveChange::CutToSheet {
        source: SheetId::new("s1").unwrap(),
        target: SheetId::new("s2").unwrap(),
        cut,
    });
    workbook.make_confirmed(vec![moved]).unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(number(&workbook, 1, 0, 0), 7.0, "{undone:?}");
}

/// It stands below my row, so it is one row further down again after the undo.
#[test]
fn what_somebody_has_written_over_a_broken_formula_stays() {
    let mut workbook = after_deleting_what_is_read("Data!A5", "=D3");
    write_as_other(&mut workbook, (3, 0), Content::Number(9.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(number(&workbook, 0, 4, 0), 9.0, "{undone:?}");
    assert_eq!(formula(&workbook, 4, 0), "");
}
