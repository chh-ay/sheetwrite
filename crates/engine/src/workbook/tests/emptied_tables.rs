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

/// These compute another area from the table's. The formulas are there before the table loses
/// its rows, and nothing calculates them but the edits.
#[test]
fn areas_computed_from_a_table_follow_when_it_is_emptied_and_filled_again() {
    let over_table = [
        ("SUMIF(Sales[Item],\">0\",Sales[Count])", 0.0, 10.0),
        ("SUMIF(Sales,1,Sales)", 0.0, 1.0),
        (
            "IFERROR(AVERAGEIF(Sales[Item],\">0\",Sales[Count]),-1)",
            -1.0,
            10.0,
        ),
        ("IFERROR(LOOKUP(2,Sales[Item],Sales[Count]),-1)", -1.0, 10.0),
    ];
    for has_totals in [false, true] {
        let mut workbook = filled();
        write(&mut workbook, "Data!H20:H22", "[[1],[1],[1]]");
        write(&mut workbook, "Data!H24:J24", "[[1,1,1]]");
        if has_totals {
            make(
                &mut workbook,
                r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
            );
        }
        let own = if has_totals {
            // No row is left between the header and the totals.
            vec![
                ("IFERROR(SUM(Sales[Count] A1:C9),-1)", -1.0, 10.0),
                ("IFERROR(SUMIF(H24:J24,1,Sales[Count]),-1)", -1.0, 10.0),
                ("IFERROR(LOOKUP(1,H24:J24,Sales[Count]),-1)", -1.0, 0.0),
            ]
        } else {
            // A stranger's values stand right below the header then. Only the sums over more
            // cells than the table has read on into them.
            write(&mut workbook, "Data!B4:C4", "[[7,100]]");
            vec![
                ("SUM(Sales[Count] A1:C9)", 0.0, 10.0),
                ("SUM(A1:C9 Sales[Count])", 0.0, 10.0),
                ("SUMIF(H20:H22,1,Sales[Count])", 7.0, 17.0),
                ("SUMIF(H24:J24,1,Sales[Count])", 107.0, 10.0),
            ]
        };
        let cases: Vec<_> = over_table.into_iter().chain(own).collect();
        for (column, (formula, ..)) in (3..).zip(&cases) {
            let target = format!("Data!{}1", char::from(b'A' + column));
            let text = format!("={formula}").replace('"', "\\\"");
            write(
                &mut workbook,
                &target,
                &format!(r#"{{"formula":"{text}"}}"#),
            );
        }
        let shown = |workbook: &Workbook| -> Vec<f64> {
            (3..)
                .zip(&cases)
                .map(|(column, _)| workbook.store().get_cell(0, 0, column).num())
                .collect()
        };

        rows_by_other(
            &mut workbook,
            LineShift::Remove(Lines::new(Axis::Row, 1, 2).unwrap()),
        );
        let emptied: Vec<_> = cases.iter().map(|case| case.1).collect();
        assert_eq!(shown(&workbook), emptied, "totals: {has_totals}");

        make(
            &mut workbook,
            r#"{"action":"insertCells","target":"Data!2:2"}"#,
        );
        write(&mut workbook, "Data!A2:B2", "[[1,10]]");
        let filled: Vec<_> = cases.iter().map(|case| case.2).collect();
        assert_eq!(shown(&workbook), filled, "totals: {has_totals}");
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
