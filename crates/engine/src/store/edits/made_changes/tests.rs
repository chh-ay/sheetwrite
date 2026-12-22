use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellOffset, CellSource, Change,
    ChangeRefusal, NewFormula, NoRoom, SheetArea, SheetId, Undo,
};

use crate::store::CellStore;

const ROWS: usize = 9;
const COLUMNS: usize = 5;

/// Repeats for the same seed.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % end
    }
}

fn index(number: usize) -> u32 {
    u32::try_from(number).unwrap()
}

fn at(row: usize, column: usize) -> CellPos {
    CellPos {
        row: Row::new(index(row)).unwrap(),
        col: Col::new(index(column)).unwrap(),
    }
}

fn sheet_id() -> SheetId {
    SheetId::new("s1").unwrap()
}

fn area(first: (usize, usize), last: (usize, usize)) -> SheetArea {
    SheetArea {
        sheet_id: sheet_id(),
        area: Area::new(at(first.0, first.1), at(last.0, last.1)),
    }
}

/// `unsaved_max` makes a sheet with a data source, on which nothing is loaded.
fn store(unsaved_max: Option<usize>) -> CellStore {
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

fn load_all(store: &mut CellStore) {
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
fn seen(store: &CellStore) -> Vec<String> {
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
enum Content {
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

fn block(rows: usize, columns: usize, contents: &[Content], style: Option<u32>) -> CellBlock {
    let size = BlockSize::new(index(rows), index(columns)).unwrap();
    let parts = match style {
        None => BlockParts::Content,
        Some(_) => BlockParts::ContentAndStyles,
    };
    let mut built = CellBlockBuilder::new(size, parts).unwrap();

    for (place, content) in contents.iter().enumerate() {
        let offset = CellOffset {
            row: index(place / columns),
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

fn cells(first: (usize, usize), block: CellBlock) -> Change {
    Change::Cells {
        sheet: sheet_id(),
        first: at(first.0, first.1),
        block: Box::new(block),
    }
}

/// Makes the change to `store` with one call for each cell.
fn make_by_cell(
    store: &mut CellStore,
    first: (usize, usize),
    columns: usize,
    random: &RandomWrite,
) {
    for (place, content) in random.contents.iter().enumerate() {
        let (row, column) = (first.0 + place / columns, first.1 + place % columns);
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
fn random_change(random: &mut Random, by_cell: &mut CellStore) -> Change {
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
        return Change::ClearCells(area(first, last));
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
                let changes = (0..=random.below(3))
                    .map(|_| random_change(&mut random, &mut by_cell))
                    .collect();
                by_cell.commit_sources();

                undos.push(store.make_changes(changes).unwrap());
                assert_eq!(seen(&store), seen(&by_cell), "round {round}");
                states.push(seen(&store));
            }

            // All the way back, forth, and back again.
            for _ in 0..2 {
                for step in (0..undos.len()).rev() {
                    undos[step] = take_back(&mut store, &undos[step]);
                    assert_eq!(seen(&store), states[step], "undo, round {round}");
                }
                for step in 0..undos.len() {
                    undos[step] = take_back(&mut store, &undos[step]);
                    assert_eq!(seen(&store), states[step + 1], "redo, round {round}");
                }
            }
        }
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
    store.make_changes(undo.changes().to_vec()).unwrap()
}

#[test]
fn an_undo_brings_back_what_is_there_now_and_not_what_the_edit_saw() {
    let mut store = store(None);
    let one = |number| block(1, 1, &[Content::Number(number)], None);
    let undo = store.make_changes(vec![cells((0, 0), one(1.0))]).unwrap();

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
            store(None),
            cells((ROWS - 1, 0), two.clone()),
            ChangeRefusal::OutsideSheet(area((ROWS - 1, 0), (ROWS, 0))),
        ),
        (
            store(None),
            Change::ClearCells(elsewhere.clone()),
            ChangeRefusal::NoSuchSheet(elsewhere.sheet_id),
        ),
        (
            paged,
            cells((4, 0), two),
            ChangeRefusal::NoRoom(NoRoom::UnsavedCells { count_max: 3 }),
        ),
    ] {
        let before = seen(&store);
        let outcome = store.make_changes(vec![good.clone(), bad]);
        assert_eq!(outcome.err(), Some(refusal));
        assert_eq!(seen(&store), before);
    }
}

/// Such as after a write over cells that nobody has scrolled to.
#[test]
fn cells_that_were_not_loaded_are_not_loaded_after_the_undo() {
    let mut store = store(Some(0));
    let before = seen(&store);
    let write = block(2, 1, &[Content::Number(1.0), Content::Text("a")], None);

    let undo = store.make_changes(vec![cells((3, 3), write)]).unwrap();
    assert_eq!(store.get_cell(0, 3, 3).num(), 1.0);
    let redo = take_back(&mut store, &undo);
    assert_eq!(seen(&store), before);
    assert!(store.paged_dirty_coordinates(0).is_empty());

    take_back(&mut store, &redo);
    assert_eq!(store.get_cell(0, 4, 3).string().as_deref(), Some("a"));
}

/// The sheet has as many unsaved cells as it can hold, and a clear of whole
/// columns names more cells than that.
#[test]
fn a_clear_needs_room_only_for_filled_cells() {
    let mut store = store(Some(2));
    load_all(&mut store);

    let undo = store
        .make_changes(vec![Change::ClearCells(area(
            (0, 0),
            (ROWS - 1, COLUMNS - 1),
        ))])
        .unwrap();
    assert_eq!(store.paged_dirty_coordinates(0).len(), 4);
    take_back(&mut store, &undo);
    assert_eq!(
        store.get_cell(0, 1, 1).string().as_deref(),
        Some("from the file")
    );
}
