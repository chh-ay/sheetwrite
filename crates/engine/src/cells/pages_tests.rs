//! The storage against a map of cells, which is slow and obviously right.

use std::collections::BTreeMap;

use super::cuts::PAGE_ROWS;
use super::format_runs::{FormatRuns, NONE};
use super::pages::{Cells, PageCells};

const ROWS: usize = 5_000;
const COLUMNS: usize = 3;

struct Dice(u64);

impl Dice {
    fn throw(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

fn from_pages(cells: &Cells, column: usize) -> BTreeMap<usize, (u8, u64)> {
    let mut found = BTreeMap::new();
    for (first, content) in cells.pages(column) {
        match content {
            PageCells::Empty => {}
            PageCells::Sparse(rows, kinds, payloads) => {
                assert!(rows.is_sorted_by(|above, below| above < below));
                for ((&row, &kind), &payload) in rows.iter().zip(kinds).zip(payloads) {
                    found.insert(first + usize::from(row), (kind, payload));
                }
            }
            PageCells::Full(kinds, payloads) => {
                for (row, (&kind, &payload)) in kinds.iter().zip(payloads).enumerate() {
                    if kind != 0 {
                        found.insert(first + row, (kind, payload));
                    }
                }
            }
        }
    }
    found
}

#[test]
fn format_runs_hold_what_a_list_of_rows_holds() {
    const FORMAT_ROWS: usize = 60;
    for seed in 0..4_000 {
        let mut dice = Dice(seed);
        let mut runs = FormatRuns::default();
        let mut rows = vec![NONE; FORMAT_ROWS];
        for step in 0..30 {
            let first = dice.throw(FORMAT_ROWS);
            if dice.throw(4) == 0 {
                let count = 1 + dice.throw(5);
                runs.insert_rows(first as u32, count as u32);
                rows.splice(first..first, vec![NONE; count]);
            } else {
                let end = first + dice.throw(FORMAT_ROWS - first + 1);
                let format = dice.throw(4) as u32;
                runs.set(first as u32..end as u32, format);
                rows[first..end].fill(format);
            }

            let found: Vec<u32> = (0..rows.len()).map(|row| runs.get(row as u32)).collect();
            assert_eq!(found, rows, "seed {seed}, step {step}");
            let used = rows.iter().rposition(|&format| format != NONE).map_or(0, |last| last + 1);
            let run_count = rows[..used].chunk_by(|above, below| above == below).count();
            assert_eq!(runs.run_count(), run_count, "seed {seed}, step {step}: runs aren't joined");

            let from = dice.throw(rows.len());
            let to = from + dice.throw(rows.len() - from + 1);
            let mut covered = vec![NONE; to - from];
            for (part, format) in runs.runs_in(from as u32..to as u32) {
                covered[part.start as usize - from..part.end as usize - from].fill(format);
            }
            assert_eq!(covered, rows[from..to], "seed {seed}, step {step}, rows {from}..{to}");
        }
    }
}

#[test]
fn holds_what_a_map_of_cells_holds() {
    for seed in 0..600 {
        let mut dice = Dice(seed);
        let mut cells = Cells::default();
        let mut model = vec![BTreeMap::new(); COLUMNS];
        for step in 0..40 {
            let column = dice.throw(COLUMNS);
            match dice.throw(7) {
                5 | 6 => {
                    let at = dice.throw(ROWS);
                    let count = [0, 1, 3, 600, PAGE_ROWS, 2_500][dice.throw(6)];
                    cells.remove_rows(at, count);
                    for column in &mut model {
                        let below = column.split_off(&at).split_off(&(at + count));
                        column.extend(below.into_iter().map(|(row, cell)| (row - count, cell)));
                    }
                }
                0 => {
                    let (row, kind) = (dice.throw(ROWS), dice.throw(3) as u8);
                    let payload = if kind == 0 { 0 } else { step };
                    cells.set(row, column, kind, payload);
                    model[column].remove(&row);
                    if kind != 0 {
                        model[column].insert(row, (kind, payload));
                    }
                }
                1 | 2 => {
                    let (first, count) = (dice.throw(ROWS), dice.throw(3_000));
                    let sides = 1 + dice.throw(12);
                    let kinds: Vec<u8> =
                        (0..count).map(|_| u8::from(dice.throw(sides) == 0)).collect();
                    let payloads: Vec<u64> = kinds.iter().map(|&kind| u64::from(kind) * step).collect();
                    cells.set_rows(first, column, &kinds, &payloads);
                    for (offset, &kind) in kinds.iter().enumerate() {
                        model[column].remove(&(first + offset));
                        if kind != 0 {
                            model[column].insert(first + offset, (kind, step));
                        }
                    }
                }
                _ => {
                    let at = dice.throw(ROWS);
                    let count = [1, 2, 700, PAGE_ROWS, 3 * PAGE_ROWS][dice.throw(5)];
                    let at = if dice.throw(3) == 0 { at / PAGE_ROWS * PAGE_ROWS } else { at };
                    cells.insert_rows(at, count);
                    for column in &mut model {
                        let moved = column.split_off(&at);
                        column.extend(moved.into_iter().map(|(row, cell)| (row + count, cell)));
                    }
                }
            }
            for (column, expected) in model.iter().enumerate() {
                assert_eq!(&from_pages(&cells, column), expected, "seed {seed}, step {step}");
                let row = dice.throw(ROWS);
                let mut visited = BTreeMap::new();
                cells.visit(column, row..row + 1_500, |row, kind, payload| {
                    visited.insert(row, (kind, payload));
                });
                let in_rows = expected.range(row..row + 1_500).map(|(&row, &cell)| (row, cell));
                assert_eq!(visited, in_rows.collect(), "seed {seed}, step {step}");
                let cell = expected.get(&row).copied().unwrap_or((0, 0));
                assert_eq!(cells.get(row, column), cell, "seed {seed}, step {step}, row {row}");
            }
        }
    }
}
