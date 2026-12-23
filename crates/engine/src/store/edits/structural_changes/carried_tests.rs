//! A change aims at rows and columns. So making it and then editing lines gives the same
//! workbook as editing the lines first and then making what is left of it.

use sheetwrite_base::{Axis, Cut, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{AfterEarlier, Change, EarlierLines, PassedEdit, RowOrder, SheetId};

use super::tests::{everything, random_line_shift, random_sort_or_cut, shift_on, two_sheets};
use crate::store::edits::made_changes::tests::{
    area, at, block, cells, random_change, store, Content, Random,
};
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

const STORIES: u64 = 3_000;

/// Without ranges and objects: two edits of one range can give another range when they
/// are made the other way round, also in Excel. No story can remove all the lines.
fn plain_sheets() -> CellStore {
    sheets_with_formulas(["=A3", "=Other!B4", "=Data!A3"])
}

fn sheets_with_formulas(formulas: [&str; 3]) -> CellStore {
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

fn after(change: &Change, sheet_id: &str, edit: LineShift, store: &CellStore) -> AfterEarlier {
    let sheet = SheetId::new(sheet_id).unwrap();
    let formulas = ObjectFormulas { tabs: &store.tabs };
    let earlier = EarlierLines {
        sheet_id: &sheet,
        edit,
        formulas: &formulas,
    };
    change.after(earlier).unwrap()
}

fn left(after: AfterEarlier) -> Option<Vec<Change>> {
    match after {
        AfterEarlier::Left { changes, .. } => Some(changes),
        AfterEarlier::NoLongerFits => None,
    }
}

#[test]
fn writes_that_go_past_lines_end_where_they_would_have_moved_to() {
    let mut shortened_count = 0;
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let mut by_cell = store(None);
        let (mut write_first, mut lines_first) = (two_sheets(), two_sheets());
        // Its number differs with every edit.
        for store in [&mut write_first, &mut lines_first] {
            store.set_number(1, 2, 0, 1.0, 0);
        }

        let write = random_change(&mut random, &mut by_cell);
        let shift = random_line_shift(&mut random, &lines_first, 0);
        let after_lines = after(&write, "s1", shift, &lines_first);
        shortened_count += u32::from(matches!(
            after_lines,
            AfterEarlier::Left {
                is_shortened: true,
                ..
            }
        ));

        write_first.make_changes(&[write]).unwrap();
        write_first.make_changes(&[shift_on("s1", shift)]).unwrap();
        lines_first.make_changes(&[shift_on("s1", shift)]).unwrap();
        // All its lines can be gone.
        if let Some(changes) = left(after_lines) {
            lines_first.make_changes(&changes).unwrap();
        }
        assert_eq!(
            everything(&lines_first),
            everything(&write_first),
            "story {seed}: {shift:?}"
        );
    }
    assert!(shortened_count > 100, "{shortened_count}");
}

/// A text that is nowhere else, in any cell. In a new row, it shows which row it is.
fn new_text(random: &mut Random, store: &CellStore, text: &'static str) -> Change {
    let place = {
        let cells = &store.sheets[0].cells;
        (
            random.below(cells.row_count()),
            random.below(cells.n_cols()),
        )
    };
    cells(place, block(1, 1, &[Content::Text(text)], None))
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
        store.make_changes(&passed.left).unwrap();
        earlier = passed.earlier;
    }

    let shown = |row| store.get_cell(0, row, 0).string().unwrap();
    // It was typed in row 9 while the two new rows were there.
    assert_eq!([shown(1), shown(7)], ["above", "below"]);
    assert_eq!([shown(3), shown(4), shown(9)], ["0 3 0", "0 4 0", "0 9 0"]);
}

/// The cells that the edit cuts, and the columns that it sorts.
fn cut_and_sorted(edit: &[Change]) -> (u64, u32) {
    let mut counts = (0, 0);
    for change in edit {
        match change {
            Change::Shift {
                shift: Shift::Cut(cut),
                ..
            }
            | Change::CutToSheet { cut, .. } => {
                let lines = [Axis::Row, Axis::Column].map(|axis| cut.source().lines(axis).count());
                counts.0 += u64::from(lines[0]) * u64::from(lines[1]);
            }
            Change::Permute { area, .. } => counts.1 += area.area.lines(Axis::Column).count(),
            Change::Shift { .. }
            | Change::Cells { .. }
            | Change::ScatteredCells { .. }
            | Change::ClearCells(_)
            | Change::Styles { .. }
            | Change::Document(_) => {}
        }
    }
    counts
}

const fn is_column_move(change: &Change) -> bool {
    matches!(
        change,
        Change::Shift { shift: Shift::Lines(LineShift::Move(moved)), .. }
            if matches!(moved.from().axis(), Axis::Column)
    )
}

enum Outcome {
    Same,
    Differs(String),
    /// A sort or cut wasn't made. My edits alone leave the cells in other places then.
    Dropped,
    /// A column was moved between those that I sort, so that it is sorted, too. It isn't
    /// when my sort is the first.
    SortedTheirColumn,
}

/// Others' edits arrive one by one while all of mine wait.
fn made_both_ways(seed: u64, texts: [&str; 3]) -> Outcome {
    let mut random = Random(seed);
    let mut mine_first = sheets_with_formulas(texts);
    let mut theirs_first = sheets_with_formulas(texts);
    let mut story = format!("story {seed}");

    let mut theirs = Vec::new();
    for _ in 0..=random.below(3) {
        let edit = shift_on("s1", random_line_shift(&mut random, &theirs_first, 0));
        theirs_first
            .make_changes(std::slice::from_ref(&edit))
            .unwrap();
        story.push_str(&format!("\ntheirs {edit:?}"));
        theirs.push(edit);
    }

    let mut waiting = Vec::new();
    for text in ["first", "second", "third"] {
        let mut edit = Vec::new();
        for _ in 0..random.below(3) {
            // One sort or cut at most, so that it shows when it is dropped.
            let has_one = cut_and_sorted(&edit) != (0, 0);
            let change = match random.below(3) {
                0 if !has_one => random_sort_or_cut(&mut random, &mine_first),
                _ => shift_on("s1", random_line_shift(&mut random, &mine_first, 0)),
            };
            mine_first
                .make_changes(std::slice::from_ref(&change))
                .unwrap();
            edit.push(change);
        }
        let written = new_text(&mut random, &mine_first, text);
        mine_first
            .make_changes(std::slice::from_ref(&written))
            .unwrap();
        story.push_str(&format!("\nmine {edit:?}, then {text}"));
        waiting.extend([edit, vec![written]]);
    }

    let (mut is_dropped, mut sorts_theirs) = (false, false);
    for edit in theirs {
        let mut earlier = vec![edit];
        for mine in &mut waiting {
            let formulas = ObjectFormulas {
                tabs: &theirs_first.tabs,
            };
            let moves_columns = earlier.iter().any(is_column_move);
            let passed = PassedEdit::new(mine, earlier, &formulas).unwrap();
            let (before, after) = (cut_and_sorted(mine), cut_and_sorted(&passed.left));
            assert!([0, before.0].contains(&after.0), "half a cut in {story}");
            is_dropped |= after.0 < before.0 || (before.1 > 0 && after.1 == 0);
            sorts_theirs |= moves_columns && after.1 > before.1;
            *mine = passed.left;
            earlier = passed.earlier;
        }
        if !is_dropped {
            mine_first.make_changes(&earlier).unwrap();
        }
    }
    for edit in &waiting {
        theirs_first.make_changes(edit).unwrap();
    }

    let (is, expected) = (everything(&theirs_first), everything(&mine_first));
    if is_dropped {
        Outcome::Dropped
    } else if sorts_theirs {
        Outcome::SortedTheirColumn
    } else if let Some(cells) = is.iter().zip(&expected).find(|(left, right)| left != right) {
        Outcome::Differs(format!("{cells:?}\n{story}"))
    } else {
        assert_eq!(is.len(), expected.len(), "{story}");
        Outcome::Same
    }
}

#[test]
fn several_edits_and_lines_pass_each_other_and_give_the_same_both_ways() {
    const RELATIVE: [&str; 3] = ["=A3", "=Other!B4", "=Data!A3"];
    const ABSOLUTE: [&str; 3] = ["=$A$3", "=Other!$B$4", "=Data!$A$3"];
    let (mut same_count, mut dropped_count, mut widened_count) = (0, 0, 0);
    for seed in 1..=STORIES {
        match made_both_ways(seed, RELATIVE) {
            Outcome::Same => same_count += 1,
            Outcome::Dropped => dropped_count += 1,
            Outcome::SortedTheirColumn => widened_count += 1,
            Outcome::Differs(cells) => {
                // A sort counts the rows of a relative reference from the formula's new
                // row, so it matters whether others' rows are in between already. It
                // leaves absolute ones alone. See the test below.
                let with_absolute = made_both_ways(seed, ABSOLUTE);
                assert!(matches!(with_absolute, Outcome::Same), "{cells}");
            }
        }
    }
    assert!(same_count > 1_000, "{same_count}");
    assert!(dropped_count > 50, "{dropped_count}");
    assert!(widened_count > 0, "{widened_count}");
}

/// `store` after others' edits and then what is left of mine.
fn made_after(store: &mut CellStore, mine: &Change, theirs: &[Change]) -> usize {
    let mut waiting = vec![mine.clone()];
    for edit in theirs {
        store.make_changes(std::slice::from_ref(edit)).unwrap();
        let formulas = ObjectFormulas { tabs: &store.tabs };
        let earlier = vec![edit.clone()];
        waiting = PassedEdit::new(&waiting, earlier, &formulas).unwrap().left;
    }
    store.make_changes(&waiting).unwrap();
    waiting.len()
}

/// Rows `first` to `last` of the first two columns, in this order.
fn sort_of(first: usize, last: usize, order: &[u32]) -> Change {
    Change::Permute {
        area: area((first, 0), (last, 1)),
        order: RowOrder::from_permutation(order.to_vec()).unwrap(),
    }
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
            .make_changes(std::slice::from_ref(&sort))
            .unwrap();
        sorted_first
            .make_changes(std::slice::from_ref(&inserted))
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

#[test]
fn a_cut_is_made_whole_or_not_at_all() {
    let cut = Change::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(Cut::new(area((0, 0), (0, 1)).area, at(4, 3)).unwrap()),
    };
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
        untouched.make_changes(&theirs[..1]).unwrap();
        for edit in &theirs[1..] {
            untouched.make_changes(std::slice::from_ref(edit)).unwrap();
        }
        assert_eq!(everything(&store), everything(&untouched));
    }
}
