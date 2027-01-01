use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellPos, Col, Row};

use super::LastWrites;
use crate::cell_block::builder::{BlockParts, CellBlockBuilder};
use crate::cell_block::BlockSize;
use crate::change::{CellChange, ScatteredCells};
use crate::ids::SheetId;

/// A column with gaps is cleared and written again as one block.
#[test]
fn a_block_that_covers_many_places_counts_once() {
    let at = |row| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(0).unwrap(),
    };
    let places: Vec<_> = (0..1_000).map(|place| at(place * 2)).collect();
    let block = CellBlockBuilder::new(BlockSize::new(1_000, 1).unwrap(), BlockParts::Content);
    let cleared = CellChange::ScatteredCells {
        sheet: SheetId::new("s1").unwrap(),
        cells: ScatteredCells::new(places, block.unwrap().finish()).unwrap(),
    };
    let block_after = Area::new(at(0), at(1_999));
    let mut places_of_writes = FxHashMap::from_iter([(block_after, 0)]);
    places_of_writes.extend(cleared.written_areas().into_iter().map(|area| (area, 1)));

    let later = LastWrites::from(places_of_writes).after(1, &cleared);

    assert_eq!(later, [block_after]);
}
