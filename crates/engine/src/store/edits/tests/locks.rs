//! What no edit may do to locked cells, on a real store.

use sheetwrite_document::{
    from_json, Change, DocumentChanges, EditStatus, ProblemCode, SettingsChange, SheetId,
};

use super::{apply, codes, put, store, write};
use crate::store::CellStore;

pub(super) fn protect(store: &mut CellStore, allowed: &str) {
    let settings = SettingsChange::Protection(Some(Box::new(from_json(allowed).unwrap())));
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), settings)],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
}

#[test]
fn no_format_takes_the_lock_off_a_cell_of_a_protected_sheet() {
    let open = r#"{"protection":{"locked":false}}"#;
    let give = |action: &str, style: &str| {
        format!(r#"{{"action":"{action}","target":"Data!A1",{style}}}"#)
    };
    let of_all = give("setCellStyle", &format!(r#""style":{open}"#));
    let of_each = give(
        "writeCells",
        &format!(r#""styles":{{"open":{open}}},"cellStyles":[["open"]]"#),
    );

    for unlock in [of_all, of_each] {
        let mut store = store();
        apply(&mut store, &write("A1", "1"));
        protect(&mut store, r#"{"allowsFormattingCells":true}"#);

        let written = &write("Data!A1", "5");
        let list = format!("[{unlock},{}]", &written[1..written.len() - 1]);
        let result = apply(&mut store, &list).0;
        assert_eq!(result.status, EditStatus::Refused, "{unlock}");
        assert_eq!(store.get_cell(0, 0, 0).num().to_bits(), 1.0f64.to_bits());

        apply(&mut store, &format!("[{unlock}]"));
        let after = apply(&mut store, written).0;
        assert_eq!(after.status, EditStatus::Refused, "later: {unlock}");
    }
}

/// Row 1 is locked, as `Status` says, and the sort would put its cells into row 2.
#[test]
fn no_sort_takes_a_row_from_a_lock_that_reads_another_sheet() {
    let mut store = store();
    let status = store.add_sheet(1, 2);
    store.set_sheet_name(status, "s2", "Status");
    store.set_string(status, 0, 0, "Done", 0);
    let written = apply(&mut store, &write("Data!A1:A2", "[[1],[2]]")).0;
    assert_eq!(written.status, EditStatus::Changed);
    let lock = r#"{"id":"r1","areas":["A1:B2"],"lockedWhen":"=Status!$A1=\"Done\""}"#;
    put(&mut store, &[("protectedRange", lock)]);

    let sort = r#"[{"action":"sortRows","target":"Data!A1:B2","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}]"#;
    let result = apply(&mut store, sort).0;
    assert_eq!(codes(&result)[0].0, ProblemCode::Protected);
    assert_eq!(store.get_cell(0, 0, 0).num().to_bits(), 1.0f64.to_bits());
}
