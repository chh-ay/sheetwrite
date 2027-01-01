use std::collections::BTreeSet;

use sheetwrite_document::MadeBy;

use super::*;
use crate::store::edits::made_changes::tests::{index, Random};

const ROWS: usize = 9;
const COLUMNS: usize = 6;

/// Sheets as plain sets of unsaved cells, which every step rewrites whole.
#[derive(Clone)]
struct Model {
    rows: usize,
    columns: usize,
    unsaved: BTreeSet<(usize, usize)>,
}

impl Model {
    fn shift(&mut self, is_column: bool, new_place: impl Fn(usize) -> Option<usize>) {
        let moved = self.unsaved.iter().filter_map(|&(row, column)| {
            Some(if is_column {
                (row, new_place(column)?)
            } else {
                (new_place(row)?, column)
            })
        });
        self.unsaved = moved.collect();
    }
}

fn store_with_edits(random: &mut Random) -> (CellStore, Model) {
    let mut store = CellStore::new();
    let sheet = store
        .new_paged_sheet(COLUMNS, ROWS, 0, 1 << 20, 1_000)
        .unwrap();
    // Somebody who moves lines has all their cells.
    store.begin_page_load();
    for (row, column) in (0..ROWS).flat_map(|row| (0..COLUMNS).map(move |column| (row, column))) {
        store.clear_cell(sheet, row, column, 0);
    }
    store.commit_sources();

    let mut unsaved = BTreeSet::new();
    store.begin_mutation();
    for _ in 0..random.below(8) {
        let (row, column) = (random.below(ROWS), random.below(COLUMNS));
        store.set_number(sheet, row, column, 1.0, 0);
        unsaved.insert((row, column));
    }
    store.commit_sources();

    let model = Model {
        rows: ROWS,
        columns: COLUMNS,
        unsaved,
    };
    (store, model)
}

/// Adds a random step to `steps` and does it to the model.
fn random_step(random: &mut Random, model: &mut Model, steps: &mut Vec<u32>) {
    let (row, column) = (random.below(model.rows), random.below(model.columns));
    let is_column = random.below(2) == 1;
    let (line, length) = if is_column {
        (column, model.columns)
    } else {
        (row, model.rows)
    };
    let axis = u32::from(is_column);

    match random.below(5) {
        0 => {
            let last = [index(row), index(column)];
            steps.extend([CELLS, 0, last[0], last[1], 2, last[0], last[1], last[0], 0]);
            model.unsaved.extend([(row, column), (row, 0)]);
        }
        1 => {
            let size = (
                1 + random.below(model.rows - row),
                1 + random.below(model.columns - column),
            );
            steps.extend([
                AREA,
                0,
                index(row),
                index(column),
                index(size.0),
                index(size.1),
            ]);
            for below in 0..size.0 {
                model
                    .unsaved
                    .extend((0..size.1).map(|right| (row + below, column + right)));
            }
        }
        2 => {
            steps.extend([INSERT_LINES, 0, axis, index(line), 2]);
            model.shift(is_column, |at| Some(if at < line { at } else { at + 2 }));
            *(if is_column {
                &mut model.columns
            } else {
                &mut model.rows
            }) += 2;
        }
        3 if length > 2 => {
            steps.extend([REMOVE_LINES, 0, axis, index(line), 1]);
            model.shift(is_column, |at| match at.cmp(&line) {
                std::cmp::Ordering::Less => Some(at),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(at - 1),
            });
            *(if is_column {
                &mut model.columns
            } else {
                &mut model.rows
            }) -= 1;
        }
        _ => {
            // The first line goes to `line`. It and all it passes are written again.
            steps.extend([MOVE_LINES, 0, axis, 0, 1, index(line)]);
            let across = if is_column { model.rows } else { model.columns };
            // A move onto its own place writes nothing.
            let rewritten = if line == 0 { 0..0 } else { 0..line + 1 };
            let moved = rewritten.flat_map(|at| (0..across).map(move |other| (at, other)));
            let as_place = |(at, other)| if is_column { (other, at) } else { (at, other) };
            model.unsaved.extend(moved.map(as_place));
        }
    }
}

/// The engine moves lines and counts them in different places, so both are compared.
#[test]
fn moved_lines_leave_as_many_unsaved_cells_as_planned() {
    let mut random = Random(5);
    for round in 0..600 {
        let (mut store, _) = store_with_edits(&mut random);
        let is_column = random.below(2) == 1;
        let length = if is_column { COLUMNS } else { ROWS };
        let count = 1 + random.below(2);
        let (from, to) = (
            random.below(length - count + 1),
            random.below(length - count + 1),
        );
        let lines = [from, count, to].map(index);
        let steps = [&[MOVE_LINES, 0, u32::from(is_column)][..], &lines].concat();
        let planned = (0..=ROWS * COLUMNS)
            .find(|&count_max| store.planned_room(&steps, count_max) == PlannedRoom::Fits);
        let before = store.unsaved_cells(SheetHandle::from_raw(0)).len();

        store.begin_mutation();
        let status = if is_column {
            store.move_cols(0, from, count, to, MadeBy::ThisPerson)
        } else {
            store.move_rows(0, from, count, to, MadeBy::ThisPerson)
        };
        store.commit_sources();

        assert_eq!(status, 0, "round {round}");
        let unsaved_count = store.unsaved_cells(SheetHandle::from_raw(0)).len();
        // A move that adds none fits under any limit.
        let least = if unsaved_count > before {
            unsaved_count
        } else {
            0
        };
        assert_eq!(planned, Some(least), "round {round}: {steps:?}");
    }
}

#[test]
fn the_count_is_that_of_cells_followed_one_by_one() {
    let mut random = Random(77);
    for round in 0..4_000 {
        let (store, mut model) = store_with_edits(&mut random);
        let mut steps = Vec::new();
        let mut most = model.unsaved.len();
        for _ in 0..1 + random.below(6) {
            random_step(&mut random, &mut model, &mut steps);
            most = most.max(model.unsaved.len());
        }

        let fits = store.planned_room(&steps, most);
        assert_eq!(fits, PlannedRoom::Fits, "round {round}: {steps:?}");
        // One fewer is too few, unless the store had them all before.
        let one_fewer = store.planned_room(&steps, most.saturating_sub(1));
        let before = store.unsaved_cells(SheetHandle::from_raw(0)).len();
        if most > before {
            let too_many = PlannedRoom::TooMany {
                unsaved_count: most,
            };
            assert_eq!(one_fewer, too_many, "round {round}: {steps:?}");
        }
    }
}

#[test]
fn lines_and_cells_outside_the_sheet() {
    let mut store = CellStore::new();
    store
        .new_paged_sheet(COLUMNS, ROWS, 0, 1 << 20, 1_000)
        .unwrap();
    let rows = index(ROWS);
    let good = [INSERT_LINES, 0, 0, rows, 1];
    let outside = |step| PlannedRoom::OutsideSheet { step };

    for (steps, answer) in [
        (vec![INSERT_LINES, 0, 0, rows + 1, 1], outside(0)),
        (
            [&good[..], &[REMOVE_LINES, 0, 0, rows, 2]].concat(),
            outside(1),
        ),
        (
            [&good[..], &[MOVE_LINES, 0, 0, 0, 1, rows]].concat(),
            PlannedRoom::TooMany { unsaved_count: 4 },
        ),
        (vec![MOVE_LINES, 0, 0, 0, 1, u32::MAX], outside(0)),
        (vec![AREA, 0, rows, 0, 2, 1], PlannedRoom::Fits),
        (
            vec![AREA, 0, 0, 0, 3, 1, AREA, 0, rows, 0, 1, 1],
            PlannedRoom::Fits,
        ),
        (
            vec![AREA, 0, 0, 0, u32::MAX, 1],
            PlannedRoom::TooMany {
                unsaved_count: 4_294_967_295,
            },
        ),
        (
            vec![CELLS, 0, rows, 0, 4, 0, 0, 1, 0, 2, 0, rows, 0],
            PlannedRoom::Fits,
        ),
        (vec![CELLS, 0, 0, 0, 2, 0, 0], PlannedRoom::Unreadable),
        (vec![9, 0], PlannedRoom::Unreadable),
        (
            vec![NEW_SHEET, 7, 2, 2, AREA, 7, 0, 0, 2, 2],
            PlannedRoom::TooMany { unsaved_count: 4 },
        ),
    ] {
        assert_eq!(store.planned_room(&steps, 3), answer, "{steps:?}");
    }
}
