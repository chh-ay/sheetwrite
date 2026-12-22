//! What Excel 16 makes of the cells, recorded with the entries of its menu.

use super::Repair;
use crate::store::CellStore;
use crate::warnings::tests::{cell_at, store_of};

fn repaired(store: &CellStore, address: &str, repair: Repair) -> Option<String> {
    let (row, column) = cell_at(address);
    let [row, column] = [row, column].map(|index| u32::try_from(index).unwrap());
    store.repaired_content(0, row, column, repair as u32)
}

#[test]
fn writes_what_the_menu_entries_write() {
    let cases = [
        ("A1: '1/2/24", "A1", Repair::YearsIn1900s, "1/2/1924"),
        ("A1: '1/2/24", "A1", Repair::YearsIn2000s, "1/2/2024"),
        (
            "A1: =YEAR(\"1/2/24\")",
            "A1",
            Repair::YearsIn1900s,
            "=YEAR(\"1/2/1924\")",
        ),
        (
            "A3: 1 | A4: 2 | A5: 3 | C3: =A3*2 | C4: =A4*3 | C5: =A5*2",
            "C4",
            Repair::FormulaFromAbove,
            "=A4*2",
        ),
        (
            "B1: 1 | C1: 2 | D1: 3 | B4: =B1*2 | C4: =C1*3 | D4: =D1*2",
            "C4",
            Repair::FormulaFromLeft,
            "=C1*2",
        ),
        (
            "A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A3:A4)",
            "A5",
            Repair::AdjacentCells,
            "=SUM(A1:A4)",
        ),
        (
            "A1: 1 | A2: 2 | A3: 3 | A4: 4 | C1: =AVERAGE(A1:A3)*2",
            "C1",
            Repair::AdjacentCells,
            "=AVERAGE(A1:A4)*2",
        ),
        (
            "A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | C1: =SUM(A3:A4)",
            "C1",
            Repair::AdjacentCells,
            "=SUM(A1:A6)",
        ),
        (
            "A1: 1 | B1: 2 | C1: 3 | D1: 4 | C3: =SUM(B1:C1)",
            "C3",
            Repair::AdjacentCells,
            "=SUM(A1:D1)",
        ),
    ];

    for (description, address, repair, expected) in cases {
        let store = store_of(description);
        assert_eq!(
            repaired(&store, address, repair).as_deref(),
            Some(expected),
            "{description}"
        );
    }
}
