//! A table that has lost its rows, because several people each deleted some of them.

use super::*;
use crate::store::edits::whole_store::whole_store;

const DELETE_ROW_2: &str = r#"{"action":"deleteCells","target":"Data!2:2"}"#;

fn rows_by_other(workbook: &mut Workbook, edit: LineShift) {
    let change = MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(edit),
    };
    workbook.make_confirmed(vec![change.into()]).unwrap();
}

fn row_2() -> Lines {
    Lines::new(Axis::Row, 1, 1).unwrap()
}

/// "Item" and "Count", with the rows 1, 10 and 2, 20.
fn filled() -> Workbook {
    let mut workbook = with_table();
    write(
        &mut workbook,
        "Data!A1:B3",
        r#"[["Item","Count"],[1,10],[2,20]]"#,
    );
    workbook
}

fn area_of_table(workbook: &Workbook) -> String {
    let tables = workbook.store().sheet_objects(0, "table").unwrap();
    let (_, after) = tables.split_once(r#""area":""#).unwrap();
    after.split('"').next().unwrap().to_owned()
}

/// I delete the first row and somebody else the second, and I take mine back.
#[test]
fn my_row_comes_back_into_a_table_that_somebody_else_emptied() {
    let mut workbook = filled();
    make(&mut workbook, DELETE_ROW_2);
    rows_by_other(&mut workbook, LineShift::Remove(row_2()));
    assert_eq!(area_of_table(&workbook), "A1:B1");

    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(undone.problems, []);
    assert_eq!(area_of_table(&workbook), "A1:B2");
    let counts = [1, 2].map(|row| workbook.store().get_cell(0, row, 1).num());
    assert_eq!(counts, [10.0, 0.0]);
}

/// Cells that come in below only a part of the table don't belong to it.
#[test]
fn rows_right_below_a_lone_header_are_its_tables_again() {
    for (target, shift, area) in [
        ("Data!2:3", "", "A1:B3"),
        ("Data!A2:B2", r#","shift":"down""#, "A1:B2"),
        ("Data!A2", r#","shift":"down""#, "A1:B1"),
        ("Data!3:3", "", "A1:B1"),
        ("Data!1:1", "", "A2:B2"),
    ] {
        let mut workbook = filled();
        rows_by_other(
            &mut workbook,
            LineShift::Remove(Lines::new(Axis::Row, 1, 2).unwrap()),
        );
        let before = whole_store(workbook.store());

        let insert = format!(r#"{{"action":"insertCells","target":"{target}"{shift}}}"#);
        make(&mut workbook, &insert);
        assert_eq!(area_of_table(&workbook), area, "{insert}");

        workbook.undo(&UndoOptions::default());
        assert_eq!(area_of_table(&workbook), "A1:B1", "{insert}");
        // The first line counts the edits.
        assert_eq!(whole_store(workbook.store())[1..], before[1..], "{insert}");
    }
}

/// A row goes in above the totals, and the next step is refused, so the row is taken away
/// again, which a person may not do.
#[test]
fn a_refused_or_only_checked_row_leaves_an_emptied_table_as_it_was() {
    let mut workbook = filled();
    make(
        &mut workbook,
        r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
    );
    rows_by_other(
        &mut workbook,
        LineShift::Remove(Lines::new(Axis::Row, 1, 2).unwrap()),
    );
    assert_eq!(area_of_table(&workbook), "A1:B2");
    let before = whole_store(workbook.store());

    let insert = r#"{"action":"insertCells","target":"Data!2:2"}"#;
    let options = EditOptions::default();
    let only_checked = edits_from_json(&format!("[{insert}]")).unwrap();
    let checked = workbook.check(only_checked, &options);
    assert_eq!(checked.problems, []);
    assert_eq!(whole_store(workbook.store()), before);

    let torn = r#"{"action":"insertCells","target":"Data!A2","shift":"down"}"#;
    let edits = edits_from_json(&format!("[{insert},{torn}]")).unwrap();
    let refused = workbook.edit(edits, &options);
    assert_eq!(refused.status, EditStatus::Refused, "{refused:?}");
    assert!(!codes(&refused).contains(&ProblemCode::InternalFault));
    assert_eq!(whole_store(workbook.store()), before);
}
