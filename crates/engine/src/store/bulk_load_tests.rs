use super::bulk_load::{RowBlock, SheetLoad};
use super::CellStore;
use crate::convert::f64_from_usize;
use crate::sheet::cells::encode_num;
use crate::sheet::cells::StyledCell;
use crate::sheet::cells::MAX_DENSE_CELLS;
use crate::sheet::sheet_handle::SheetHandle;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;

fn number(value: f64) -> StyledCell {
    StyledCell {
        kind: KIND_NUMBER,
        payload: encode_num(value),
        style: 1,
    }
}

fn shown_text(store: &CellStore, sheet: SheetHandle, row: usize, column: usize) -> Option<String> {
    store.get_cell(sheet.raw(), row, column).string()
}

/// A block with a text and a number in each of `rows` rows.
fn block(load: &mut SheetLoad<RowBlock>, start: usize, rows: usize) -> RowBlock {
    let mut rows_block = RowBlock::default();
    for row in start..start + rows {
        let payload = load.text(&format!("text {row}"));
        rows_block.push_cell(StyledCell {
            kind: KIND_STRING,
            payload,
            style: 0,
        });

        rows_block.push_cell(number(row as f64));
        rows_block.end_row();
    }

    rows_block
}

/// The loaded texts have their own ids, so an edit that collects the
/// store's strings between two blocks changes none of them.
#[test]
fn an_edit_between_two_blocks_leaves_the_loaded_texts_alone() {
    let mut store = CellStore::new();
    let other = store.try_add_sheet(1, 2).expect("a small sheet");
    store.set_string(other.raw(), 0, 0, "dropped", 0);
    store.set_string(other.raw(), 1, 0, "kept", 0);

    let mut load = SheetLoad::new(1000);
    let first = block(&mut load, 0, 3);
    load.append(first).expect("room for three rows");
    store.set_number(other.raw(), 0, 0, 1.0, 0);
    store.compact_string_storage();
    let second = block(&mut load, 3, 3);
    load.append(second).expect("room for six rows");

    let sheet = store.try_add_sheet(2, 6).expect("a small sheet");
    load.attach(&mut store, sheet, &[0, 7])
        .expect("no cell is lost");
    assert_eq!(shown_text(&store, sheet, 0, 0).as_deref(), Some("text 0"));
    assert_eq!(shown_text(&store, sheet, 5, 0).as_deref(), Some("text 5"));
    assert_eq!(shown_text(&store, other, 1, 0).as_deref(), Some("kept"));
    assert_eq!(store.cell_style_id(sheet.raw(), 5, 1), 7);
}

/// The sheet has room for two pages of cells that it can load again.
#[test]
fn a_sheet_with_a_small_page_cache_keeps_every_loaded_cell() {
    const ROWS: usize = 50_000;
    let mut load = SheetLoad::new(MAX_DENSE_CELLS);
    let loaded = block(&mut load, 0, ROWS);
    load.append(loaded).expect("room");

    let mut store = CellStore::new();
    let sheet = store
        .new_paged_sheet(2, ROWS, 1024, 2 * 1024 * 13, 0)
        .map(SheetHandle::from_raw)
        .expect("a paged sheet");
    load.attach(&mut store, sheet, &[0, 1])
        .expect("no cell is lost");
    for row in 0..ROWS {
        assert_eq!(
            store.get_cell(sheet.raw(), row, 1).num(),
            f64_from_usize(row)
        );
    }

    assert_eq!(shown_text(&store, sheet, 0, 0).as_deref(), Some("text 0"));
}

/// A header over every column, then one cell far down.
#[test]
fn a_wide_sheet_with_few_cells_takes_little_memory() {
    const COLUMNS: usize = 16_384;
    const ROWS: usize = 1_200;
    let mut rows = RowBlock::default();
    for column in 0..COLUMNS {
        rows.push_cell(number(f64_from_usize(column)));
    }

    for _ in 0..ROWS - 1 {
        rows.end_row();
    }

    rows.push_cell(number(-1.0));
    rows.end_row();
    let mut load = SheetLoad::new(4 * MAX_DENSE_CELLS);
    load.append(rows).expect("room");

    let mut store = CellStore::new();
    let sheet = store.try_add_sheet(COLUMNS, ROWS).expect("a paged sheet");
    load.attach(&mut store, sheet, &[0, 1])
        .expect("no cell is lost");
    assert_eq!(store.get_cell(sheet.raw(), ROWS - 1, 0).num(), -1.0);
    let paged = store.sheets[sheet].cells.paged_stats();
    let clean_bytes = paged.map(|stats| stats.clean_bytes);
    assert!(
        clean_bytes.is_some_and(|bytes| bytes < 20_000_000),
        "{clean_bytes:?}"
    );
}

/// Rows of different lengths, past the dense limit: the cells move to pages
/// while the load runs.
#[test]
fn a_load_past_the_dense_limit_keeps_every_cell() {
    const COLUMNS: usize = 1000;
    const ROWS: usize = MAX_DENSE_CELLS / COLUMNS + 10;
    let mut load = SheetLoad::new(2 * MAX_DENSE_CELLS);
    let mut rows = RowBlock::default();
    for row in 0..ROWS {
        rows.push_cell(number(row as f64));
        if row % 1000 == 7 {
            for _ in 1..COLUMNS {
                rows.push_cell(StyledCell::EMPTY);
            }

            rows.push_cell(number(-1.0));
        }

        rows.end_row();
        if row % 100 == 0 {
            load.append(std::mem::take(&mut rows)).expect("room");
        }
    }

    load.append(rows).expect("room");
    assert_eq!((load.rows(), load.columns()), (ROWS, COLUMNS + 1));

    let mut store = CellStore::new();
    let sheet = store
        .try_add_sheet(COLUMNS + 1, ROWS + 5)
        .expect("room for a paged sheet");
    load.attach(&mut store, sheet, &[])
        .expect("no cell is lost");
    assert_eq!(store.row_count(sheet.raw()), ROWS + 5);
    assert!(store.sheets[sheet].cells.is_local_paged());
    for row in (0..ROWS).step_by(499) {
        assert_eq!(store.get_cell(sheet.raw(), row, 0).num(), row as f64);
    }

    assert_eq!(store.get_cell(sheet.raw(), 5007, COLUMNS).num(), -1.0);
}
