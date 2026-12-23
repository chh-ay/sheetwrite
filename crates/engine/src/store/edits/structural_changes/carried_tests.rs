//! A change aims at rows and columns. So making it and then editing lines gives the same
//! workbook as editing the lines first and then making what is left of it.

use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{AfterEarlier, Change, EarlierLines, PassedEdit, SheetId};

use super::tests::{everything, random_line_shift, random_sort_or_cut, shift_on, two_sheets};
use crate::store::edits::made_changes::tests::{
    block, cells, random_change, store, Content, Random,
};
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

const STORIES: u64 = 3_000;

/// Without ranges and objects: two edits of one range can give another range when they
/// are made the other way round, also in Excel. No story can remove all the lines.
fn plain_sheets() -> CellStore {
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
    store.set_formula(0, 1, 3, "=A3", 0);
    store.set_formula(0, 6, 2, "=Other!B4", 0);
    store.set_formula(other, 0, 0, "=Data!A3", 0);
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

#[test]
fn several_edits_and_lines_pass_each_other_and_give_the_same_both_ways() {
    let (mut compared_count, mut dropped_count) = (0, 0);
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let (mut mine_first, mut theirs_first) = (plain_sheets(), plain_sheets());
        let mut theirs = vec![shift_on(
            "s1",
            random_line_shift(&mut random, &mine_first, 0),
        )];
        theirs_first.make_changes(&theirs).unwrap();

        let mut story = format!("story {seed}, theirs {theirs:?}");
        let mut is_any_dropped = false;
        for text in ["first", "second", "third"] {
            let edit = match random.below(4) {
                0 => vec![random_sort_or_cut(&mut random, &mine_first)],
                1 | 2 => vec![shift_on(
                    "s1",
                    random_line_shift(&mut random, &mine_first, 0),
                )],
                _ => Vec::new(),
            };
            mine_first.make_changes(&edit).unwrap();
            story.push_str(&format!("\nmine {edit:?}, then {text}"));
            let written = new_text(&mut random, &mine_first, text);
            mine_first
                .make_changes(std::slice::from_ref(&written))
                .unwrap();

            for changes in [edit, vec![written]] {
                let formulas = ObjectFormulas {
                    tabs: &theirs_first.tabs,
                };
                let passed = PassedEdit::new(&changes, theirs, &formulas).unwrap();
                let moves_content = matches!(
                    changes.as_slice(),
                    [Change::Permute { .. }
                        | Change::CutToSheet { .. }
                        | Change::Shift {
                            shift: Shift::Cut(_),
                            ..
                        }]
                );
                is_any_dropped |= passed.left.is_empty() && moves_content;
                theirs_first.make_changes(&passed.left).unwrap();
                theirs = passed.earlier;
            }
        }

        if is_any_dropped {
            // Mine alone has the cells in other places then.
            dropped_count += 1;
            continue;
        }
        mine_first.make_changes(&theirs).unwrap();
        assert_eq!(
            everything(&theirs_first),
            everything(&mine_first),
            "{story}\ntheirs after mine {theirs:?}"
        );
        compared_count += 1;
    }
    assert!(compared_count > 1_000, "{compared_count}");
    assert!(dropped_count > 50, "{dropped_count}");
}
