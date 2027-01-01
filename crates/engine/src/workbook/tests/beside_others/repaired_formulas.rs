//! My deletion of row 3 breaks a formula. Somebody moves it or writes over it, and I undo.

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

/// With my row back, its blank cell would have to be pushed up, too, so their push can't be told.
#[test]
fn a_formula_pushed_across_my_deleted_row_is_named_where_it_is() {
    for has_row_above in [false, true] {
        let mut workbook = after_deleting_what_is_read("Data!A5", "=D3");
        push_a1_away_as_other(&mut workbook);
        if has_row_above {
            insert_row_as_other(&mut workbook, 0);
        }

        let undone = workbook.undo(&UndoOptions::default());

        let broken: Vec<_> = (0..12)
            .filter(|&row| formula(&workbook, row, 0) == "=#REF!")
            .map(|row| (format!("Data!A{}", row + 1), 1))
            .collect();
        assert_eq!(broken.len(), 1, "{undone:?}");
        assert_eq!(places_named(&undone), broken, "{has_row_above}");
    }
}

/// An edit with a permission of the app stays out of the undo list, and my steps go past it.
#[test]
fn a_formula_that_the_app_cut_away_reads_my_row_again() {
    let mut workbook = after_deleting_what_is_read("Data!C2", "=D3");
    let options = EditOptions {
        permissions: from_json(r#"["app"]"#).unwrap(),
        ..EditOptions::default()
    };
    let cut = r#"[{"action":"moveCells","source":"Data!C2","startCell":"Data!A5"}]"#;
    let result = workbook.edit(edits_from_json(cut).unwrap(), &options);
    assert_eq!(result.status, EditStatus::Changed, "{result:?}");

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(formula(&workbook, 5, 0), "=D3", "{undone:?}");
    assert_eq!(undone.problems, []);
}

/// As their sort would have left it with my row still there: `=D3` moves along with its cell,
/// and `$D$3` stays.
#[test]
fn a_formula_that_somebody_sorted_away_reads_my_row_again() {
    for (text, after) in [("=D3", "=D6"), ("=$D$3", "=$D$3"), ("=D3+$D$3", "=D6+$D$3")] {
        let mut workbook = after_deleting_what_is_read("Data!A2", text);
        sort_as_other(&mut workbook, 0, &[0, 2, 3, 1]);

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(formula(&workbook, 4, 0), after, "{undone:?}");
        assert_eq!(undone.problems, []);
    }
}

#[test]
fn a_formula_does_not_come_back_over_what_somebody_has_pasted_there() {
    let mut workbook = after_deleting_what_is_read("Data!C2", "=D3");
    write(&mut workbook, "Data!A1", "[[5]]");
    cut_as_other(&mut workbook, Area::new(at(0, 0), at(0, 0)), at(1, 2));

    // My 5 in A1, and then the deletion.
    workbook.undo(&UndoOptions::default());
    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.problems, []);
    assert_eq!(formula(&workbook, 1, 2), "");
    assert_eq!(number(&workbook, 0, 1, 2), 5.0);
}

/// It stands below my row, so it is one row further down again after the undo.
#[test]
fn what_somebody_has_written_over_a_broken_formula_stays() {
    let one = r#"{"action":"deleteCells","target":"Data!3:3"}"#;
    let two = r#"{"action":"deleteCells","target":"Data!3:3"},
        {"action":"deleteCells","target":"Data!1:1"}"#;
    for (mine, row) in [(one, 3), (two, 2)] {
        let mut workbook = two_sheets();
        write(&mut workbook, "Data!A5", r#"[[{"formula":"=D3"}]]"#);
        make(&mut workbook, mine);
        write_as_other(&mut workbook, (row, 0), Content::Number(9.0));

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(number(&workbook, 0, 4, 0), 9.0, "{undone:?}");
        assert_eq!(formula(&workbook, 4, 0), "");
    }
}
