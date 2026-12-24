//! A change aims at rows and columns. So making it and then editing lines gives the same
//! workbook as editing the lines first and then making what is left of it.

use sheetwrite_base::{Axis, Cut, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{
    AfterEarlier, Change, EarlierLines, PassedEdit, RowOrder, RowSort, SheetId,
};

use super::tests::{everything, random_line_shift, random_sort_or_cut, shift_on, two_sheets};
use crate::store::edits::made_changes::tests::{
    area, at, block, cells, index, random_change, store, Content, Random,
};
use crate::store::edits::whole_store::whole_store;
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

const fn is_cut_or_sort(change: &Change) -> bool {
    matches!(
        change,
        Change::Permute(_)
            | Change::CutToSheet { .. }
            | Change::Shift {
                shift: Shift::Cut(_),
                ..
            }
    )
}

const fn is_column_move(change: &Change) -> bool {
    matches!(
        change,
        Change::Shift { shift: Shift::Lines(LineShift::Move(moved)), .. }
            if matches!(moved.from().axis(), Axis::Column)
    )
}

fn sorted_column_count(edit: &[Change]) -> u32 {
    let sorts = edit.iter().filter_map(|change| match change {
        Change::Permute(sort) => Some(sort.columns()),
        Change::Shift { .. }
        | Change::CutToSheet { .. }
        | Change::Cells { .. }
        | Change::ScatteredCells { .. }
        | Change::ClearCells(_)
        | Change::Styles { .. }
        | Change::Document(_) => None,
    });
    sorts.flatten().map(|part| part.count()).sum()
}

struct Story {
    text: String,
    theirs: Vec<Change>,
    mine: Vec<Vec<Change>>,
}

fn story(seed: u64) -> Story {
    let mut random = Random(seed);
    let mut text = format!("story {seed}");

    let mut their_sheets = plain_sheets();
    let mut theirs = Vec::new();
    for _ in 0..=random.below(3) {
        let edit = shift_on("s1", random_line_shift(&mut random, &their_sheets, 0));
        their_sheets
            .make_changes(std::slice::from_ref(&edit))
            .unwrap();
        text.push_str(&format!("\ntheirs {edit:?}"));
        theirs.push(edit);
    }

    let mut my_sheets = plain_sheets();
    let mut mine = Vec::new();
    for typed in ["first", "second", "third"] {
        let mut edit = Vec::new();
        for _ in 0..random.below(3) {
            let change = match random.below(3) {
                0 => random_sort_or_cut(&mut random, &my_sheets),
                _ => shift_on("s1", random_line_shift(&mut random, &my_sheets, 0)),
            };
            my_sheets
                .make_changes(std::slice::from_ref(&change))
                .unwrap();
            edit.push(change);
        }
        let written = new_text(&mut random, &my_sheets, typed);
        my_sheets
            .make_changes(std::slice::from_ref(&written))
            .unwrap();
        text.push_str(&format!("\nmine {edit:?}, then {typed}"));
        mine.extend([edit, vec![written]]);
    }

    Story { text, theirs, mine }
}

/// The workbook when others' edits arrive one by one while all of mine wait, and when
/// mine come first.
struct BothWays {
    theirs_first: Vec<String>,
    mine_first: Vec<String>,
    /// The first edit of mine with a cut or sort that wasn't made.
    dropped: Option<usize>,
    /// Columns of others that are sorted along, because they were moved between mine.
    /// They aren't sorted when mine come first.
    sorted_along: u32,
}

fn made_both_ways(theirs: &[Change], mine: &[Vec<Change>], texts: [&str; 3]) -> BothWays {
    let mut theirs_first = sheets_with_formulas(texts);
    let mut mine_first = sheets_with_formulas(texts);
    for edit in mine {
        mine_first.make_changes(edit).unwrap();
    }

    let mut waiting = mine.to_vec();
    let (mut dropped, mut sorted_along) = (None, 0);
    for edit in theirs {
        theirs_first
            .make_changes(std::slice::from_ref(edit))
            .unwrap();
        let mut earlier = vec![edit.clone()];
        for (index, change) in waiting.iter_mut().enumerate() {
            let formulas = ObjectFormulas {
                tabs: &theirs_first.tabs,
            };
            let moves_columns = earlier.iter().any(is_column_move);
            let passed = PassedEdit::new(change, earlier, &formulas).unwrap();
            let is_dropped = passed.left.is_empty() && change.iter().any(is_cut_or_sort);
            if is_dropped && dropped.is_none() {
                dropped = Some(index);
            }
            if moves_columns {
                let count = sorted_column_count(&passed.left);
                sorted_along += count.saturating_sub(sorted_column_count(change));
            }
            *change = passed.left;
            earlier = passed.earlier;
        }
        // Without the dropped edit, its lines have other places.
        if dropped.is_none() {
            mine_first.make_changes(&earlier).unwrap();
        }
    }
    for edit in &waiting {
        theirs_first.make_changes(edit).unwrap();
    }

    BothWays {
        theirs_first: everything(&theirs_first),
        mine_first: everything(&mine_first),
        dropped,
        sorted_along,
    }
}

/// My edits as if the one at `index` had never been made.
fn without(mine: &[Vec<Change>], index: usize) -> Vec<Vec<Change>> {
    let store = plain_sheets();
    let formulas = ObjectFormulas { tabs: &store.tabs };
    let mut left = mine[..index].to_vec();
    let mut earlier = PassedEdit::taking_back(&mine[index]);
    for edit in &mine[index + 1..] {
        let passed = PassedEdit::new(edit, earlier, &formulas).unwrap();
        left.push(passed.left);
        earlier = passed.earlier;
    }
    left
}

fn first_difference(is: &[String], expected: &[String]) -> Option<String> {
    let cells = is.iter().zip(expected).find(|(left, right)| left != right);
    cells
        .map(|pair| format!("{pair:?}"))
        .or_else(|| (is.len() != expected.len()).then(|| "another number of cells".to_owned()))
}

/// Columns of the first sheet, by place, that differ.
fn columns_that_differ(is: &[String], expected: &[String]) -> usize {
    let place = |cell: &String| {
        let column = cell.split([',', ' ']).nth(2).map(str::to_owned);
        cell.starts_with("0 ").then_some(column).flatten()
    };
    let cells = is.iter().zip(expected);
    let differing = cells.filter(|(left, right)| left != right);
    let columns: std::collections::BTreeSet<_> = differing.map(|(cell, _)| place(cell)).collect();
    columns.len()
}

#[test]
fn several_edits_and_lines_pass_each_other_and_give_the_same_both_ways() {
    const RELATIVE: [&str; 3] = ["=A3", "=Other!B4", "=Data!A3"];
    const ABSOLUTE: [&str; 3] = ["=$A$3", "=Other!$B$4", "=Data!$A$3"];
    let (mut dropped_count, mut widened_count) = (0, 0);
    for seed in 1..=STORIES {
        let Story { text, theirs, mine } = story(seed);

        // A dropped edit leaves the workbook as if it had never been made.
        let mut both = made_both_ways(&theirs, &mine, RELATIVE);
        let mut made = mine;
        while let Some(index) = both.dropped {
            dropped_count += 1;
            made = without(&made, index);
            let again = made_both_ways(&theirs, &made, RELATIVE);
            let difference = first_difference(&both.theirs_first, &again.theirs_first);
            assert_eq!(difference, None, "with and without edit {index}, {text}");
            both = again;
        }

        let Some(cells) = first_difference(&both.theirs_first, &both.mine_first) else {
            continue;
        };
        // A sort counts the rows of a relative reference from the formula's new row, so it
        // matters whether others' rows are in between already. It leaves absolute ones
        // alone. See the test below.
        let absolute = made_both_ways(&theirs, &made, ABSOLUTE);
        let differing = columns_that_differ(&absolute.theirs_first, &absolute.mine_first);
        let sorted_along = usize::try_from(absolute.sorted_along).unwrap();
        assert!(differing <= sorted_along, "{cells}\n{text}");
        widened_count += usize::from(differing > 0);
    }
    assert!(dropped_count > 50, "{dropped_count}");
    assert!(widened_count > 0, "{widened_count}");
}

/// The columns as a plain list of names, with those that my sort has to sort.
struct ColumnNames {
    names: Vec<u32>,
    sorted: std::collections::BTreeSet<u32>,
}

impl ColumnNames {
    /// The columns at `landed` are sorted, too, when they are all that is between two
    /// sorted ones.
    fn sort_along(&mut self, landed: std::ops::Range<usize>) {
        let places: Vec<_> = (0..self.names.len())
            .filter(|&place| self.sorted.contains(&self.names[place]))
            .collect();
        for pair in places.windows(2) {
            let mut between = pair[0] + 1..pair[1];
            if between.all(|place| landed.contains(&place)) {
                self.sorted.extend(&self.names[pair[0]..pair[1]]);
            }
        }
    }
}

#[test]
fn each_column_of_a_sort_is_sorted_once_wherever_others_move_it() {
    const COLUMNS_AT_FIRST: usize = 8;
    let (mut sorted_along, mut apart) = (0, 0);
    for seed in 1..=STORIES * 4 {
        let mut random = Random(seed);
        let mut store = CellStore::new();
        let sheet = store.add_sheet(COLUMNS_AT_FIRST, 6);
        store.set_sheet_name(sheet, "s1", "Data");
        let mut columns = ColumnNames {
            names: (0..8).collect(),
            sorted: std::collections::BTreeSet::new(),
        };
        store.begin_mutation();
        for (column, name) in columns.names.iter().enumerate() {
            for row in 0..3 {
                store.set_string(0, row, column, &format!("{name} {row}"), 0);
            }
        }
        store.commit_sources();

        let first = random.below(4);
        let last = first + 1 + random.below(3);
        columns.sorted = (first..=last).map(index).collect();
        let sorted = area((0, first), (2, last));
        let order = RowOrder::from_permutation(vec![1, 2, 0]).unwrap();
        let sort = Change::Permute(RowSort::new(&sorted, order).unwrap());

        let mut waiting = vec![sort];
        let mut story = format!("story {seed}, sorted {first} to {last}");
        for number in 0..=index(random.below(5)) {
            let count = columns.names.len();
            let width = 1 + random.below(2);
            let from = random.below(count - width);
            let lines = Lines::new(Axis::Column, index(from), index(width)).unwrap();
            let edit = match random.below(5) {
                0 => {
                    let new = [100, 200].map(|name| name + number);
                    columns.names.splice(from..from, new[..width].to_vec());
                    columns.sort_along(from..from + width);
                    LineShift::Insert(lines)
                }
                1 if count > 5 => {
                    columns.names.drain(from..from + width);
                    LineShift::Remove(lines)
                }
                _ => {
                    let to = random.below(count - width);
                    let moved: Vec<_> = columns.names.drain(from..from + width).collect();
                    columns.names.splice(to..to, moved);
                    // A move to the same place puts nothing between.
                    let landed_count = width * usize::from(to != from);
                    columns.sort_along(to..to + landed_count);
                    LineShift::Move(LineMove::new(lines, index(to)).unwrap())
                }
            };
            story.push_str(&format!("\n{edit:?}"));
            let change = lines_on_first(edit);
            store.make_changes(std::slice::from_ref(&change)).unwrap();
            let formulas = ObjectFormulas { tabs: &store.tabs };
            waiting = PassedEdit::new(&waiting, vec![change], &formulas)
                .unwrap()
                .left;
            assert!(waiting.len() <= 1, "one sort in {story}");
        }

        let before = everything(&store);
        let undo = store.make_changes(&waiting).unwrap().undo;
        for (column, name) in columns.names.iter().enumerate() {
            let is_sorted = columns.sorted.contains(name);
            let rows = if is_sorted { [1, 2, 0] } else { [0, 1, 2] };
            let expected = rows.map(|row| (*name < 8).then(|| format!("{name} {row}")));
            let is = [0, 1, 2].map(|row| store.get_cell(0, row, column).string());
            assert_eq!(is, expected, "column {column} in {story}");
            sorted_along += usize::from(is_sorted && !(first..=last).contains(&(*name as usize)));
        }
        if let [Change::Permute(sort)] = waiting.as_slice() {
            apart += usize::from(sort.columns().len() > 1);
        }
        store.make_changes(undo.changes()).unwrap();
        assert_eq!(everything(&store), before, "undone in {story}");
    }
    assert!(sorted_along > 100, "{sorted_along}");
    assert!(apart > 100, "{apart}");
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
    let row_order = RowOrder::from_permutation(order.to_vec()).unwrap();
    Change::Permute(RowSort::new(&area((first, 0), (last, 1)), row_order).unwrap())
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
        .make_changes(std::slice::from_ref(&moved_away))
        .unwrap();
    let merged = store
        .change_objects(r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"E2:F2"}}]"#);
    assert!(merged.starts_with(r#"{"changed""#), "{merged}");

    let formulas = ObjectFormulas { tabs: &store.tabs };
    let passed = PassedEdit::new(&[sort], vec![moved_away], &formulas).unwrap();
    let before = whole_store(&store);
    assert!(store.make_changes(&passed.left).is_err());
    assert_eq!(whole_store(&store), before);
}

#[test]
fn an_edit_with_a_cut_or_a_sort_is_made_whole_or_not_at_all() {
    let cut = Change::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(Cut::new(area((0, 0), (0, 1)).area, at(4, 3)).unwrap()),
    };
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
        Change::Shift {
            shift: Shift::Cut(cut),
            ..
        } => cut.source().lines(Axis::Row).contains(row),
        Change::Cells { first, .. } => first.row.index() == row,
        Change::Shift { .. }
        | Change::CutToSheet { .. }
        | Change::Permute(_)
        | Change::ScatteredCells { .. }
        | Change::ClearCells(_)
        | Change::Styles { .. }
        | Change::Document(_) => false,
    }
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
