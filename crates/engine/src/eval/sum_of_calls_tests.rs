//! `SUM` over calls of which only the run tells whether they give one value or several.

use crate::store::CellStore;

#[test]
fn a_sum_takes_every_value_of_a_call_beside_a_number() {
    let cases = [
        ("=SUM(MAP(A1:A3,LAMBDA(x,x*10)),1)", 61.0),
        ("=SUM(1,SCAN(0,A1:A3,LAMBDA(a,x,a+x)))", 11.0),
        ("=SUM(OFFSET(A1,0,0,3),1)", 7.0),
        ("=SUM(OFFSET(A1,0,0),1)", 2.0),
        ("=SUM(INDIRECT(\"A1:A3\"),1)", 7.0),
        ("=SUM(ROW(A1:A3),1)", 7.0),
        ("=SUM(IF(MAP(A1:A3,LAMBDA(x,x>1)),1,0),1)", 3.0),
    ];
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 20);
    for (row, number) in [1.0, 2.0, 3.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, number, 0);
    }
    for (row, (source, _)) in cases.iter().enumerate() {
        store.set_formula(sheet, row, 4, source, 0);
    }
    store.commit_sources();

    for (row, (source, expected)) in cases.iter().enumerate() {
        assert_eq!(store.get_cell(0, row, 4).num(), *expected, "{source}");
    }
}
