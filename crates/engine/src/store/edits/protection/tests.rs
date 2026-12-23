use super::{CUT, MOVE_LINES, REMOVE, SORT, WRITE};
use crate::store::CellStore;

const ORDERS: &str = r#"[{"type":"protectedRange","sheetId":"s1","put":{"id":"r1","areas":["A2:C6"],"label":"Orders","permission":"office","lockedWhen":"=$E2=\"Done\""}}]"#;

/// Row 4 is done, by a formula whose result nobody has asked for yet.
fn store(objects: &str) -> CellStore {
    let mut store = CellStore::new();
    let data = store.add_sheet(6, 8);
    store.set_sheet_name(data, "s1", "Data");
    store.set_formula(0, 3, 4, "=\"Do\"&\"ne\"", 0);
    let answer = store.change_objects(objects);
    assert!(answer.starts_with("{\"changed\""), "{answer}");
    store
}

fn locked_row(operation: u32, areas: &str) -> String {
    let message =
        r#"Data!A4:B4 is locked by the protected range Orders, because =$E4=\"Done\" is true."#;
    format!(
        r#""refused":[{{"operation":{operation},"code":"locked","rangeId":"r1","message":"{message}","areas":[{areas}]}}]}}"#
    )
}

#[test]
fn says_which_cells_an_operation_may_not_touch() {
    let mut store = store(ORDERS);
    let first_open = [0, WRITE, 0, 0, 0, 2, 1];
    let over_the_row = [1, WRITE, 0, 2, 0, 5, 1];

    // The status is calculated, so each write can change it.
    let touched = [first_open, over_the_row].concat();
    assert_eq!(
        store.refused_changes(&touched, "[]"),
        Some(format!("{{\"changesLocks\":0,{}", locked_row(1, "3,0,3,1")))
    );
    assert_eq!(store.refused_changes(&touched, r#"["office"]"#), None);

    for (touch, is_refused) in [
        (vec![0, REMOVE, 0, 3, 0, 3, 1], true),
        (vec![0, REMOVE, 0, 4, 0, 5, 1], false),
        (vec![0, MOVE_LINES, 0, 3, 0, 3, 5], false),
        (vec![0, SORT, 0, 1, 0, 5, 5], false),
        (vec![0, SORT, 0, 1, 0, 5, 3], true),
        (vec![0, CUT, 0, 1, 0, 1, 5, 0, CUT, 0, 7, 0, 7, 5], false),
        (vec![0, CUT, 0, 1, 0, 1, 5, 0, CUT, 0, 3, 0, 3, 5], true),
    ] {
        let refused = store.refused_changes(&touch, "[]");
        assert_eq!(refused.is_some(), is_refused, "{touch:?}: {refused:?}");
    }
}

/// The app asks again after an operation that can lock or open what comes after it.
#[test]
fn says_which_operation_can_change_the_answers_for_later_ones() {
    let mut store = CellStore::new();
    let data = store.add_sheet(6, 8);
    store.set_sheet_name(data, "s1", "Data");
    store.change_objects(ORDERS);
    let row = [WRITE, 0, 2, 0, 2, 2];
    let status = [WRITE, 0, 2, 4, 2, 4];
    let mut asked = |touches: &[[u32; 6]]| {
        let numbered = (0..).zip(touches);
        let touched: Vec<u32> = numbered
            .flat_map(|(operation, touch)| std::iter::once(operation).chain(*touch))
            .collect();
        store.refused_changes(&touched, "[]")
    };

    assert_eq!(asked(&[row, row]), None);
    assert_eq!(asked(&[row, status]), None);
    assert_eq!(asked(&[status, status]), None);
    assert_eq!(
        asked(&[row, status, row]).as_deref(),
        Some(r#"{"changesLocks":1,"refused":[]}"#)
    );
}

/// A lock can read a setting on another sheet, whose name it holds as text.
#[test]
fn a_lock_follows_the_name_of_another_sheet_and_closes_without_it() {
    let mut store = store("[]");
    let settings = store.add_sheet(2, 2);
    store.set_sheet_name(settings, "s2", "Settings");
    let objects = ORDERS.replace("=$E2=\\\"Done\\\"", "=Settings!$A$1=1");
    store.change_objects(&objects);
    let write = [0, WRITE, 0, 1, 0, 1, 0];
    assert_eq!(store.refused_changes(&write, "[]"), None);

    assert!(store.rename_sheet(settings, "s2", "Year end"));
    assert_eq!(store.refused_changes(&write, "[]"), None);
    let ranges = store.sheet_objects(0, "protectedRange").unwrap();
    assert!(ranges.contains("='Year end'!$A$1=1"), "{ranges}");

    store.set_number(settings, 0, 0, 1.0, 0);
    assert!(store.refused_changes(&write, "[]").is_some());

    store.set_number(settings, 0, 0, 0.0, 0);
    assert!(store.remove_sheet(settings));
    assert!(store.refused_changes(&write, "[]").is_some());
}
