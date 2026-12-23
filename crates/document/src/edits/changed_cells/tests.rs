use sheetwrite_base::{Area, CellPos, Col, Row};

use super::ChangedCells;
use crate::document::tests::Random;
use crate::ids::SheetId;
use crate::sheet_area::SheetArea;

/// Near the edges of the groups of 128 columns, and of the sheet.
const COLUMNS: [u32; 9] = [0, 1, 126, 127, 128, 129, 255, 256, 16_383];

fn random_area(random: &mut Random) -> SheetArea {
    let mut corner = || CellPos {
        row: Row::new(random.below(40)).unwrap(),
        col: Col::new(COLUMNS[usize::try_from(random.below(9)).unwrap()]).unwrap(),
    };
    let first = corner();
    let last = corner();
    // Most areas of a list are small, and large ones would hide the faults.
    let area = match random.below(4) {
        0 => Area::new(first, last),
        1 => Area::new(
            first,
            CellPos {
                row: last.row,
                ..first
            },
        ),
        _ => Area::new(first, first),
    };

    SheetArea {
        sheet_id: SheetId::new(["s1", "s2"][usize::try_from(random.below(2)).unwrap()]).unwrap(),
        area,
    }
}

#[test]
fn finds_what_a_walk_through_all_areas_finds() {
    let mut found_count = 0;
    for seed in 0..2_000 {
        let mut random = Random(seed);
        let mut index = ChangedCells::default();
        let mut added: Vec<SheetArea> = Vec::new();

        for _ in 0..12 {
            let asked = random_area(&mut random);
            let expected = added
                .iter()
                .any(|cells| cells.sheet_id == asked.sheet_id && cells.area.intersects(asked.area));
            assert_eq!(
                index.meet(&asked),
                expected,
                "seed {seed}: {asked:?} in {added:?}"
            );
            found_count += u32::from(expected);

            let more = random_area(&mut random);
            index.add([more.clone()]);
            added.push(more);
        }
    }

    assert!(
        (5_000..19_000).contains(&found_count),
        "both answers occur: {found_count}"
    );
}
