use crate::store::CellStore;
use crate::tests::support::shown;

/// A constant list makes the correlation `#DIV/0!`, but a cell that isn't
/// finite is an error itself and comes first.
#[test]
fn a_cell_that_is_not_finite_comes_before_a_constant_list() {
    for broken in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 3);

        for (row, value) in [1.0, broken, 3.0].into_iter().enumerate() {
            store.set_number(sheet, row, 0, value, 0);
            store.set_number(sheet, row, 1, 2.0, 0);
        }
        store.set_formula(sheet, 0, 2, "=CORREL(A1:A3,B1:B3)", 0);
        store.set_formula(sheet, 1, 2, "=CORREL(B1:B3,A1:A3)", 0);
        store.recompute(sheet);

        assert_eq!(shown(&store, sheet, 0, 2), "#NUM!", "{broken} first");
        assert_eq!(shown(&store, sheet, 1, 2), "#NUM!", "{broken} second");
    }
}
