//! A change aims at rows and columns. So making it and then editing lines gives the same
//! workbook as editing the lines first and then making what is left of it.

use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::CellChange;
use sheetwrite_document::edit::Change;
use sheetwrite_document::edit::MoveChange;
use sheetwrite_document::edit::PassedEdit;
use sheetwrite_document::edit::RowSort;
use sheetwrite_document::table::RowOrder;

use super::tests::{everything, shift_on};
use crate::store::edits::made_changes::tests::{area, at, block, cells, Content};
use crate::store::edits::whole_store::whole_store;
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

/// Without ranges and objects: two edits of one range can give another range when they
/// are made the other way round, also in Excel. No story can remove all the lines.
pub(super) fn plain_sheets() -> CellStore {
    sheets_with_formulas(["=A3", "=Other!B4", "=Data!A3"])
}

pub(super) fn sheets_with_formulas(formulas: [&str; 3]) -> CellStore {
    const LINES: (usize, usize) = (18, 14);
    let mut store = CellStore::new();
    let first = store.add_sheet(LINES.1, LINES.0);
    let other = store.add_sheet(LINES.1, LINES.0);
    store.set_sheet_name(first, "s1", "Data");
    store.set_sheet_name(other, "s2", "Other");
    store.begin_mutation();
    for sheet in [first, other] {
        for row in 0..LINES.0 {
            for column in 0..LINES.1 {
                let text = format!("{sheet} {row} {column}");
                store.set_string(sheet, row, column, &text, 0);
            }
        }
    }
    store.set_formula(0, 1, 3, formulas[0], 0);
    store.set_formula(0, 6, 2, formulas[1], 0);
    store.set_formula(other, 0, 0, formulas[2], 0);
    store.commit_sources();
    store
}

#[test]
fn an_edit_that_is_not_made_takes_along_what_was_made_inside_it() {
    let mut store = plain_sheets();
    let text = |row, text| {
        let content = block(1, 1, &[Content::Text(text)], None);
        cells((row, 0), content)
    };
    let refused = [shift_on(
        "s1",
        LineShift::Insert(Lines::new(Axis::Row, 3, 2).unwrap()),
    )];

    let mut earlier = PassedEdit::taking_back(&refused);
    for (change, is_left) in [
        (text(4, "in a new row"), false),
        (text(9, "below"), true),
        (text(1, "above"), true),
    ] {
        let formulas = ObjectFormulas { tabs: &store.tabs };
        let passed = PassedEdit::new(&[change], earlier, &formulas).unwrap();
        assert_eq!(!passed.left.is_empty(), is_left);
        store.make_confirmed(&passed.left).unwrap();
        earlier = passed.earlier;
    }

    let shown = |row| store.get_cell(0, row, 0).string().unwrap();
    // It was typed in row 9 while the two new rows were there.
    assert_eq!([shown(1), shown(7)], ["above", "below"]);
    assert_eq!([shown(3), shown(4), shown(9)], ["0 3 0", "0 4 0", "0 9 0"]);
}

/// `store` after others' edits and then what is left of mine.
fn made_after(store: &mut CellStore, mine: &Change, theirs: &[Change]) -> usize {
    let mut waiting = vec![mine.clone()];
    for edit in theirs {
        store.make_confirmed(std::slice::from_ref(edit)).unwrap();
        let formulas = ObjectFormulas { tabs: &store.tabs };
        let earlier = vec![edit.clone()];
        waiting = PassedEdit::new(&waiting, earlier, &formulas).unwrap().left;
    }
    store.make_confirmed(&waiting).unwrap();
    waiting.len()
}

/// Rows `first` to `last` of the first two columns, in this order.
fn sort_of(first: usize, last: usize, order: &[u32]) -> Change {
    let row_order = RowOrder::from_permutation(order.to_vec()).unwrap();
    Change::Move(MoveChange::Permute(
        RowSort::new(&area((first, 0), (last, 1)), row_order).unwrap(),
    ))
}

fn lines_on_first(edit: LineShift) -> Change {
    shift_on("s1", edit)
}

fn one(axis: Axis, line: u32) -> Lines {
    Lines::new(axis, line, 1).unwrap()
}

#[test]
fn a_sorted_relative_reference_counts_from_its_new_row() {
    // Row 7 goes to row 1, and rows 3 to 5 are new.
    let inserted = lines_on_first(LineShift::Insert(Lines::new(Axis::Row, 2, 3).unwrap()));
    let sort = sort_of(0, 6, &[6, 1, 2, 3, 4, 5, 0]);
    let source = |store: &CellStore| store.formula_source(0, 0, 1).unwrap();
    let sheets = |text| {
        let mut store = plain_sheets();
        store.set_formula(0, 6, 1, text, 0);
        store.commit_sources();
        store
    };

    for (text, when_sorted_first, when_inserted_first) in [
        ("=A8", "=A2", "=A2"),
        ("=A9", "=A6", "=A3"),
        ("=$A$9", "=$A$12", "=$A$12"),
    ] {
        let mut sorted_first = sheets(text);
        sorted_first
            .make_confirmed(std::slice::from_ref(&sort))
            .unwrap();
        sorted_first
            .make_confirmed(std::slice::from_ref(&inserted))
            .unwrap();
        let mut inserted_first = sheets(text);
        made_after(&mut inserted_first, &sort, std::slice::from_ref(&inserted));
        assert_eq!(
            [source(&sorted_first), source(&inserted_first)],
            [when_sorted_first, when_inserted_first]
        );
    }
}

/// Three people, each with an amount. Someone else's edits come before my sort by name.
fn sorted_list(theirs: &[Change]) -> [String; 3] {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 6);
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_mutation();
    for (row, name) in ["Cara", "Abel", "Berta"].into_iter().enumerate() {
        store.set_string(0, row, 0, name, 0);
        store.set_string(0, row, 1, &format!("{name}'s amount"), 0);
        store.set_string(0, row, 3, &format!("{name}'s note"), 0);
    }
    store.commit_sources();
    made_after(&mut store, &sort_of(0, 2, &[1, 2, 0]), theirs);

    [0, 1, 2].map(|row| {
        let texts = (0..6).filter_map(|column| store.get_cell(0, row, column).string());
        texts.collect::<Vec<_>>().join(", ")
    })
}

#[test]
fn a_sort_moves_whole_rows_of_its_range_as_it_is_now() {
    let new_column = || lines_on_first(LineShift::Insert(one(Axis::Column, 1)));
    let texts = ["Cara's city", "Abel's city", "Berta's city"].map(Content::Text);
    let typed = cells((0, 1), block(3, 1, &texts, None));
    let whole = |more: &str| {
        ["Abel", "Berta", "Cara"].map(|name| {
            let middle = if more.is_empty() {
                String::new()
            } else {
                format!("{name}'s {more}, ")
            };
            format!("{name}, {middle}{name}'s amount")
        })
    };
    let with_old_notes = |rows: [String; 3]| {
        let notes = ["Cara", "Abel", "Berta"];
        [0, 1, 2].map(|row| format!("{}, {}'s note", rows[row], notes[row]))
    };

    // A new column between the sorted ones, with texts.
    let with_cities = sorted_list(&[new_column(), typed]);
    assert_eq!(with_cities, with_old_notes(whole("city")));
    // A column from outside that was moved between them.
    let notes_moved_in = LineShift::Move(LineMove::new(one(Axis::Column, 3), 1).unwrap());
    let with_notes = sorted_list(&[lines_on_first(notes_moved_in)]);
    assert_eq!(with_notes, whole("note"));
    // A new column or row that is gone again.
    for axis in [Axis::Column, Axis::Row] {
        let inserted = lines_on_first(LineShift::Insert(one(axis, 1)));
        let removed = lines_on_first(LineShift::Remove(one(axis, 1)));
        assert_eq!(sorted_list(&[inserted, removed]), with_old_notes(whole("")));
    }
    // An amount that was moved out of the range still belongs to its row.
    let amounts_moved_out = LineShift::Move(LineMove::new(one(Axis::Column, 1), 4).unwrap());
    let moved_out = sorted_list(&[lines_on_first(amounts_moved_out)]);
    assert_eq!(
        moved_out,
        [("Abel", "Cara"), ("Berta", "Abel"), ("Cara", "Berta")]
            .map(|(name, old)| format!("{name}, {old}'s note, {name}'s amount"))
    );
    // Without a column of the range, the others are sorted; without a row, nothing is.
    let no_amounts = lines_on_first(LineShift::Remove(one(Axis::Column, 1)));
    assert_eq!(sorted_list(&[no_amounts])[0], "Abel, Cara's note");
    let no_abel = lines_on_first(LineShift::Remove(one(Axis::Row, 1)));
    assert_eq!(
        sorted_list(&[no_abel])[0],
        "Cara, Cara's amount, Cara's note"
    );
}

/// The second part of the sort would tear a merge apart, after the first part was made.
#[test]
fn a_sort_that_is_refused_at_its_second_part_changes_nothing() {
    let mut store = plain_sheets();
    store.set_formula(0, 0, 0, "=Data!B9", 0);
    store.commit_sources();
    let sort = sort_of(0, 2, &[1, 2, 0]);
    let moved_away = lines_on_first(LineShift::Move(
        LineMove::new(one(Axis::Column, 1), 4).unwrap(),
    ));
    store
        .make_confirmed(std::slice::from_ref(&moved_away))
        .unwrap();
    let merged = store
        .change_objects(r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"E2:F2"}}]"#);
    assert!(merged.starts_with(r#"{"changed""#), "{merged}");

    let formulas = ObjectFormulas { tabs: &store.tabs };
    let passed = PassedEdit::new(&[sort], vec![moved_away], &formulas).unwrap();
    let before = whole_store(&store);
    assert!(store.make_confirmed(&passed.left).is_err());
    assert_eq!(whole_store(&store), before);
}

#[test]
fn an_edit_with_a_cut_or_a_sort_is_made_whole_or_not_at_all() {
    let cut = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(Cut::new(area((0, 0), (0, 1)).area, at(4, 3)).unwrap()),
    });
    let sort = sort_of(8, 10, &[1, 2, 0]);
    let written = cells((12, 0), block(1, 1, &[Content::Text("typed")], None));
    let remove = |row| lines_on_first(LineShift::Remove(one(Axis::Row, row)));
    let store = plain_sheets();
    let formulas = ObjectFormulas { tabs: &store.tabs };

    for edit in [
        vec![cut.clone(), sort.clone()],
        vec![sort.clone(), cut],
        vec![written, sort],
    ] {
        for row in [0, 9, 12] {
            let passed = PassedEdit::new(&edit, vec![remove(row)], &formulas).unwrap();
            // The first edit needs rows 1, 9 to 11, the last one 9 to 11 and 13.
            let needs_row = row == 9 || edit.iter().any(|change| is_written_at(change, row));
            let left_count = if needs_row { 0 } else { edit.len() };
            assert_eq!(passed.left.len(), left_count, "without row {row}: {edit:?}");
            assert_eq!(passed.is_shortened, needs_row);
        }
    }
}

/// Whether the cut takes cells of the row, or the text is typed there.
fn is_written_at(change: &Change, row: u32) -> bool {
    match change {
        Change::Move(MoveChange::Shift {
            shift: Shift::Cut(cut),
            ..
        }) => cut.source().lines(Axis::Row).contains(row),
        Change::Cells(CellChange::Block { cells, .. }) => cells.area().first().row.index() == row,
        Change::Move(_)
        | Change::Cells(
            CellChange::ScatteredCells { .. }
            | CellChange::FollowedFormulas { .. }
            | CellChange::ClearCells(_)
            | CellChange::Styles { .. },
        )
        | Change::Document(_) => false,
    }
}

#[test]
fn a_cut_is_made_whole_or_not_at_all() {
    let cut = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(Cut::new(area((0, 0), (0, 1)).area, at(4, 3)).unwrap()),
    });
    let between = lines_on_first(LineShift::Insert(one(Axis::Column, 1)));
    let remove = |column| lines_on_first(LineShift::Remove(one(Axis::Column, column)));

    let mut both_pasted = plain_sheets();
    let one_edit = std::slice::from_ref(&between);
    assert_eq!(made_after(&mut both_pasted, &cut, one_edit), 2);
    let pasted = [4, 5].map(|column| both_pasted.get_cell(0, 4, column).string());
    assert_eq!(pasted, ["0 0 0", "0 0 1"].map(|cell| Some(cell.to_owned())));

    // The new column is gone again: the cut has all its cells.
    let came_and_went = [between.clone(), remove(1)];
    assert_eq!(made_after(&mut plain_sheets(), &cut, &came_and_went), 2);
    // One of the two cut columns is gone, whether at once or after others.
    for theirs in [
        vec![remove(0)],
        vec![between.clone(), remove(0)],
        vec![between, remove(2)],
    ] {
        let mut store = plain_sheets();
        assert_eq!(made_after(&mut store, &cut, &theirs), 0);
        let mut untouched = plain_sheets();
        untouched.make_confirmed(&theirs[..1]).unwrap();
        for edit in &theirs[1..] {
            untouched
                .make_confirmed(std::slice::from_ref(edit))
                .unwrap();
        }
        assert_eq!(everything(&store), everything(&untouched));
    }
}
