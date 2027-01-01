use sheetwrite_base::{Area, Axis, CellPos, Col, LineMove, LineShift, Lines, Row, Shift};
use sheetwrite_document::{
    BlockCells, BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellChange, CellOffset,
    CellSource, Change, ChangeRefusal, MoveChange, NewFormula, NoRoom, ScatteredCells, SheetArea,
    SheetId, Undo,
};

use crate::sheet_handle::SheetHandle;
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::CellStore;

pub(in crate::store) const ROWS: usize = 9;
pub(in crate::store) const COLUMNS: usize = 5;
/// Of Excel's sheet.
pub(in crate::store) const LAST_ROW: usize = 1_048_575;
pub(in crate::store) const LAST_COLUMN: usize = 16_383;

/// Repeats for the same seed.
pub(in crate::store) struct Random(pub(in crate::store) u64);

impl Random {
    pub(in crate::store) fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % end
    }
}

pub(in crate::store) fn index(number: usize) -> u32 {
    u32::try_from(number).unwrap()
}

pub(crate) fn at(row: usize, column: usize) -> CellPos {
    CellPos {
        row: Row::new(index(row)).unwrap(),
        col: Col::new(index(column)).unwrap(),
    }
}

fn sheet_id() -> SheetId {
    SheetId::new("s1").unwrap()
}

pub(in crate::store) fn area(first: (usize, usize), last: (usize, usize)) -> SheetArea {
    SheetArea {
        sheet_id: sheet_id(),
        area: Area::new(at(first.0, first.1), at(last.0, last.1)),
    }
}

/// `unsaved_max` makes a sheet with a data source, on which nothing is loaded.
pub(in crate::store) fn store(unsaved_max: Option<usize>) -> CellStore {
    let mut store = CellStore::new();
    let sheet = match unsaved_max {
        None => store.add_sheet(COLUMNS, ROWS),
        Some(count) => store
            .new_paged_sheet(COLUMNS, ROWS, 0, 1 << 20, count)
            .unwrap(),
    };
    store.set_sheet_name(sheet, "s1", "Data");
    store
}

pub(in crate::store) fn load_all(store: &mut CellStore) {
    store.begin_page_load();
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            store.clear_cell(0, row, column, 0);
        }
    }
    store.set_number(0, 0, 0, 5.0, 0);
    store.set_string(0, 1, 1, "from the file", 0);
    store.commit_sources();
}

/// What someone can see of each cell: its content, result, style, and whether
/// it is loaded.
pub(in crate::store) fn seen(store: &CellStore) -> Vec<String> {
    let places = (0..ROWS).flat_map(|row| (0..COLUMNS).map(move |column| (row, column)));
    places
        .map(|(row, column)| {
            let cell = store.get_cell(0, row, column);
            format!(
                "{row},{column}: {:?} {} {} {:?} style {}",
                store.formula_source(0, row, column),
                cell.kind(),
                cell.num(),
                cell.string(),
                cell.style()
            )
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Content {
    Blank,
    Number(f64),
    Text(&'static str),
    Bool(bool),
    Formula(&'static str),
}

const CONTENTS: [Content; 9] = [
    Content::Blank,
    Content::Number(1.0),
    Content::Number(2.5),
    Content::Text("a"),
    Content::Text("b"),
    Content::Bool(true),
    Content::Formula("=A1+1"),
    Content::Formula("=SUM(A:A)"),
    Content::Formula("=SEQUENCE(2,2)"),
];

pub(crate) fn block(
    rows: usize,
    columns: usize,
    contents: &[Content],
    style: Option<u32>,
) -> CellBlock {
    let size = BlockSize::new(index(rows), index(columns)).unwrap();
    let parts = match style {
        None => BlockParts::Content,
        Some(_) => BlockParts::ContentAndStyles,
    };
    let mut built = CellBlockBuilder::new(size, parts).unwrap();

    for (place, content) in contents.iter().enumerate() {
        let offset = CellOffset {
            row: index(place.div_euclid(columns)),
            column: index(place % columns),
        };
        let source = match content {
            Content::Blank => CellSource::Blank,
            Content::Number(number) => CellSource::Number(*number),
            Content::Text(text) => CellSource::Text(built.add_text(text).unwrap()),
            Content::Bool(is_true) => CellSource::Bool(*is_true),
            Content::Formula(text) => {
                let text_id = built.add_text(text).unwrap();
                let formula = NewFormula {
                    text: text_id,
                    held_spill: None,
                    saved: None,
                };
                CellSource::Formula(built.add_formula(formula).unwrap())
            }
        };
        built.set_content(offset, source).unwrap();
        if let Some(number) = style {
            built.set_style(offset, number).unwrap();
        }
    }

    built.finish()
}

pub(crate) fn cells(first: (usize, usize), block: CellBlock) -> Change {
    let write = CellChange::Block {
        sheet: sheet_id(),
        cells: BlockCells::at(at(first.0, first.1), block).unwrap(),
    };
    write.into()
}

/// Makes the change to `store` with one call for each cell.
fn make_by_cell(
    store: &mut CellStore,
    first: (usize, usize),
    columns: usize,
    random: &RandomWrite,
) {
    for (place, content) in random.contents.iter().enumerate() {
        let (row, column) = (
            first.0 + place.div_euclid(columns),
            first.1 + place % columns,
        );
        let style = random
            .style
            .unwrap_or_else(|| store.cell_style_id(0, row, column));

        match content {
            Content::Blank => store.clear_cell(0, row, column, style),
            Content::Number(number) => store.set_number(0, row, column, *number, style),
            Content::Text(text) => store.set_string(0, row, column, text, style),
            Content::Bool(is_true) => store.set_bool(0, row, column, *is_true, style),
            Content::Formula(text) => {
                store.set_formula(0, row, column, text, style);
            }
        }
    }
}

struct RandomWrite {
    contents: Vec<Content>,
    style: Option<u32>,
}

/// A random change, made to `by_cell` one cell at a time.
pub(in crate::store) fn random_change(random: &mut Random, by_cell: &mut CellStore) -> Change {
    let first = (random.below(ROWS), random.below(COLUMNS));
    let rows = 1 + random.below(ROWS - first.0);
    let columns = 1 + random.below(COLUMNS - first.1);

    if random.below(4) == 0 {
        let last = (first.0 + rows - 1, first.1 + columns - 1);
        for row in first.0..=last.0 {
            for column in first.1..=last.1 {
                let style = by_cell.cell_style_id(0, row, column);
                by_cell.clear_cell(0, row, column, style);
            }
        }
        return Change::Cells(CellChange::ClearCells(area(first, last)));
    }

    let write = RandomWrite {
        contents: (0..rows * columns)
            .map(|_| CONTENTS[random.below(CONTENTS.len())])
            .collect(),
        style: (random.below(3) == 0).then(|| index(random.below(4))),
    };
    make_by_cell(by_cell, first, columns, &write);
    cells(first, block(rows, columns, &write.contents, write.style))
}

#[test]
fn changes_do_what_single_writes_do_and_undo_and_redo_lead_back_and_forth() {
    for unsaved_max in [None, Some(0)] {
        let mut random = Random(11);

        for round in 0..400 {
            let mut store = store(unsaved_max);
            let mut by_cell = store_with_same_start(unsaved_max, &mut store);
            let mut undos = Vec::new();
            let mut states = vec![seen(&store)];

            for _ in 0..4 {
                by_cell.begin_mutation();
                let changes: Vec<_> = (0..=random.below(3))
                    .map(|_| random_change(&mut random, &mut by_cell))
                    .collect();
                by_cell.commit_sources();

                undos.push(store.make_own(&changes).unwrap().undo);
                assert_eq!(seen(&store), seen(&by_cell), "round {round}");
                states.push(seen(&store));
            }

            // All the way back, forth, and back again.
            for _ in 0..2 {
                go_back_and_forth(&mut store, &mut undos, &states);
            }
        }
    }
}

/// `states` has what is seen before the first change and after each.
fn go_back_and_forth(store: &mut CellStore, undos: &mut [Undo], states: &[Vec<String>]) {
    for (undo, before) in undos.iter_mut().zip(&states[..states.len() - 1]).rev() {
        *undo = take_back(store, undo);
        assert_eq!(&seen(store), before, "undo");
    }
    for (redo, after) in undos.iter_mut().zip(&states[1..]) {
        *redo = take_back(store, redo);
        assert_eq!(&seen(store), after, "redo");
    }
}

fn store_with_same_start(unsaved_max: Option<usize>, one: &mut CellStore) -> CellStore {
    let mut other = store(unsaved_max);
    if unsaved_max.is_some() {
        load_all(one);
        load_all(&mut other);
    }

    other
}

/// Makes the undo, and gives what takes that back again.
fn take_back(store: &mut CellStore, undo: &Undo) -> Undo {
    store.make_undo(undo).unwrap().undo
}

#[test]
fn an_undo_brings_back_what_is_there_now_and_not_what_the_edit_saw() {
    let mut store = store(None);
    let one = |number| block(1, 1, &[Content::Number(number)], None);
    let undo = store.make_own(&[cells((0, 0), one(1.0))]).unwrap().undo;

    // Someone else writes the cell in between.
    store.set_number(0, 0, 0, 7.0, 0);
    let redo = take_back(&mut store, &undo);
    assert_eq!(store.get_cell(0, 0, 0).string(), None);
    take_back(&mut store, &redo);
    assert_eq!(store.get_cell(0, 0, 0).num(), 7.0);
}

#[test]
fn a_refused_list_changes_nothing() {
    let two = block(2, 1, &[Content::Number(1.0), Content::Number(2.0)], None);
    let good = cells((0, 0), two.clone());
    let elsewhere = SheetArea {
        sheet_id: SheetId::new("gone").unwrap(),
        ..area((0, 0), (0, 0))
    };
    let mut paged = store(Some(3));
    load_all(&mut paged);

    for (mut store, bad, refusal) in [
        (
            // A sheet with a data source is as large as its source.
            store(Some(3)),
            cells((ROWS - 1, 0), two.clone()),
            ChangeRefusal::OutsideSheet(area((ROWS - 1, 0), (ROWS, 0))),
        ),
        (
            store(None),
            Change::Cells(CellChange::ScatteredCells {
                sheet: sheet_id(),
                cells: ScatteredCells::new(vec![at(0, LAST_COLUMN), at(LAST_ROW, 0)], two.clone())
                    .unwrap(),
            }),
            ChangeRefusal::NoRoom(NoRoom::FarCell),
        ),
        (
            store(None),
            Change::Cells(CellChange::ClearCells(elsewhere.clone())),
            ChangeRefusal::NoSuchSheet(elsewhere.sheet_id),
        ),
        (
            paged,
            cells((4, 0), two),
            ChangeRefusal::NoRoom(NoRoom::UnsavedCells { count_max: 3 }),
        ),
    ] {
        let before = seen(&store);
        let outcome = store.make_own(&[good.clone(), bad]);
        assert_eq!(outcome.map(|made| made.revision).err(), Some(refusal));
        assert_eq!(seen(&store), before);
    }
}

#[test]
fn a_sheet_grows_for_a_write_and_shows_the_same_when_it_is_taken_back() {
    let mut store = store(None);
    for (row, formula) in ["=SUM(A:A)", "=A1048576", "=COUNTBLANK(A:A)", "=ROWS(A:A)"]
        .into_iter()
        .enumerate()
    {
        store.set_formula(0, row, 1, formula, 0);
    }
    store.commit_sources();
    let shown = |store: &CellStore| [0, 1, 2, 3].map(|row| store.get_cell(0, row, 1).num());
    let before = shown(&store);
    assert_eq!(before, [0.0, 0.0, 1_048_576.0, 1_048_576.0]);

    let seven = block(1, 1, &[Content::Number(7.0)], None);
    let undo = store
        .make_confirmed(&[cells((LAST_ROW, 0), seven)])
        .unwrap()
        .undo;
    let after = [7.0, 7.0, 1_048_575.0, 1_048_576.0];
    assert_eq!(shown(&store), after);

    let redo = take_back(&mut store, &undo);
    assert_eq!(shown(&store), before);
    take_back(&mut store, &redo);
    assert_eq!(shown(&store), after);
}

/// Somebody whose sheet stores more rows can send such a clear.
#[test]
fn a_clear_past_the_stored_cells_is_undone() {
    let mut store = store(None);
    store.set_number(0, ROWS - 1, 0, 7.0, 0);
    let before = seen(&store);

    let clear = Change::Cells(CellChange::ClearCells(area((ROWS - 1, 0), (ROWS, 0))));
    let undo = store.make_own(&[clear]).unwrap().undo;
    assert_ne!(seen(&store), before);
    take_back(&mut store, &undo);
    assert_eq!(seen(&store), before);
}

/// Such as after a write over cells that nobody has scrolled to.
#[test]
fn cells_that_were_not_loaded_are_not_loaded_after_the_undo() {
    let mut store = store(Some(0));
    let before = seen(&store);
    let write = block(2, 1, &[Content::Number(1.0), Content::Text("a")], None);

    let undo = store.make_own(&[cells((3, 3), write)]).unwrap().undo;
    assert_eq!(store.get_cell(0, 3, 3).num(), 1.0);
    let redo = take_back(&mut store, &undo);
    assert_eq!(seen(&store), before);
    assert!(store.unsaved_cells(SheetHandle::from_raw(0)).is_empty());

    take_back(&mut store, &redo);
    assert_eq!(store.get_cell(0, 4, 3).string().as_deref(), Some("a"));
}

/// The cells that the write meets go back to other places than it names.
#[test]
fn moved_cells_that_were_not_loaded_are_not_loaded_after_the_way_back() {
    let lines = |axis, first, count| Lines::new(axis, first, count).unwrap();
    let moves = [
        LineShift::Insert(lines(Axis::Row, 1, 2)),
        LineShift::Remove(lines(Axis::Row, 1, 2)),
        LineShift::Insert(lines(Axis::Column, 1, 1)),
        LineShift::Remove(lines(Axis::Column, 1, 1)),
        LineShift::Move(LineMove::new(lines(Axis::Row, 1, 2), 4).unwrap()),
    ];
    for shift in moves {
        let moved = Change::Move(MoveChange::Shift {
            sheet: sheet_id(),
            shift: Shift::Lines(shift),
        });
        let write = block(2, 1, &[Content::Number(1.0), Content::Text("a")], None);
        let clear = Change::Cells(CellChange::ClearCells(area((5, 0), (6, 3))));
        let edit = [moved, cells((5, 2), write), clear];

        let mut store = store(Some(100));
        store.begin_page_load();
        for (row, column) in (0..5).flat_map(|row| (0..COLUMNS).map(move |column| (row, column))) {
            store.set_number(0, row, column, 7.0, 0);
        }
        store.commit_sources();
        let before = seen(&store);

        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        steps.make_confirmed(&edit).unwrap();
        steps.take_back();
        assert_eq!(seen(&store), before, "taken back after {shift:?}");
        assert!(store.unsaved_cells(SheetHandle::from_raw(0)).is_empty());

        let undo = store.make_confirmed(&edit).unwrap().undo;
        assert_ne!(seen(&store), before);
        take_back(&mut store, &undo);
        assert_eq!(seen(&store), before, "undone after {shift:?}");
    }
}

/// The sheet has as many unsaved cells as it can hold, and a clear of whole
/// columns names more cells than that.
#[test]
fn a_clear_needs_room_only_for_filled_cells() {
    let mut store = store(Some(2));
    load_all(&mut store);

    let undo = store
        .make_own(&[Change::Cells(CellChange::ClearCells(area(
            (0, 0),
            (ROWS - 1, COLUMNS - 1),
        )))])
        .unwrap()
        .undo;
    assert_eq!(store.unsaved_cells(SheetHandle::from_raw(0)).len(), 2);
    take_back(&mut store, &undo);
    assert_eq!(
        store.get_cell(0, 1, 1).string().as_deref(),
        Some("from the file")
    );
}

/// A data source names one number when it has saved, whatever the list did.
#[test]
fn a_list_is_saved_as_one() {
    let mut store = store(Some(9));
    load_all(&mut store);
    let two = |number| {
        let content = Content::Number(number);
        block(2, 1, &[content, content], None)
    };

    let changes = [
        cells((3, 1), two(1.0)),
        cells((4, 1), two(2.0)),
        Change::Cells(CellChange::ClearCells(area((0, 0), (0, 1)))),
    ];
    let made = store.make_own(&changes).unwrap();
    assert_eq!(store.unsaved_cells(SheetHandle::from_raw(0)).len(), 4);

    store.acknowledge_revision(made.revision);
    assert!(store.unsaved_cells(SheetHandle::from_raw(0)).is_empty());
}

fn colour(number: u32) -> CellBlock {
    let size = BlockSize::new(1, 1).unwrap();
    let mut built = CellBlockBuilder::new(size, BlockParts::Styles).unwrap();
    let first = CellOffset { row: 0, column: 0 };
    built.set_style(first, number).unwrap();
    built.finish()
}

/// It would be saved as a blank over what the source has.
#[test]
fn a_cell_that_is_not_loaded_gets_no_colour() {
    let number = block(1, 1, &[Content::Number(1.0)], None);
    let scattered = Change::Cells(CellChange::ScatteredCells {
        sheet: sheet_id(),
        cells: ScatteredCells::new(vec![at(1, 1)], colour(7)).unwrap(),
    });

    for changes in [
        vec![cells((1, 1), colour(7))],
        vec![scattered],
        vec![cells((1, 1), number), cells((1, 1), colour(7))],
    ] {
        let mut store = store(Some(100));
        let before = seen(&store);
        let refused = store.make_own(&changes).map(|made| made.revision);
        let not_loaded = ChangeRefusal::NotLoaded(area((1, 1), (1, 1)));
        assert_eq!(refused, Err(not_loaded));
        assert_eq!(seen(&store), before);
        assert!(store.unsaved_cells(SheetHandle::from_raw(0)).is_empty());

        load_all(&mut store);
        let undo = store.make_own(&changes).unwrap().undo;
        assert_eq!(store.cell_style_id(0, 1, 1), 7);
        take_back(&mut store, &undo);
        let text = store.get_cell(0, 1, 1).string();
        assert_eq!(text.as_deref(), Some("from the file"));
        assert_eq!(store.cell_style_id(0, 1, 1), 0);
    }
}

/// An undo of colours must not bring back a number that someone else replaced.
#[test]
fn an_undo_leaves_the_parts_alone_that_the_change_did_not_write() {
    let mut store = store(None);
    store.set_number(0, 0, 0, 1.0, 3);
    let undo = store.make_own(&[cells((0, 0), colour(7))]).unwrap().undo;
    assert_eq!(store.cell_style_id(0, 0, 0), 7);
    store.set_number(0, 0, 0, 2.0, 7);
    take_back(&mut store, &undo);
    assert_eq!(
        (store.get_cell(0, 0, 0).num(), store.cell_style_id(0, 0, 0)),
        (2.0, 3)
    );
}

#[test]
fn formulas_are_counted_before_the_first_is_written() {
    let mut store = store(None);
    let count_max = usize::try_from(u32::MAX).unwrap();
    assert!(store.formula_slots.can_allocate_all(count_max));

    store.set_formula(0, 0, 0, "=1", 0);
    assert!(store.formula_slots.can_allocate_all(count_max - 1));
    assert!(!store.formula_slots.can_allocate_all(count_max));
}
