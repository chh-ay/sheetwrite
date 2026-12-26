//! An undo keeps what somebody else has made since, and says what it couldn't take back.

use sheetwrite_base::{Area, Cut};
use sheetwrite_document::{from_json, ObjectChanges, PassedEdit, StyleRuns};

use super::*;

const BOLD: &str = r#"{"font":{"bold":true}}"#;

fn put_as_other(workbook: &mut Workbook, object_type: &str, json: &str) {
    let change = format!(r#"[{{"type":"{object_type}","sheetId":"s1","put":{json}}}]"#);
    let objects: ObjectChanges = from_json(&change).unwrap();
    let change = Change::Document(DocumentChanges::from(objects));
    workbook.make_confirmed(vec![change]).unwrap();
}

fn remove_row_as_other(workbook: &mut Workbook, row: u32) {
    let lines = Lines::new(Axis::Row, row, 1).unwrap();
    let shift = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(LineShift::Remove(lines)),
    });
    workbook.make_confirmed(vec![shift]).unwrap();
}

fn set_style(workbook: &mut Workbook, target: &str, style: &str) {
    let edit = format!(r#"{{"action":"setCellStyle","target":"{target}","style":{style}}}"#);
    make(workbook, &edit);
}

/// Gives the cell the style that D8 has.
fn style_as_other(workbook: &mut Workbook, row: usize, column: usize) {
    let style = workbook.store().get_cell(0, 7, 3).style();
    let cell = Area::new(at(row, column), at(row, column));
    let change = CellChange::Styles {
        sheet: SheetId::new("s1").unwrap(),
        styles: StyleRuns::uniform(cell, style),
    };
    workbook.make_confirmed(vec![change.into()]).unwrap();
}

/// The first place of each problem, and how many places it has.
fn places_named(result: &EditResult) -> Vec<(String, u32)> {
    let problems = result.problems.iter();
    let named = problems.filter_map(|problem| {
        let first = problem.location.as_ref()?;
        Some((first.to_string(), problem.count))
    });
    named.collect()
}

fn formula(workbook: &Workbook, row: usize, column: usize) -> String {
    let store = workbook.store();
    store.formula_source(0, row, column).unwrap_or_default()
}

/// Without my row, a merge over two rows would have one cell, and there is no such merge.
#[test]
fn a_merge_over_my_row_holds_the_undo_unless_it_can_get_shorter() {
    for (area, after_undo, told) in [
        ("A1:A2", "A1:A2", &[ProblemCode::ChangedByOther][..]),
        ("A1:A3", "A1:A2", &[]),
    ] {
        let mut workbook = empty();
        make(
            &mut workbook,
            r#"{"action":"insertCells","target":"Data!2:2"}"#,
        );
        put_as_other(
            &mut workbook,
            "merge",
            &format!(r#"{{"id":"m9","area":"{area}"}}"#),
        );

        let undone = workbook.undo(&UndoOptions::default());

        let merges = workbook
            .store()
            .sheet_objects(0, "merge")
            .unwrap_or_default();
        assert!(
            merges.contains(&format!(r#""area":"{after_undo}""#)),
            "{merges}"
        );
        assert_eq!(codes(&undone), told, "{area}");
    }
}

#[test]
fn a_formula_comes_back_under_somebody_elses_format() {
    let mut workbook = empty();
    set_style(&mut workbook, "Data!D8", BOLD);
    write(&mut workbook, "Data!A1:B1", r#"[[{"formula":"=B1"},7]]"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!B:B"}"#,
    );
    let style = workbook.store().get_cell(0, 7, 2).style();
    let cell = Area::new(at(0, 0), at(0, 0));
    let change = CellChange::Styles {
        sheet: SheetId::new("s1").unwrap(),
        styles: StyleRuns::uniform(cell, style),
    };
    workbook.make_confirmed(vec![change.into()]).unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    let a1 = workbook.store().get_cell(0, 0, 0);
    assert_eq!(formula(&workbook, 0, 0), "=B1", "{undone:?}");
    assert_eq!((a1.num(), a1.style()), (7.0, style), "{undone:?}");
}

/// A1 reads B1. I type over A1, somebody cuts B1, and I take my typing back.
fn formula_after_their_cut(moved: MoveChange) -> (String, String) {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let handle = store.add_sheet(4, 8);
        store.set_sheet_name(handle, id, name);
    }
    let mut workbook = Workbook::new(store);
    write(&mut workbook, "Data!A1:B1", r#"[[{"formula":"=B1"},7]]"#);
    write(&mut workbook, "Data!A1", "[[9]]");
    workbook.make_confirmed(vec![Change::Move(moved)]).unwrap();

    workbook.undo(&UndoOptions::default());

    let [a1, ..] = shown(&workbook);
    (formula(&workbook, 0, 0), a1)
}

fn cut_b1_to_c1() -> Cut {
    Cut::new(Area::new(at(0, 1), at(0, 1)), at(0, 2)).unwrap()
}

#[test]
fn a_formula_comes_back_as_somebodys_cut_has_moved_it() {
    let moved = MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(cut_b1_to_c1()),
    };

    let after = formula_after_their_cut(moved);

    assert_eq!(after, ("=C1".to_owned(), "7".to_owned()));
}

#[test]
fn a_formula_follows_somebodys_cut_to_another_sheet() {
    let moved = MoveChange::CutToSheet {
        source: SheetId::new("s1").unwrap(),
        target: SheetId::new("s2").unwrap(),
        cut: cut_b1_to_c1(),
    };

    let after = formula_after_their_cut(moved);

    assert_eq!(after, ("=Other!C1".to_owned(), "7".to_owned()));
}

#[test]
fn a_cell_in_a_row_that_somebody_removed_is_told() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    write(&mut workbook, "Data!A1:A2", "[[3],[4]]");
    remove_row_as_other(&mut workbook, 1);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["1", "", "", ""]);
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther], "{undone:?}");
}

#[test]
fn every_cell_that_holds_my_row_is_named() {
    let mut workbook = empty();
    make(
        &mut workbook,
        r#"{"action":"insertCells","target":"Data!2:2"}"#,
    );
    write_as_other(&mut workbook, (1, 0), Content::Number(7.0));
    write_as_other(&mut workbook, (1, 2), Content::Number(8.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(places_named(&undone), [("Data!A2".to_owned(), 2)]);
}

#[test]
fn an_undo_that_changes_nothing_leaves_no_redo() {
    let mut workbook = empty();
    set_style(&mut workbook, "Data!D8", r#"{"font":{"italic":true}}"#);
    set_style(&mut workbook, "Data!A1", BOLD);
    set_style(&mut workbook, "Data!A1:A2", BOLD);
    style_as_other(&mut workbook, 1, 0);

    let undone = workbook.undo(&UndoOptions::default());

    assert!(!workbook.can_redo(), "{undone:?}");
}

/// Two sheets; B2 of the first one holds 1.
fn two_sheets() -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let handle = store.add_sheet(4, 8);
        store.set_sheet_name(handle, id, name);
    }
    let mut workbook = Workbook::new(store);
    set_style(&mut workbook, "Data!D8", BOLD);
    write_as_other(&mut workbook, (1, 1), Content::Number(1.0));
    workbook
}

/// My 999 in B2 isn't confirmed yet when their change is. The server puts theirs first, so both
/// screens make theirs and then what is left of mine.
fn with_999_waiting(theirs: impl Fn(&Workbook) -> Change) -> Workbook {
    let mut workbook = two_sheets();
    let mine = cells((1, 1), block(1, 1, &[Content::Number(999.0)], None));
    let accepted = theirs(&workbook);

    let waiting = {
        let formulas = workbook.store.object_formulas();
        PassedEdit::new(&[mine], vec![accepted.clone()], &formulas).unwrap()
    };

    assert!(!waiting.is_shortened);
    workbook.make_confirmed(vec![accepted]).unwrap();
    workbook.make_confirmed(waiting.left).unwrap();
    workbook
}

fn number(workbook: &Workbook, sheet: u32, row: usize, column: usize) -> f64 {
    workbook.store().get_cell(sheet, row, column).num()
}

#[test]
fn what_i_typed_wins_over_somebody_elses_earlier_value_and_format() {
    let theirs = |_: &Workbook| cells((1, 1), block(1, 1, &[Content::Number(5.0)], None));
    assert_eq!(number(&with_999_waiting(theirs), 0, 1, 1), 999.0);

    let bold = |workbook: &Workbook| {
        let style = workbook.store().get_cell(0, 7, 3).style();
        let styles = StyleRuns::uniform(Area::new(at(1, 1), at(1, 1)), style);
        let sheet = SheetId::new("s1").unwrap();
        CellChange::Styles { sheet, styles }.into()
    };
    let workbook = with_999_waiting(bold);
    let store = workbook.store();
    let b2 = store.get_cell(0, 1, 1);
    assert_eq!(
        (b2.num(), b2.style()),
        (999.0, store.get_cell(0, 7, 3).style())
    );
}

#[test]
fn what_i_typed_goes_along_with_the_cell_that_somebody_cuts() {
    let cut = Cut::new(Area::new(at(1, 1), at(1, 1)), at(1, 3)).unwrap();
    for (target, sheet) in [("s1", 0), ("s2", 1)] {
        let theirs = |_: &Workbook| {
            let [from, to] = ["s1", target].map(|id| SheetId::new(id).unwrap());
            MoveChange::cut_between(&from, &to, cut).into()
        };

        let workbook = with_999_waiting(theirs);

        assert_eq!(number(&workbook, sheet, 1, 3), 999.0, "{target}");
        assert_eq!(number(&workbook, 0, 1, 1), 0.0, "{target}");
    }
}

#[test]
fn my_value_goes_under_somebody_elses_format() {
    let mut workbook = two_sheets();
    write(&mut workbook, "Data!A1", "[[5]]");
    style_as_other(&mut workbook, 0, 0);
    let theirs = workbook.store().get_cell(0, 0, 0).style();

    let undone = workbook.undo(&UndoOptions::default());

    let a1 = workbook.store().get_cell(0, 0, 0);
    assert_eq!((a1.num(), a1.style()), (0.0, theirs));
    assert_eq!(codes(&undone), []);
}

#[test]
fn cells_that_somebody_has_cut_are_named_where_they_are_now() {
    let mut workbook = two_sheets();
    write(&mut workbook, "Data!A1:B1", "[[5,6]]");
    let cut = Cut::new(Area::new(at(0, 0), at(0, 1)), at(1, 2)).unwrap();
    let [source, target] = ["s1", "s2"].map(|id| SheetId::new(id).unwrap());
    let moved = MoveChange::cut_between(&source, &target, cut);
    workbook.make_confirmed(vec![moved.into()]).unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    let named = ["Other!C2:D2", "Data!A1:B1"].map(|place| (place.to_owned(), 1));
    assert_eq!(places_named(&undone), named);
    assert_eq!(number(&workbook, 1, 1, 2), 5.0);
}

#[test]
fn a_formula_whose_cell_somebody_pasted_over_comes_back_as_an_error() {
    let cut = Cut::new(Area::new(at(0, 3), at(0, 3)), at(0, 1)).unwrap();
    let moved = MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(cut),
    };

    let (text, _) = formula_after_their_cut(moved);

    assert_eq!(text, "=#REF!");
}

#[test]
fn a_rule_does_not_grow_over_cells_that_only_come_back() {
    for (deleted, rule_area) in [
        (
            r#"{"action":"deleteCells","target":"Data!B2:C4","shift":"left"}"#,
            "A2",
        ),
        (r#"{"action":"deleteCells","target":"Data!3:3"}"#, "A2"),
        (r#"{"action":"deleteCells","target":"Data!C:C"}"#, "B1:B2"),
    ] {
        let mut workbook = two_sheets();
        write(&mut workbook, "Data!A1:D2", "[[1,2,3,4],[5,6,7,8]]");
        make(&mut workbook, deleted);
        let rule = format!(
            r#"{{"id":"r9","areas":["{rule_area}"],"priority":1,"condition":{{"formula":"=TRUE"}}}}"#
        );
        put_as_other(&mut workbook, "conditionalFormat", &rule);
        let before = workbook.store().sheet_objects(0, "conditionalFormat");

        let undone = workbook.undo(&UndoOptions::default());

        let after = workbook.store().sheet_objects(0, "conditionalFormat");
        assert_eq!(after, before, "{deleted}");
        assert_eq!(codes(&undone), [], "{deleted}");
    }
}

/// Without my sort, their cut is in no single place, so nobody can tell what the formula reads.
#[test]
fn a_formula_stays_out_when_my_sort_tears_the_cut_that_it_reads() {
    let mut workbook = two_sheets();
    write(
        &mut workbook,
        "Data!A1:D1",
        r#"[[1,1,1,{"formula":"=A1"}]]"#,
    );
    write(&mut workbook, "Data!A2:A3", "[[2],[3]]");
    write(&mut workbook, "Data!D1", "[[9]]");
    make(
        &mut workbook,
        r#"{"action":"sortRows","target":"Data!A1:A3","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
    );
    let cut = Cut::new(Area::new(at(2, 0), at(2, 0)), at(5, 1)).unwrap();
    let moved = MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(cut),
    };
    workbook.make_confirmed(vec![moved.into()]).unwrap();
    workbook.undo(&UndoOptions::default());

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(number(&workbook, 0, 0, 3), 9.0);
    assert_eq!(places_named(&undone), [("Data!D1".to_owned(), 1)]);
}

/// Without it, the rule would lose a part that they gave it after my edit.
#[test]
fn an_area_of_a_rule_that_lies_in_my_row_holds_the_undo() {
    for (areas, told) in [
        (r#""A2:C2","G7""#, &[ProblemCode::ChangedByOther][..]),
        (r#""A2:C2","G6:G7""#, &[]),
    ] {
        let mut workbook = two_sheets();
        make(
            &mut workbook,
            r#"{"action":"insertCells","target":"Data!7:7"}"#,
        );
        let rule = format!(
            r#"{{"id":"r9","areas":[{areas}],"priority":1,"condition":{{"formula":"=TRUE"}}}}"#
        );
        put_as_other(&mut workbook, "conditionalFormat", &rule);

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(codes(&undone), told, "{areas}");
    }
}

#[test]
fn a_link_beside_my_cut_does_not_hold_its_undo() {
    let mut workbook = two_sheets();
    write(&mut workbook, "Data!A1", "[[5]]");
    make(
        &mut workbook,
        r#"{"action":"moveCells","source":"Data!A1:A2","startCell":"Data!G5"}"#,
    );
    let link = r#"{"id":"l9","areas":["A3:B4","C3:D4"],"target":{"web":"https://example.com"}}"#;
    put_as_other(&mut workbook, "link", link);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), []);
    assert_eq!(number(&workbook, 0, 0, 0), 5.0);
}
