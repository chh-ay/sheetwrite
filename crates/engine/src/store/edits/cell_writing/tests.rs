use std::collections::BTreeSet;

use sheetwrite_base::{Area, Axis, CellPos, LineShift, Lines, Shift};
use sheetwrite_document::{
    BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellChange, CellOffset, CellSource, Change,
    ChangeRefusal, MoveChange, ScatteredCells, SheetId, StyleRuns,
};

use super::{offsets_of, CellWrite, ReservedWrite, WrittenCells};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::edit_state::WriteMode;
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::held_cells::cells_of;
use crate::store::edits::made_changes::tests::{
    area, at, block, cells, load_all, random_change, seen, store, Content, Random, COLUMNS, ROWS,
};
use crate::store::{CellSourceWrite, CellStore};
use crate::types::KIND_FORMULA;

const SHEET: SheetHandle = SheetHandle::from_raw(0);

fn loaded() -> CellStore {
    let mut store = store(Some(100));
    load_all(&mut store);
    store
}

fn unsaved(store: &CellStore) -> BTreeSet<(u32, u32)> {
    store.unsaved_cells(SHEET)
}

fn number(number: f64, style: Option<u32>) -> CellBlock {
    block(1, 1, &[Content::Number(number)], style)
}

fn colour(number: u32) -> CellBlock {
    let size = BlockSize::new(1, 1).unwrap();
    let mut built = CellBlockBuilder::new(size, BlockParts::Styles).unwrap();
    let first = CellOffset { row: 0, column: 0 };
    built.set_style(first, number).unwrap();
    built.finish()
}

/// The rows of a page, as the app gives them.
fn arrive(store: &mut CellStore, cells: WrittenCells<'_>) {
    let sheet_id = SheetId::new("s1").unwrap();
    let write = CellWrite {
        sheet_id: &sheet_id,
        sheet: SHEET,
        cells,
    };
    let rows = ReservedWrite::from_source(write).unwrap();
    store.begin_page_load();
    store.write(rows);
    store.commit_sources();
}

/// Loads the same rows the way that today's grid does.
fn load_by_cell(store: &mut CellStore, area: Area, block: &CellBlock) {
    store.begin_page_load();
    for (place, offset) in cells_of(area).zip(offsets_of(block)) {
        let (cell, source) = store.stored_cell(SHEET, place, block, offset);
        store.replace_cell_source(CellSourceWrite {
            sheet: SHEET,
            row: usize_from_u32(place.0),
            column: usize_from_u32(place.1),
            kind: cell.kind,
            payload: cell.payload,
            style: cell.style,
            source,
            mode: WriteMode::Load,
        });
    }
    store.commit_sources();
}

const SOURCE_CONTENTS: [Content; 7] = [
    Content::Blank,
    Content::Number(1.0),
    Content::Number(2.5),
    Content::Text("a"),
    Content::Bool(true),
    Content::Formula("=SUM(A:A)"),
    Content::Formula("=SEQUENCE(2,2)"),
];

#[test]
fn rows_from_a_source_do_what_loading_them_does_today() {
    let mut random = Random(5);
    for round in 0..300 {
        let (mut by_cell, mut store) = (store(Some(100)), store(Some(100)));
        if random.below(2) == 0 {
            load_all(&mut by_cell);
            load_all(&mut store);
        }

        for _ in 0..4 {
            if random.below(2) == 0 {
                let mut scratch = self::store(None);
                let edit = [random_change(&mut random, &mut scratch)];
                store.make_own(&edit).unwrap();
                by_cell.make_own(&edit).unwrap();
            }

            let first = (random.below(ROWS), random.below(COLUMNS));
            let (rows, columns) = (
                1 + random.below(ROWS - first.0),
                1 + random.below(COLUMNS - first.1),
            );
            let contents: Vec<_> = (0..rows * columns)
                .map(|_| SOURCE_CONTENTS[random.below(SOURCE_CONTENTS.len())])
                .collect();
            let page = block(rows, columns, &contents, Some(0));
            let place = area(first, (first.0 + rows - 1, first.1 + columns - 1)).area;
            load_by_cell(&mut by_cell, place, &page);
            arrive(&mut store, WrittenCells::Block(place, &page));

            assert_eq!(seen(&store), seen(&by_cell), "round {round}");
            assert_eq!(unsaved(&store), unsaved(&by_cell), "round {round}");
        }
    }
}

/// No value changes, and yet the total has waited for them.
#[test]
fn a_total_runs_when_the_last_of_its_blank_rows_arrives() {
    let blank = || block(1, 1, &[Content::Blank], Some(0));
    for is_scattered in [false, true] {
        let mut store = store(Some(100));
        let report = store.add_sheet(1, 1);
        store.set_sheet_name(report, "s2", "Report");
        store.set_formula(report, 0, 0, "=SUM(Data!A1:A2)", 0);
        store.recompute(report);

        for row in [1, 0] {
            assert_ne!(store.get_cell(report, 0, 0).kind(), KIND_FORMULA);
            if is_scattered {
                let cell = ScatteredCells::new(vec![at(row, 0)], blank()).unwrap();
                arrive(&mut store, WrittenCells::Scattered(&cell));
            } else {
                let place = area((row, 0), (row, 0)).area;
                arrive(&mut store, WrittenCells::Block(place, &blank()));
            }
        }

        let total = store.get_cell(report, 0, 0);
        assert_eq!((total.kind(), total.num()), (KIND_FORMULA, 0.0));
    }
}

#[test]
fn scattered_rows_from_a_source_leave_what_waits_to_be_saved() {
    let mut store = store(Some(100));
    store.make_own(&[cells((1, 0), number(1.0, None))]).unwrap();

    let contents = [Content::Number(8.0), Content::Number(9.0)];
    let places = vec![at(1, 0), at(4, 2)];
    let rows = ScatteredCells::new(places, block(2, 1, &contents, Some(3))).unwrap();
    arrive(&mut store, WrittenCells::Scattered(&rows));

    assert_eq!(store.get_cell(0, 1, 0).num(), 1.0);
    assert_eq!(store.get_cell(0, 4, 2).num(), 9.0);
    assert_eq!(store.cell_style_id(0, 4, 2), 3);
    assert_eq!(unsaved(&store), [(1, 0)].into());
}

/// Somebody formats a cell while its row is on the way.
#[test]
fn rows_without_formats_keep_the_format_of_their_cells() {
    let mut store = loaded();
    store.make_confirmed(&[cells((1, 1), colour(7))]).unwrap();

    let row = block(1, 1, &[Content::Number(8.0)], None);
    arrive(
        &mut store,
        WrittenCells::Block(area((1, 1), (1, 1)).area, &row),
    );

    assert_eq!(store.get_cell(0, 1, 1).num(), 8.0);
    assert_eq!(store.cell_style_id(0, 1, 1), 7);
    assert!(unsaved(&store).is_empty());
}

#[test]
fn a_source_has_to_know_its_own_cells() {
    let size = BlockSize::new(1, 1).unwrap();
    let mut unknown = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let first = CellOffset { row: 0, column: 0 };
    unknown.set_content(first, CellSource::NotLoaded).unwrap();

    let sheet_id = SheetId::new("s1").unwrap();
    for block in [unknown.finish(), colour(7)] {
        let write = CellWrite {
            sheet_id: &sheet_id,
            sheet: SHEET,
            cells: WrittenCells::Block(area((0, 0), (0, 0)).area, &block),
        };
        assert!(ReservedWrite::from_source(write).is_none());
    }
}

fn is_loaded(store: &CellStore, (row, column): (usize, usize)) -> bool {
    store.sheets[SHEET].cells.is_loaded(row, column)
}

/// One half of a cell would leave the other a guess. The edit isn't refused, or the sync stops for
/// everybody who has loaded only some of the rows.
#[test]
fn half_a_cell_from_somebody_else_leaves_it_not_loaded() {
    let sheet = SheetId::new("s1").unwrap();
    let listed = |half| {
        Change::Cells(CellChange::ScatteredCells {
            sheet: sheet.clone(),
            cells: ScatteredCells::new(vec![at(1, 1)], half).unwrap(),
        })
    };
    let runs = StyleRuns::new(area((1, 1), (1, 1)).area, [Some(7)]).unwrap();
    for (name, half) in [
        ("format", cells((1, 1), colour(7))),
        ("content", cells((1, 1), number(2.0, None))),
        ("listed format", listed(colour(7))),
        ("listed content", listed(number(2.0, None))),
        (
            "formats as runs",
            Change::Cells(CellChange::Styles {
                sheet: sheet.clone(),
                styles: runs,
            }),
        ),
    ] {
        for is_taken_back in [false, true] {
            let mut store = store(Some(100));
            let before = seen(&store);
            let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
            let edit = [half.clone()];
            steps.make_confirmed(&edit).unwrap();
            if is_taken_back {
                steps.take_back_to(0);
            }
            steps.finish().unwrap();

            assert_eq!(seen(&store), before, "{name}");
            assert!(!is_loaded(&store, (1, 1)), "{name}");
            assert!(unsaved(&store).is_empty(), "{name}");
        }
    }
}

#[test]
fn a_whole_cell_from_somebody_else_is_known_until_it_is_taken_back() {
    let mut store = store(Some(100));
    let edit = [cells((1, 1), number(2.0, Some(7)))];
    store.make_confirmed(&edit).unwrap();
    assert!(is_loaded(&store, (1, 1)));
    assert_eq!(store.get_cell(0, 1, 1).num(), 2.0);
    assert_eq!(store.cell_style_id(0, 1, 1), 7);

    let mut store = self::store(Some(100));
    let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
    steps.make_confirmed(&edit).unwrap();
    steps.take_back_to(0);
    steps.finish().unwrap();
    assert!(!is_loaded(&store, (1, 1)));
}

/// The same cell, written as a block and named in a list.
fn in_both_forms(place: (usize, usize), content: Content) -> [(&'static str, Change); 2] {
    let one = block(1, 1, &[content], Some(0));
    let listed = CellChange::ScatteredCells {
        sheet: SheetId::new("s1").unwrap(),
        cells: ScatteredCells::new(vec![at(place.0, place.1)], one.clone()).unwrap(),
    };
    [
        ("block", cells(place, one)),
        ("list", Change::Cells(listed)),
    ]
}

/// The formula would show up in the cell that stands there after the next move.
#[test]
fn a_cell_that_is_not_loaded_again_keeps_no_formula() {
    for (form, edit) in in_both_forms((3, 2), Content::Formula("=A1+1")) {
        let mut store = store(Some(100));
        let undo = store.make_own(&[edit]).unwrap().undo;
        assert!(store.formula_source(0, 3, 2).is_some(), "{form}");

        store.make_undo(&undo).unwrap();
        assert!(!is_loaded(&store, (3, 2)), "{form}");
        assert_eq!(store.formula_source(0, 3, 2), None, "{form}");
    }
}

#[test]
fn a_total_waits_again_when_its_last_cell_is_not_loaded_again() {
    for (form, edit) in in_both_forms((3, 2), Content::Number(5.0)) {
        let mut store = store(Some(100));
        add_total(&mut store);
        let waiting = total(&store);
        let first = at(3, 2);
        let others: Vec<_> = places_to_come(&store)
            .into_iter()
            .filter(|&place| place != first)
            .collect();
        let blanks = block(
            others.len(),
            1,
            &vec![Content::Blank; others.len()],
            Some(0),
        );
        let rest = ScatteredCells::new(others, blanks).unwrap();
        arrive(&mut store, WrittenCells::Scattered(&rest));
        assert_eq!(total(&store), waiting, "{form}");

        let undo = store.make_own(&[edit]).unwrap().undo;
        assert_eq!(total(&store).1, 5.0, "{form}");
        store.make_undo(&undo).unwrap();
        assert_eq!(total(&store), waiting, "{form}");
    }
}

/// Somebody colours a column of which I have loaded one cell.
#[test]
fn a_format_over_loaded_and_unloaded_cells_reaches_only_the_loaded_ones() {
    for is_taken_back in [false, true] {
        let mut store = store(Some(100));
        let page = number(5.0, Some(3));
        arrive(
            &mut store,
            WrittenCells::Block(area((1, 1), (1, 1)).area, &page),
        );
        let before = seen(&store);

        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        let edit = [cells((0, 1), formats(ROWS, 1, 7))];
        steps.make_confirmed(&edit).unwrap();
        if is_taken_back {
            steps.take_back_to(0);
        }
        steps.finish().unwrap();

        let style = if is_taken_back { 3 } else { 7 };
        assert_eq!(store.cell_style_id(0, 1, 1), style);
        assert_eq!(store.get_cell(0, 1, 1).num(), 5.0);
        let loaded = (0..ROWS).filter(|&row| is_loaded(&store, (row, 1)));
        assert_eq!(loaded.collect::<Vec<_>>(), [1]);
        if is_taken_back {
            assert_eq!(seen(&store), before);
        }
    }
}

fn formats(rows: usize, columns: usize, style: u32) -> CellBlock {
    let count = |number: usize| u32::try_from(number).unwrap();
    let size = BlockSize::new(count(rows), count(columns)).unwrap();
    let mut built = CellBlockBuilder::new(size, BlockParts::Styles).unwrap();
    for row in 0..count(rows) {
        for column in 0..count(columns) {
            built.set_style(CellOffset { row, column }, style).unwrap();
        }
    }
    built.finish()
}

fn places_to_come(store: &CellStore) -> Vec<CellPos> {
    let rows = store.sheets[SHEET].cells.row_count();
    let all = (0..rows).flat_map(|row| (0..COLUMNS).map(move |column| (row, column)));
    let missing = all.filter(|&place| !is_loaded(store, place));
    missing.map(|(row, column)| at(row, column)).collect()
}

/// A removed row brings one in at the end that nobody has loaded yet.
fn load_blanks(store: &mut CellStore) {
    let places = places_to_come(store);
    if !places.is_empty() {
        let blanks = block(
            places.len(),
            1,
            &vec![Content::Blank; places.len()],
            Some(0),
        );
        let rest = ScatteredCells::new(places, blanks).unwrap();
        arrive(store, WrittenCells::Scattered(&rest));
    }
}

/// Rows as the source has them after all edits, for the cells that aren't loaded.
fn load_the_rest(store: &mut CellStore, source: &CellStore) {
    let places = places_to_come(store);
    if places.is_empty() {
        return;
    }

    let whole = BlockParts::ContentAndStyles;
    let rest = source.scattered_before(SHEET, places, whole).unwrap();
    arrive(store, WrittenCells::Scattered(&rest));
}

/// Without a formula that could read itself: one that has waited for rows goes on waiting then, in
/// today's loading too.
const CONTENTS_WITHOUT_CIRCLES: [Content; 6] = [
    Content::Blank,
    Content::Number(1.0),
    Content::Number(2.5),
    Content::Text("a"),
    Content::Bool(true),
    Content::Formula("=SEQUENCE(2,2)"),
];

fn random_edit(random: &mut Random) -> Change {
    match random.below(6) {
        0 => {
            let first = (random.below(ROWS), random.below(COLUMNS));
            let rows = 1 + random.below(ROWS - first.0);
            let style = u32::try_from(1 + random.below(4)).unwrap();
            cells(first, formats(rows, 1, style))
        }
        1 => {
            let first = u32::try_from(random.below(4)).unwrap();
            let lines = Lines::new(Axis::Row, first, 1).unwrap();
            let shift = if random.below(2) == 0 {
                LineShift::Insert(lines)
            } else {
                LineShift::Remove(lines)
            };
            Change::Move(MoveChange::Shift {
                sheet: SheetId::new("s1").unwrap(),
                shift: Shift::Lines(shift),
            })
        }
        kind => {
            let first = (random.below(ROWS), random.below(COLUMNS));
            let rows = 1 + random.below(ROWS - first.0);
            let columns = 1 + random.below(COLUMNS - first.1);
            if kind == 2 {
                let last = (first.0 + rows - 1, first.1 + columns - 1);
                return Change::Cells(CellChange::ClearCells(area(first, last)));
            }

            let contents: Vec<_> = (0..rows * columns)
                .map(|_| CONTENTS_WITHOUT_CIRCLES[random.below(CONTENTS_WITHOUT_CIRCLES.len())])
                .collect();
            let style = (random.below(3) == 0).then(|| u32::try_from(random.below(4)).unwrap());
            cells(first, block(rows, columns, &contents, style))
        }
    }
}

fn add_total(store: &mut CellStore) {
    let report = store.add_sheet(1, 1);
    store.set_sheet_name(report, "s2", "Report");
    store.set_formula(report, 0, 0, "=SUM(Data!A:E)", 0);
    store.recompute(report);
}

fn total(store: &CellStore) -> (u8, f64, Option<String>) {
    let cell = store.get_cell(1, 0, 0);
    (cell.kind(), cell.num(), cell.string())
}

#[test]
fn rows_that_come_after_the_edits_end_as_if_they_had_always_been_there() {
    let mut random = Random(11);
    let mut half_known = 0;
    for round in 0..400 {
        let mut all = loaded();
        let mut late = store(Some(100));
        add_total(&mut all);
        add_total(&mut late);
        let (rows, columns) = (1 + random.below(ROWS), 1 + random.below(COLUMNS));
        let first_page = area((0, 0), (rows - 1, columns - 1)).area;
        let whole = BlockParts::ContentAndStyles;
        let page = all.block_before(SHEET, first_page, whole).unwrap();
        arrive(&mut late, WrittenCells::Block(first_page, &page));

        let mut edits = Vec::new();
        for _ in 0..4 {
            let edit = [random_edit(&mut random)];
            // A sheet with a source ends where its source does, also after a row is removed.
            match late.make_confirmed(&edit).map(drop) {
                Ok(()) => {}
                Err(ChangeRefusal::OutsideSheet(_)) => continue,
                Err(refused) => panic!("round {round}: {refused:?}"),
            }
            all.make_confirmed(&edit).unwrap();
            edits.extend(edit);
        }
        half_known += usize::from((0..ROWS).any(|row| !is_loaded(&late, (row, 0))));

        load_blanks(&mut all);
        load_the_rest(&mut late, &all);
        let pairs = seen(&late).into_iter().zip(seen(&all));
        let differ: Vec<_> = pairs.filter(|(late, all)| late != all).collect();
        assert!(
            differ.is_empty(),
            "round {round}, {rows} rows and {columns} columns first: {differ:#?} after {edits:?}"
        );
        assert_eq!(total(&late), total(&all), "round {round} after {edits:?}");
        assert!(unsaved(&late).is_empty(), "round {round}");
    }
    assert!(
        half_known > 100,
        "only {half_known} rounds had rows to come"
    );
}

/// A list may name a place twice: the last one counts, and the mark goes back to the first save.
#[test]
fn a_place_named_twice_in_one_list_goes_back_to_its_first_mark() {
    let mut store = loaded();
    let mine = store.make_own(&[cells((1, 1), number(1.0, None))]).unwrap();
    let before = seen(&store);

    let contents = [Content::Number(8.0), Content::Number(9.0)];
    let twice = vec![at(1, 1), at(1, 1)];
    let list = ScatteredCells::new(twice, block(2, 1, &contents, None)).unwrap();
    let edit = [Change::Cells(CellChange::ScatteredCells {
        sheet: SheetId::new("s1").unwrap(),
        cells: list,
    })];

    let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
    steps.make_own(&edit).unwrap();
    assert_eq!(steps.store().get_cell(0, 1, 1).num(), 9.0);
    steps.take_back_to(0);
    steps.finish().unwrap();

    assert_eq!(seen(&store), before);
    store.acknowledge_revision(mine.revision);
    assert!(unsaved(&store).is_empty());
}

/// The app saves my edit, and then the cell has to count as saved.
#[test]
fn somebody_elses_write_leaves_my_cell_waiting_for_my_own_save() {
    for (name, theirs) in [("format", colour(7)), ("content", number(2.0, None))] {
        let mut store = loaded();
        let mine = store.make_own(&[cells((1, 1), number(1.0, None))]).unwrap();
        store.make_confirmed(&[cells((1, 1), theirs)]).unwrap();
        assert_eq!(unsaved(&store), [(1, 1)].into(), "after his {name}");

        store.acknowledge_revision(mine.revision);
        assert_eq!(unsaved(&store), [].into(), "once I saved after his {name}");
    }
}

/// One mark for a cell can't tell which of the two waits, and a mark too many loses nothing.
#[test]
fn my_format_goes_on_waiting_under_somebody_elses_content() {
    let mut store = loaded();
    store.make_own(&[cells((1, 1), colour(7))]).unwrap();
    store
        .make_confirmed(&[cells((1, 1), number(2.0, None))])
        .unwrap();

    assert_eq!(store.get_cell(0, 1, 1).num(), 2.0);
    assert_eq!(store.cell_style_id(0, 1, 1), 7);
    assert_eq!(unsaved(&store), [(1, 1)].into());
}

#[test]
fn a_whole_cell_from_somebody_else_is_saved() {
    let mut store = loaded();
    store
        .make_own(&[cells((1, 1), number(1.0, Some(7)))])
        .unwrap();
    store
        .make_confirmed(&[cells((1, 1), number(2.0, Some(3)))])
        .unwrap();
    assert_eq!(unsaved(&store), [].into());
}

/// The edit goes on without the part, so nothing else brings the marks back.
#[test]
fn a_part_that_is_taken_back_leaves_the_marks_as_they_were() {
    for (name, write) in [("format", colour(7)), ("content", number(3.0, None))] {
        let mut store = loaded();
        let mine = store.make_own(&[cells((0, 0), number(1.0, None))]).unwrap();
        let before = seen(&store);

        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        for place in [(0, 0), (1, 1)] {
            steps.make_own(&[cells(place, write.clone())]).unwrap();
        }
        steps.take_back_to(0);
        steps.finish().unwrap();

        assert_eq!(seen(&store), before, "{name}");
        assert_eq!(unsaved(&store), [(0, 0)].into(), "{name}");
        store.acknowledge_revision(mine.revision);
        assert_eq!(unsaved(&store), [].into(), "{name}");
    }
}

/// Nothing waits any more when the second write comes, but it did before the edit.
#[test]
fn my_only_waiting_cell_waits_again_when_the_edit_that_saved_it_is_taken_back() {
    let theirs = cells((0, 0), number(2.0, Some(7)));
    let next = cells((1, 1), number(3.0, Some(7)));
    let in_one_step = vec![vec![theirs.clone(), next.clone()]];
    for edits in [in_one_step, vec![vec![theirs], vec![next]]] {
        let mut store = loaded();
        let mine = store.make_own(&[cells((0, 0), number(1.0, None))]).unwrap();
        let before = seen(&store);

        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        for edit in &edits {
            steps.make_confirmed(edit).unwrap();
        }
        steps.take_back_to(0);
        steps.finish().unwrap();

        assert_eq!(seen(&store), before);
        assert_eq!(unsaved(&store), [(0, 0)].into());
        store.acknowledge_revision(mine.revision);
        assert_eq!(unsaved(&store), [].into());
    }
}

/// The second write of the same cell finds the mark of the first one.
#[test]
fn a_part_that_is_taken_back_leaves_a_saved_sheet_saved() {
    let mut store = loaded();
    let before = seen(&store);

    let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
    for place in [(0, 0), (1, 1), (0, 0)] {
        steps.make_own(&[cells(place, number(3.0, None))]).unwrap();
    }
    steps.take_back_to(0);
    steps.finish().unwrap();

    assert_eq!(seen(&store), before);
    assert_eq!(unsaved(&store), [].into());
}
