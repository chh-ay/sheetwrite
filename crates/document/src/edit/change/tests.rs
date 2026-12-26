use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use super::ScatteredCells;
use crate::cells::cell_block::builder::BlockParts;
use crate::cells::cell_block::builder::CellBlockBuilder;
use crate::cells::cell_block::BlockSize;
use crate::table::sorted_rows::RowOrder;

#[test]
fn scattered_cells_need_one_place_for_each_row() {
    let places = |count| {
        let place = |row| CellPos {
            row: Row::new(row).unwrap(),
            col: Col::new(4).unwrap(),
        };

        (0..count).map(place).collect::<Vec<_>>()
    };

    let block = |rows, columns| {
        let size = BlockSize::new(rows, columns).unwrap();
        CellBlockBuilder::new(size, BlockParts::Content)
            .unwrap()
            .finish()
    };

    assert!(ScatteredCells::new(places(3), block(3, 1)).is_some());
    assert!(ScatteredCells::new(places(2), block(3, 1)).is_none());
    assert!(ScatteredCells::new(places(3), block(3, 2)).is_none());
}

#[test]
fn a_row_order_names_every_row_once() {
    let order = RowOrder::from_permutation(vec![2, 0, 1]).unwrap();
    assert_eq!(order.as_slice(), [2, 0, 1]);

    assert!(RowOrder::from_permutation(vec![0, 0, 1]).is_none());
    assert!(RowOrder::from_permutation(vec![0, 3, 1]).is_none());
}
