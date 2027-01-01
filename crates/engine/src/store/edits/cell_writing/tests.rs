use std::collections::BTreeSet;

use sheetwrite_base::Area;
use sheetwrite_document::{
    BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellOffset, CellSource, ScatteredCells,
    SheetId,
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
