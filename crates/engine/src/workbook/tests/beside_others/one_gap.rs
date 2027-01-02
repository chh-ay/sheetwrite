//! Two people delete rows beside each other, and both take it back.

use super::*;

/// 1, 2, 4, 8 and 16 in B2:B6, and their sum in D8.
fn with_sum() -> Workbook {
    let mut workbook = empty();
    write(&mut workbook, "Data!B2:B6", "[[1],[2],[4],[8],[16]]");
    write(&mut workbook, "Data!D8", r#"[[{"formula":"=SUM(B2:B6)"}]]"#);
    workbook
}

fn numbers(workbook: &Workbook) -> Vec<f64> {
    let cells = (1..6).map(|row| workbook.store().get_cell(0, row, 1).num());
    cells.collect()
}

/// Deletes rows, and then takes that back as an undo does: the rows, their numbers and the
/// formula that had followed.
fn delete_and_undo_as_other(workbook: &mut Workbook, first: u32, count: u32) {
    let rows = Lines::new(Axis::Row, first, count).unwrap();
    let before: Vec<_> = (first..first + count)
        .map(|row| workbook.store().get_cell(0, row as usize, 1).num())
        .collect();
    assert_eq!(formula(workbook, 6, 3), "=SUM(B2:B5)");

    change_lines_as_other(workbook, LineShift::Remove(rows));
    let contents: Vec<_> = before
        .iter()
        .map(|&number| Content::Number(number))
        .collect();
    let sum = block(1, 1, &[Content::Formula("=SUM(B2:B5)")], None);
    let followed = CellChange::FollowedFormulas {
        sheet: SheetId::new("s1").unwrap(),
        cells: ScatteredCells::new(vec![at(6, 3)], sum).unwrap(),
    };
    let insert = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(LineShift::Insert(rows)),
    });
    let numbers = cells(
        (first as usize, 1),
        block(count as usize, 1, &contents, None),
    );
    workbook
        .make_confirmed(vec![insert, numbers, followed.into()])
        .unwrap();
}

/// The last row of a table is the one that comes back, and below the table it would be in no
/// sum.
#[test]
fn my_row_comes_back_into_its_table() {
    let table = |area: &str| {
        format!(
            r#"{{"id":"t1","name":"Sales","area":"{area}","columns":[{{"id":"c1","name":"Item"}},{{"id":"c2","name":"Count"}}]}}"#
        )
    };
    let mut workbook = empty();
    put_as_other(&mut workbook, "table", &table("A1:B4"));
    write(&mut workbook, "Data!B2:B4", "[[5],[10],[20]]");
    let total = r#"[[{"formula":"=SUM(Sales[Count])"}]]"#;
    write(&mut workbook, "Data!D1", total);
    let sum = |workbook: &Workbook| workbook.store().get_cell(0, 0, 3).num();
    assert_eq!(sum(&workbook), 35.0);

    let delete = r#"{"action":"deleteCells","target":"Data!3:3"}"#;
    make(&mut workbook, delete);
    let row_3 = Lines::new(Axis::Row, 2, 1).unwrap();
    change_lines_as_other(&mut workbook, LineShift::Remove(row_3));
    assert_eq!(sum(&workbook), 5.0);
    change_lines_as_other(&mut workbook, LineShift::Insert(row_3));
    write_as_other(&mut workbook, (2, 1), Content::Number(20.0));
    put_as_other(&mut workbook, "table", &table("A1:B3"));
    assert_eq!(sum(&workbook), 25.0);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(numbers(&workbook)[..3], [5.0, 10.0, 20.0]);
    assert_eq!(sum(&workbook), 35.0);
}

/// `mine` is a row, and `theirs` are the first of their rows and their count once mine is gone.
#[test]
fn my_row_comes_back_between_the_rows_that_were_around_it() {
    for (case, mine, (first, count)) in [
        ("the row below the first one", 2, (1, 1)),
        ("the row below one in the middle", 3, (2, 1)),
        ("the row below the last but one", 5, (4, 1)),
        ("the row above", 3, (1, 1)),
        ("the rows on both sides", 4, (1, 3)),
        ("a row further down", 2, (3, 1)),
    ] {
        let mut workbook = with_sum();
        let delete = format!(r#"{{"action":"deleteCells","target":"Data!{mine}:{mine}"}}"#);
        make(&mut workbook, &delete);
        delete_and_undo_as_other(&mut workbook, first, count);

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(undone.status, EditStatus::Changed, "{case}: {undone:?}");
        assert_eq!(numbers(&workbook), [1.0, 2.0, 4.0, 8.0, 16.0], "{case}");
        assert_eq!(formula(&workbook, 7, 3), "=SUM(B2:B6)", "{case}");
        assert!(undone.problems.is_empty(), "{case}: {:?}", undone.problems);
    }
}
