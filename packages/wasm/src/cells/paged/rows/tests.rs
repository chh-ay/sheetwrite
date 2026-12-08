//! A coordinate model checks rows independently of page layout and directories.

use super::super::tests::{source, Residency};
use super::super::{PagedStorage, SourceCell, NONE};
use crate::convert::{f64_from_usize, u32_from_usize, u64_from_usize};
use crate::tests::support::xorshift as next;
use crate::types::KIND_NUMBER;

#[derive(Clone, Copy, Debug, PartialEq)]
struct ModelCell {
    payload: u64,
    style: u32,
    revision: Option<u64>,
}

type ModelColumns = [Vec<Option<ModelCell>>];
/// The model's columns, which column edits insert and remove.
type ModelGrid = Vec<Vec<Option<ModelCell>>>;

fn check(storage: &PagedStorage, columns: &ModelColumns) {
    for (col, cells) in columns.iter().enumerate() {
        for (row, expected) in cells.iter().enumerate() {
            let actual = storage.read(row, col);
            match expected {
                Some(cell) => assert_eq!(
                    actual,
                    source(
                        KIND_NUMBER,
                        cell.payload,
                        cell.style,
                        Residency::loaded(cell.revision.is_some())
                    ),
                    "row {row}, col {col}"
                ),
                None => assert!(!actual.loaded, "row {row}, col {col} should be unloaded"),
            }
        }
        for (start, end) in [
            (0, cells.len() - 1),
            (0, 0),
            (cells.len() / 2, cells.len() - 1),
        ] {
            assert_eq!(
                storage.range_loaded(start, col, end, col),
                cells[start..=end].iter().all(Option::is_some)
            );
        }
    }
    let rows = columns.first().map_or(0, Vec::len);
    for row in 0..rows {
        assert!(
            !storage.read(row, columns.len()).loaded,
            "row {row} past the last column"
        );
    }
    let mut dirty: Vec<(usize, usize)> = columns
        .iter()
        .enumerate()
        .flat_map(|(col, cells)| {
            cells.iter().enumerate().filter_map(move |(row, cell)| {
                cell.is_some_and(|value| value.revision.is_some())
                    .then_some((row, col))
            })
        })
        .collect();
    dirty.sort_unstable();
    let coordinates: Vec<f64> = dirty
        .into_iter()
        .flat_map(|(row, col)| [f64_from_usize(row), f64_from_usize(col)])
        .collect();
    assert_eq!(storage.dirty_coordinates(), coordinates);
    assert_eq!(
        storage.loaded_cells(),
        columns
            .iter()
            .flatten()
            .filter(|cell| cell.is_some())
            .count()
    );
}

/// A random column insert or delete on both the storage and the model.
fn edit_columns(storage: &mut PagedStorage, columns: &mut ModelGrid, seed: &mut u32) {
    let rows = columns[0].len();
    let at = next(seed, columns.len() + 1);
    let count = 1 + next(seed, 2);
    if next(seed, 2) == 0 {
        storage.insert_cols(at, count);
        columns.splice(at..at, vec![vec![None; rows]; count]);
    } else if at < columns.len() {
        let removed = count.min(columns.len() - at).min(columns.len() - 1);
        storage.delete_cols(at, removed);
        columns.drain(at..at + removed);
    } else {
        // Past the last column there is nothing to delete.
    }
}

/// A random row insert or delete of up to two chunks plus three rows.
fn edit_rows(storage: &mut PagedStorage, columns: &mut ModelColumns, seed: &mut u32, chunk: usize) {
    let rows = columns[0].len();
    let at = next(seed, rows);
    let count = 1 + next(seed, chunk * 2 + 3);
    if next(seed, 2) == 0 {
        storage.move_rows(at, at + count, rows);
        for cells in columns {
            cells.splice(at..at, vec![None; count]);
        }
    } else {
        let removed = count.min(rows - at).min(rows - 1);
        storage.move_rows(at + removed, at, rows);
        for cells in columns {
            cells.drain(at..at + removed);
        }
    }
}

#[test]
fn row_and_column_edits_keep_loaded_cells_styles_and_revision_ownership() {
    let mut seed = 0x9E37_79B9;
    for chunk in [1, 4, 64, 128, 4096] {
        for _ in 0..80 {
            let rows = 129 + next(&mut seed, 200);
            let mut columns = vec![vec![None; rows]; 3];
            let mut storage = PagedStorage::new(chunk, 0, rows * columns.len()).unwrap();
            for (col, cells) in columns.iter_mut().enumerate() {
                for (row, expected) in cells.iter_mut().enumerate() {
                    if next(&mut seed, 3) == 0 {
                        continue;
                    }
                    let revision =
                        (next(&mut seed, 3) == 0).then(|| 1 + u64_from_usize(next(&mut seed, 3)));
                    let cell = ModelCell {
                        payload: u64_from_usize(next(&mut seed, 1000)),
                        style: u32_from_usize(next(&mut seed, 4)),
                        revision,
                    };
                    let source = SourceCell::new(KIND_NUMBER, cell.payload, cell.style);
                    assert!(storage.write(row, col, source, revision));
                    *expected = Some(cell);
                }
            }
            for _ in 0..8 {
                if next(&mut seed, 3) == 0 {
                    edit_columns(&mut storage, &mut columns, &mut seed);
                } else {
                    edit_rows(&mut storage, &mut columns, &mut seed, chunk);
                }
                check(&storage, &columns);
            }
            for revision in 1..=3 {
                storage.acknowledge_revision(revision);
                for cell in columns.iter_mut().flatten().flatten() {
                    if cell.revision == Some(revision) {
                        cell.revision = None;
                    }
                }
                check(&storage, &columns);
            }
        }
    }
}

#[test]
fn row_edit_keeps_read_and_viewport_pins_and_unpinned_access_order() {
    let mut storage = PagedStorage::new(4, 0, 10).unwrap();
    for page in 0..4 {
        assert!(storage.hydrate(page * 4, 0, SourceCell::new(KIND_NUMBER, page as u64, 0)));
    }
    storage.pin_viewport_bands(&[0, 4, 0, 1]);
    storage.pin_read_window(4, 8, &[], &[0]);
    storage.read(8, 0); // Page 3, not page 2, is the oldest unpinned page.
    storage.move_rows(16, 17, 16);
    storage.byte_budget = storage.chunk_bytes() * 4;
    assert!(storage.hydrate(20, 0, SourceCell::new(KIND_NUMBER, 5, 0)));
    assert!(storage.clean_loaded(0, 0));
    assert!(storage.clean_loaded(4, 0));
    assert!(storage.clean_loaded(8, 0));
    assert_eq!(storage.page_id(0, 3), NONE);
}

#[test]
fn loaded_checks_cover_dirty_holes_without_refreshing_access_order() {
    let mut storage = PagedStorage::new(128, 0, 4).unwrap();
    for row in 0..256 {
        if row != 63 && row != 127 {
            assert!(storage.hydrate(row, 0, SourceCell::new(KIND_NUMBER, row as u64, 0)));
        }
    }
    assert!(!storage.range_loaded(1, 0, 255, 0));
    for row in [63, 127] {
        assert!(storage.write(row, 0, SourceCell::new(KIND_NUMBER, 7, 0), Some(1)));
    }
    assert!(storage.range_loaded(1, 0, 255, 0));
    storage.read(0, 0);
    assert!(storage.range_loaded(128, 0, 255, 0));
    storage.byte_budget = 2 * storage.chunk_bytes();
    assert!(storage.hydrate(256, 0, SourceCell::new(KIND_NUMBER, 9, 0)));
    assert!(storage.clean_loaded(0, 0));
    assert!(!storage.clean_loaded(128, 0));
}

#[test]
fn widely_separated_sparse_pages_move_without_loading_the_gap() {
    let mut storage = PagedStorage::new(64, 0, 4).unwrap();
    let last = 1_000_000_000;
    assert!(storage.hydrate(1, 0, SourceCell::new(KIND_NUMBER, 10, 0)));
    assert!(storage.hydrate(last, 0, SourceCell::new(KIND_NUMBER, 20, 3)));
    assert!(storage.write(last - 1, 0, SourceCell::new(KIND_NUMBER, 30, 4), Some(7)));
    storage.move_rows(1, 1_000_001, last + 1);
    assert_eq!(storage.loaded_cells(), 3);
    assert!(storage.resident_chunks() <= 3);
    assert!(!storage.range_loaded(1, 0, 1_000_000, 0));
    assert_eq!(storage.read(1_000_001, 0).payload, 10);
    assert_eq!(
        storage.read(last + 1_000_000, 0),
        source(KIND_NUMBER, 20, 3, Residency::Loaded)
    );
    storage.move_rows(1_000_001, 1, last + 1_000_001);
    assert_eq!(
        storage.read(last, 0),
        source(KIND_NUMBER, 20, 3, Residency::Loaded)
    );
    assert_eq!(
        storage.read(last - 1, 0),
        source(KIND_NUMBER, 30, 4, Residency::Edited)
    );
}
