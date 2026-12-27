//! An undo keeps what somebody else has made since, and says what it couldn't take back.

use sheetwrite_base::{Area, CellPos, Cut, PartShift};
use sheetwrite_document::{
    from_json, ObjectChanges, PassedEdit, RowOrder, RowSort, SheetArea, StyleRuns,
};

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

fn cut_as_other(workbook: &mut Workbook, source: Area, target: CellPos) {
    let cut = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(Cut::new(source, target).unwrap()),
    });
    workbook.make_confirmed(vec![cut]).unwrap();
}

/// Column A from this row on.
fn sort_as_other(workbook: &mut Workbook, first: usize, order: &[u32]) {
    let cells = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: Area::new(at(first, 0), at(first + order.len() - 1, 0)),
    };
    let order = RowOrder::from_permutation(order.to_vec()).unwrap();
    let sort = MoveChange::Permute(RowSort::new(&cells, order).unwrap());
    workbook.make_confirmed(vec![Change::Move(sort)]).unwrap();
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

/// It isn't saved yet, so it stays where I typed it, whatever they do with the cell.
#[test]
fn what_i_typed_stays_beside_somebody_elses_cut_or_deletion() {
    let first = SheetId::new("s1").unwrap();
    let cut = Cut::new(Area::new(at(1, 1), at(1, 1)), at(1, 3)).unwrap();
    let second_row = Lines::new(Axis::Row, 1, 1).unwrap();
    let deleted = PartShift::new(
        LineShift::Remove(second_row),
        Lines::new(Axis::Column, 1, 1).unwrap(),
    );
    let moves = [
        MoveChange::cut_between(&first, &first, cut),
        MoveChange::cut_between(&first, &SheetId::new("s2").unwrap(), cut),
        MoveChange::Shift {
            sheet: first.clone(),
            shift: Shift::Part(deleted.unwrap()),
        },
    ];
    for theirs in moves {
        let workbook = with_999_waiting(|_| theirs.clone().into());

        assert_eq!(number(&workbook, 0, 1, 1), 999.0, "{theirs:?}");
    }
}

/// They put the cell of one onto the cell of the other.
#[test]
fn two_values_that_i_typed_both_stay_beside_somebody_elses_cut() {
    let mut workbook = two_sheets();
    let sheet = SheetId::new("s1").unwrap();
    let cut = Cut::new(Area::new(at(0, 0), at(0, 0)), at(0, 1)).unwrap();
    let theirs: Change = MoveChange::cut_between(&sheet, &sheet, cut).into();
    let mut earlier = vec![theirs.clone()];
    workbook.make_confirmed(vec![theirs]).unwrap();

    for (column, typed) in [(0, 1.0), (1, 2.0)] {
        let mine = cells((0, column), block(1, 1, &[Content::Number(typed)], None));
        let formulas = workbook.store.object_formulas();
        let waiting = PassedEdit::new(&[mine], earlier, &formulas).unwrap();
        workbook.make_confirmed(waiting.left).unwrap();
        earlier = waiting.earlier;
    }

    assert_eq!(shown(&workbook)[..2], ["1", "2"]);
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

fn push_a1_away_as_other(workbook: &mut Workbook) {
    let first = |axis| Lines::new(axis, 0, 1).unwrap();
    let pushed = PartShift::new(LineShift::Remove(first(Axis::Row)), first(Axis::Column));
    let theirs = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Part(pushed.unwrap()),
    });
    workbook.make_confirmed(vec![theirs]).unwrap();
}

/// B2 is in the row that comes back, and its formula reads a cell that somebody pushes up. Where
/// that cell is without my row can't be told.
#[test]
fn a_formula_in_a_row_that_comes_back_never_reads_another_cell() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A3", "[[7]]");
    write(&mut workbook, "Data!B2", r#"[[{"formula":"=A3"}]]"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    push_a1_away_as_other(&mut workbook);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(formula(&workbook, 1, 1), "", "{undone:?}");
    assert_eq!(places_named(&undone), [("Data!B2".to_owned(), 1)]);
}

/// Only the formula is wrong there, not how the cell looks.
#[test]
fn a_formula_that_stays_out_leaves_its_format() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A3", "[[7]]");
    write(&mut workbook, "Data!B2", r#"[[{"formula":"=A3"}]]"#);
    set_style(&mut workbook, "Data!B2", r#"{"font":{"bold":true}}"#);
    let bold = workbook.store().cell_style_id(0, 1, 1);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    push_a1_away_as_other(&mut workbook);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(formula(&workbook, 1, 1), "", "{undone:?}");
    assert_eq!(workbook.store().cell_style_id(0, 1, 1), bold, "{undone:?}");
}

/// D3 comes back, so the formula that read it has to read it again, wherever it is now.
#[test]
fn a_formula_that_somebody_pushed_aside_reads_my_row_again() {
    let mut workbook = empty();
    write(&mut workbook, "Data!D3", "[[7]]");
    write(&mut workbook, "Data!C2", r#"[[{"formula":"=D3"}]]"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!3:3"}"#,
    );
    let first = Lines::new(Axis::Column, 0, 1).unwrap();
    let rows = Lines::new(Axis::Row, 1, 2).unwrap();
    let pushed = PartShift::new(LineShift::Remove(first), rows);
    let theirs = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Part(pushed.unwrap()),
    });
    workbook.make_confirmed(vec![theirs]).unwrap();
    assert_eq!(formula(&workbook, 1, 1), "=#REF!");

    let undone = workbook.undo(&UndoOptions::default());

    assert!(
        formula(&workbook, 1, 1) == "=D3" || places_named(&undone) == [("Data!B2".to_owned(), 1)],
        "{} {undone:?}",
        formula(&workbook, 1, 1)
    );
}

#[test]
fn a_formula_that_somebody_cut_away_is_named_where_it_is() {
    let mut workbook = empty();
    write(&mut workbook, "Data!D3", "[[7]]");
    write(&mut workbook, "Data!C2", r#"[[{"formula":"=D3"}]]"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!3:3"}"#,
    );
    cut_as_other(&mut workbook, Area::new(at(1, 2), at(1, 2)), at(4, 0));
    assert_eq!(formula(&workbook, 4, 0), "=#REF!");

    let top = Lines::new(Axis::Row, 0, 1).unwrap();
    let row = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(LineShift::Insert(top)),
    });
    workbook.make_confirmed(vec![row]).unwrap();

    // Their new row and my old one push it down to row 7.
    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(formula(&workbook, 6, 0), "=#REF!");
    assert_eq!(places_named(&undone), [("Data!A7".to_owned(), 1)]);
}

/// The row comes back inside their table, where no merge can be.
#[test]
fn a_merge_that_does_not_come_back_with_my_row_is_named() {
    let mut workbook = empty();
    put_as_other(&mut workbook, "merge", r#"{"id":"m9","area":"B2:C2"}"#);
    write(&mut workbook, "Data!A2", "[[7]]");
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    let table = r#"{"id":"o9","name":"Theirs","area":"B1:C4",
        "columns":[{"id":"b","name":"b"},{"id":"c","name":"c"}]}"#;
    put_as_other(&mut workbook, "table", table);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(number(&workbook, 0, 1, 0), 7.0, "{undone:?}");
    assert_eq!(places_named(&undone), [("Data!B2:C2".to_owned(), 1)]);
}

#[test]
fn a_merge_that_goes_back_to_its_sheet_is_not_missed() {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(6, 8);
        store.set_sheet_name(sheet, id, name);
    }
    let mut workbook = Workbook::new(store);
    write(&mut workbook, "Data!A1", "[[7]]");
    put_as_other(&mut workbook, "merge", r#"{"id":"m9","area":"A1:B1"}"#);
    make(
        &mut workbook,
        r#"{"action":"moveCells","source":"Data!A1:B1","startCell":"Other!A1"}"#,
    );
    let json = r#"[{"type":"merge","sheetId":"s2","put":{"id":"o9","area":"D5:E5"}}]"#;
    let merge: ObjectChanges = from_json(json).unwrap();
    let theirs = Change::Document(DocumentChanges::from(merge));
    workbook.make_confirmed(vec![theirs]).unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    let merges = workbook.store().sheet_objects(0, "merge").unwrap();
    assert!(merges.contains("A1:B1"), "{merges}");
}

/// Both formulas of B3 read row 2, so without it they are the same.
#[test]
fn an_undo_that_makes_no_difference_any_more_says_so() {
    let mut workbook = empty();
    write(&mut workbook, "Data!B3", r#"[[{"formula":"=C2"}]]"#);
    write(&mut workbook, "Data!B3", r#"[[{"formula":"=A2"}]]"#);
    remove_row_as_other(&mut workbook, 1);
    assert_eq!(formula(&workbook, 1, 1), "=#REF!");

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Unchanged, "{undone:?}");
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert!(!workbook.can_redo());
}

#[test]
fn an_undo_that_takes_back_only_a_format_can_be_done_again() {
    let mut workbook = empty();
    set_style(&mut workbook, "Data!D8", r#"{"font":{"italic":true}}"#);
    set_style(&mut workbook, "Data!A1:B1", BOLD);
    style_as_other(&mut workbook, 0, 1);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(workbook.store().cell_style_id(0, 0, 0), 0);
    assert!(workbook.can_redo());
}

/// My cut goes over a merge, which is there again after the undo. The redo removes it as the
/// cut did.
#[test]
fn a_redo_of_a_cut_over_an_older_merge_is_not_held_by_a_new_table() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B1", "[[1,2]]");
    put_as_other(&mut workbook, "merge", r#"{"id":"m9","area":"C1:D1"}"#);
    let cut = r#"{"action":"moveCells","source":"Data!A1:B1","startCell":"Data!C1"}"#;
    make(&mut workbook, cut);
    workbook.undo(&UndoOptions::default());
    let table = r#"{"id":"o9","name":"Theirs","area":"A5:B7",
        "columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;
    put_as_other(&mut workbook, "table", table);

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
    assert_eq!(redone.problems, []);
}

/// Their merge gets narrower, and nothing of mine stays in it.
#[test]
fn a_redo_that_deletes_a_part_of_somebodys_merge_names_nothing() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:D1", "[[1,2,3,4]]");
    let delete = r#"{"action":"deleteCells","target":"Data!B:C"}"#;
    make(&mut workbook, delete);
    workbook.undo(&UndoOptions::default());
    put_as_other(&mut workbook, "merge", r#"{"id":"o9","area":"A6:B7"}"#);

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
    assert_eq!(redone.problems, []);
    let merges = workbook.store().sheet_objects(0, "merge").unwrap();
    assert!(merges.contains("A6:A7"), "{merges}");
}

/// My deletion breaks C2. Their cut takes it along together with a cell of my new row, so without
/// that row nobody can tell what they cut.
#[test]
fn a_broken_formula_in_a_cut_that_cannot_be_traced_is_named() {
    let mut workbook = empty();
    write(&mut workbook, "Data!C2", r#"[[{"formula":"=D6"}]]"#);
    write(&mut workbook, "Data!D6", "[[7]]");
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!6:6"}"#,
    );
    make(
        &mut workbook,
        r#"{"action":"insertCells","target":"Data!3:3"}"#,
    );
    cut_as_other(&mut workbook, Area::new(at(1, 2), at(2, 2)), at(4, 0));

    workbook.undo(&UndoOptions::default());
    let undone = workbook.undo(&UndoOptions::default());

    let broken: Vec<_> = (0..10)
        .filter(|&row| formula(&workbook, row, 0) == "=#REF!")
        .collect();
    assert_eq!(broken, [4], "{undone:?}");
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
}

/// A1 gets 3 and then 1 again, which is what it had.
#[test]
fn a_cell_written_twice_counts_as_it_ends() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", "[[1,2]]");
    let twice = r#"[{"action":"writeCells","target":"Data!A1:B1","values":[[3,4]]},
        {"action":"writeCells","target":"Data!A1","values":[[1]]}]"#;
    let made = workbook.edit(edits_from_json(twice).unwrap(), &EditOptions::default());
    assert_eq!(codes(&made), []);
    write_as_other(&mut workbook, (0, 1), Content::Number(5.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Unchanged, "{undone:?}");
    assert!(!workbook.can_redo());
}

/// C5 also reads A3. Where that cell is after their push can't be told.
#[test]
fn a_formula_that_stays_broken_after_an_undo_is_named() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A2", "[[7],[8]]");
    write(&mut workbook, "Data!C5", r#"[[{"formula":"=A2+A3"}]]"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    push_a1_away_as_other(&mut workbook);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(formula(&workbook, 4, 2), "=#REF!+A1", "{undone:?}");
    assert_eq!(places_named(&undone), [("Data!C5".to_owned(), 1)]);
}

/// My cells come back below all of the rule's, but a move lists its areas in another order.
#[test]
fn a_rule_of_two_areas_beside_my_cells_does_not_hold_the_undo() {
    let mut workbook = empty();
    write(&mut workbook, "Data!C7", "[[1,2]]");
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!C7:D7","shift":"up"}"#,
    );
    let rule = r#"{"id":"o9","areas":["B4:B6","B2:C3"],"priority":1,
        "condition":{"formula":"=TRUE"}}"#;
    put_as_other(&mut workbook, "conditionalFormat", rule);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(undone.problems, []);
}

type Theirs = fn(&mut Workbook);

/// I write 20 and 30 over the 2 and 3 in A2:A3. Somebody else changes cells beside them, one of
/// them, or both. The redo leads back to what was there before the undo.
#[test]
fn what_the_undo_of_two_values_does_beside_each_change() {
    let gone = "Nothing of this edit is left to undo";
    let changes: [(&str, Theirs, [f64; 7], &str); 14] = [
        (
            "value beside",
            |own| write_as_other(own, (4, 0), Content::Number(9.0)),
            [1.0, 2.0, 3.0, 4.0, 9.0, 0.0, 0.0],
            "",
        ),
        (
            "value on one",
            |own| write_as_other(own, (2, 0), Content::Number(9.0)),
            [1.0, 2.0, 9.0, 4.0, 5.0, 0.0, 0.0],
            "Data!A3",
        ),
        (
            "format beside",
            |own| style_as_other(own, 4, 0),
            [1.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0],
            "",
        ),
        (
            "format on one",
            |own| style_as_other(own, 2, 0),
            [1.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0],
            "",
        ),
        (
            "format on both",
            |own| {
                style_as_other(own, 1, 0);
                style_as_other(own, 2, 0);
            },
            [1.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0],
            "",
        ),
        (
            "cut beside",
            |own| cut_as_other(own, Area::new(at(3, 0), at(4, 0)), at(0, 2)),
            [1.0, 2.0, 3.0, 0.0, 0.0, 4.0, 5.0],
            "",
        ),
        (
            "cut of one",
            |own| cut_as_other(own, Area::new(at(2, 0), at(3, 0)), at(0, 2)),
            [1.0, 2.0, 0.0, 0.0, 5.0, 30.0, 4.0],
            "Data!C1",
        ),
        (
            "cut of both",
            |own| cut_as_other(own, Area::new(at(1, 0), at(2, 0)), at(0, 2)),
            [1.0, 0.0, 0.0, 4.0, 5.0, 20.0, 30.0],
            "Data!C1:C2",
        ),
        (
            "row gone beside",
            |own| remove_row_as_other(own, 4),
            [1.0, 2.0, 3.0, 4.0, 0.0, 0.0, 0.0],
            "",
        ),
        (
            "row gone with one",
            |own| remove_row_as_other(own, 2),
            [1.0, 2.0, 4.0, 5.0, 0.0, 0.0, 0.0],
            "A part of this edit",
        ),
        (
            "rows gone with both",
            |own| {
                remove_row_as_other(own, 1);
                remove_row_as_other(own, 1);
            },
            [1.0, 4.0, 5.0, 0.0, 0.0, 0.0, 0.0],
            gone,
        ),
        (
            "sort beside",
            |own| sort_as_other(own, 3, &[1, 0]),
            [1.0, 2.0, 3.0, 5.0, 4.0, 0.0, 0.0],
            "",
        ),
        (
            "sort with one",
            |own| sort_as_other(own, 2, &[1, 2, 0]),
            [1.0, 2.0, 4.0, 5.0, 30.0, 0.0, 0.0],
            "Data!A3",
        ),
        (
            "sort with both",
            |own| sort_as_other(own, 0, &[4, 3, 2, 1, 0]),
            [5.0, 4.0, 30.0, 20.0, 1.0, 0.0, 0.0],
            "Data!A2:A3",
        ),
    ];

    for (name, theirs, expected, told) in changes {
        let mut workbook = empty();
        set_style(&mut workbook, "Data!D8", BOLD);
        write(&mut workbook, "Data!A1:A5", "[[1],[2],[3],[4],[5]]");
        write(&mut workbook, "Data!A2:A3", "[[20],[30]]");
        theirs(&mut workbook);
        let values = |own: &Workbook| {
            let places = [(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (0, 2), (1, 2)];
            places.map(|(row, column)| number(own, 0, row, column))
        };
        let styles =
            |own: &Workbook| [0, 1, 2, 3, 4].map(|row| own.store().cell_style_id(0, row, 0));
        let before = (values(&workbook), styles(&workbook));

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(
            (values(&workbook), styles(&workbook)),
            (expected, before.1),
            "{name}"
        );
        let heard = undone.problems.iter().map(|own| match &own.location {
            Some(place) => place.to_string(),
            None => own.message.clone(),
        });
        let heard = heard.collect::<Vec<_>>().join(", ");
        assert!(
            heard.starts_with(told) && heard.is_empty() == told.is_empty(),
            "{name}: {heard}"
        );
        let is_made = expected != before.0;
        assert_eq!(undone.status == EditStatus::Changed, is_made, "{name}");

        assert_eq!(workbook.can_redo(), is_made, "{name}");
        workbook.redo(&UndoOptions::default());
        assert_eq!(
            (values(&workbook), styles(&workbook)),
            before,
            "{name}, redo"
        );
    }
}

/// Each of them would fit by itself, but my row would bring the merge into the table.
#[test]
fn an_undo_does_not_bring_somebodys_merge_into_their_table() {
    for merge_is_older_than_my_move in [false, true] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(6, 14);
        store.set_sheet_name(sheet, "s1", "Data");
        let mut workbook = Workbook::new(store);
        write(&mut workbook, "Data!A5", "[[5]]");
        if merge_is_older_than_my_move {
            put_as_other(&mut workbook, "merge", r#"{"id":"m9","area":"B5:C5"}"#);
        }
        make(
            &mut workbook,
            r#"{"action":"moveCells","source":"Data!5:5","startCell":"Data!A11",
                "destinationMode":"insert"}"#,
        );
        let table = r#"{"id":"o9","name":"Theirs","area":"B3:C7",
            "columns":[{"id":"b","name":"b"},{"id":"c","name":"c"}]}"#;
        put_as_other(&mut workbook, "table", table);
        if !merge_is_older_than_my_move {
            put_as_other(&mut workbook, "merge", r#"{"id":"m9","area":"B10:C10"}"#);
        }

        let undone = workbook.undo(&UndoOptions::default());

        let merges = workbook.store().sheet_objects(0, "merge");
        assert!(merges.unwrap().contains("B10:C10"), "{undone:?}");
        assert_eq!(codes(&undone), [ProblemCode::ChangedByOther], "{undone:?}");
    }
}

/// Doing it again takes my rows away once more, and the older merge with them.
#[test]
fn a_redo_that_deletes_an_older_merge_is_not_held_by_a_new_table() {
    let mut workbook = empty();
    put_as_other(&mut workbook, "merge", r#"{"id":"m9","area":"A2:B2"}"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    workbook.undo(&UndoOptions::default());
    let table = r#"{"id":"o9","name":"Theirs","area":"A5:B7",
        "columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;
    put_as_other(&mut workbook, "table", table);

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
    assert_eq!(redone.problems, []);
}

#[test]
fn every_row_of_one_step_that_somebody_wrote_in_is_named() {
    let named_after = |theirs: &[(usize, usize)]| {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1", "[[1],[2],[3],[4],[5]]");
        // The second one moves the first to row 6, and the undo takes the second back first.
        let rows = r#"[{"action":"insertCells","target":"Data!5:5"},
            {"action":"insertCells","target":"Data!2:2"}]"#;
        let made = workbook.edit(edits_from_json(rows).unwrap(), &EditOptions::default());
        assert_eq!(codes(&made), []);
        for &at in theirs {
            write_as_other(&mut workbook, at, Content::Number(8.0));
        }
        places_named(&workbook.undo(&UndoOptions::default()))
    };

    assert_eq!(named_after(&[(5, 2)]), [("Data!C6".to_owned(), 1)]);
    assert_eq!(named_after(&[(5, 2), (1, 0)]), [("Data!A2".to_owned(), 2)]);
}

#[test]
fn an_undo_that_writes_only_what_is_there_already_says_so() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B1", "[[1,2]]");
    write(&mut workbook, "Data!A1:B1", "[[1,3]]");
    write_as_other(&mut workbook, (0, 1), Content::Number(4.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Unchanged, "{undone:?}");
    assert_eq!(places_named(&undone), [("Data!B1".to_owned(), 1)]);
    assert!(!workbook.can_redo());
}

/// I make an edit, somebody puts an object at `at`, and I take my edit back.
/// `held`: the undo isn't made. `out`: my old value stays out. `made`: all of it comes back.
#[test]
fn what_an_undo_does_beside_each_kind_of_object() {
    let in_row = r#"{"action":"insertCells","target":"Data!2:2"}"#;
    let push = r#"{"action":"insertCells","target":"Data!A2:B2","shift":"down"}"#;
    let cut = r#"{"action":"moveCells","source":"Data!C1:D2","startCell":"Data!A2"}"#;
    let clear = r#"{"action":"clearCells","target":"Data!A1:B3"}"#;
    let restored = r#"{"action":"deleteCells","target":"Data!2:2"}"#;
    let kinds = ["merge", "table", "conditionalFormat", "link"];
    for (mine, at, expected) in [
        // The rows of a table are its header and at least one more, so it ends below mine.
        (in_row, "A2:B2", ["held", "", "held", "held"]),
        (in_row, "A1:B3", ["made", "made", "made", "made"]),
        (in_row, "A3:B4", ["made", "made", "made", "made"]),
        (push, "A2:B3", ["held", "held", "held", "held"]),
        (push, "C2:D3", ["made", "made", "made", "made"]),
        (cut, "A2:B3", ["held", "held", "held", "held"]),
        (cut, "A4:B5", ["made", "made", "made", "made"]),
        (clear, "A1:B3", ["out", "out", "made", "made"]),
        (restored, "A1:B2", ["out", "made", "made", "made"]),
    ] {
        for (kind, expected) in kinds.into_iter().zip(expected) {
            if expected.is_empty() {
                continue;
            }
            let mut workbook = empty();
            write(&mut workbook, "Data!A1:B3", "[[1,2],[3,4],[5,6]]");
            make(&mut workbook, mine);
            let json = match kind {
                "merge" => format!(r#"{{"id":"o9","area":"{at}"}}"#),
                "table" => format!(
                    r#"{{"id":"o9","name":"Theirs","area":"{at}",
                    "columns":[{{"id":"a","name":"a"}},{{"id":"b","name":"b"}}]}}"#
                ),
                "conditionalFormat" => format!(
                    r#"{{"id":"o9","areas":["{at}"],"priority":1,
                    "condition":{{"formula":"=TRUE"}}}}"#
                ),
                _ => format!(
                    r#"{{"id":"o9","areas":["{at}"],"target":{{"web":"https://example.com"}}}}"#
                ),
            };
            put_as_other(&mut workbook, kind, &json);

            let undone = workbook.undo(&UndoOptions::default());

            let outcome = match (undone.status, undone.problems.is_empty()) {
                (EditStatus::Refused, _) => "held",
                (_, false) => "out",
                (_, true) => "made",
            };
            let after = workbook.store().sheet_objects(0, kind);
            let is_there = after.is_some_and(|own| own.contains("o9"));
            assert_eq!(
                (outcome, is_there),
                (expected, true),
                "{mine}, {kind} on {at}: {undone:?}"
            );
        }
    }
}
