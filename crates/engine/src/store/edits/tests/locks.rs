//! What no edit may do to locked cells, on a real store.

use sheetwrite_document::{
    apply_edits, edits_from_json, from_json, Change, DocumentChanges, EditOptions, EditStatus,
    NewIds, OnRefusedCell, Opening, ProblemCode, SettingsChange, SheetId,
};

use super::{apply, codes, open, put, store, write};
use crate::store::CellStore;
use crate::types::KIND_EMPTY;

pub(super) fn protect(store: &mut CellStore, allowed: &str) {
    protect_as(store, "s1", allowed);
}

pub(super) fn protect_as(store: &mut CellStore, sheet_id: &str, allowed: &str) {
    let settings = SettingsChange::Protection(Some(Box::new(from_json(allowed).unwrap())));
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new(sheet_id).unwrap(), settings)],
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
        apply(&mut store, &write("Data!A1", "1"));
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

/// A1 is locked, so the formula would only come into A2.
#[test]
fn a_broken_formula_is_refused_also_beside_a_skipped_cell() {
    for edit in [
        r#"{"action":"writeCells","target":"Data!A1:A2","values":{"formula":"=1+"}}"#,
        r#"{"action":"enterText","target":"Data!A1:A2","text":"=1+"}"#,
    ] {
        let mut store = store();
        put(
            &mut store,
            &[("protectedRange", r#"{"id":"r1","areas":["A1"]}"#)],
        );
        let list = edits_from_json(&format!("[{edit}]")).unwrap();
        let options = EditOptions {
            on_refused_cell: OnRefusedCell::Skip,
            ..EditOptions::default()
        };
        let (result, _) = open(&mut store, &NewIds::new(Opening::new(1)), |workbook| {
            apply_edits(list, workbook, &options)
        });
        assert_eq!(codes(&result)[0].0, ProblemCode::FormulaSyntax, "{edit}");
        assert_eq!(store.get_cell(0, 1, 0).kind(), KIND_EMPTY, "{edit}");
    }
}

/// Past the rows and columns that are stored. Each edit would take protected cells away,
/// open some of them, or move what another lock reads.
#[test]
fn blank_cells_of_a_protected_range_are_as_closed_as_others() {
    for lock in ["", r#","lockedWhen":"=$A$1=1""#] {
        for edit in [
            r#"{"action":"deleteCells","target":"Data!5:5"}"#,
            r#"{"action":"deleteCells","target":"Data!B:B"}"#,
            r#"{"action":"deleteCells","target":"Data!B15:B16","shift":"up"}"#,
            r#"{"action":"deleteCells","target":"Data!B11:B12","shift":"up"}"#,
            r#"{"action":"insertCells","target":"Data!B11","shift":"down"}"#,
            r#"{"action":"insertCells","target":"Data!H5","shift":"right"}"#,
            r#"{"action":"moveCells","source":"Data!A10:C22","startCell":"Data!N1"}"#,
            r#"{"action":"moveCells","source":"Data!F4:L6","startCell":"Data!A30"}"#,
            r#"{"action":"moveCells","source":"Data!B21","startCell":"Data!G12"}"#,
        ] {
            let mut store = store();
            apply(&mut store, &write("Data!A1", "1"));
            let range = format!(r#"{{"id":"r1","areas":["B20:B22","K4:L6"]{lock}}}"#);
            put(&mut store, &[("protectedRange", &range)]);

            let result = apply(&mut store, &format!("[{edit}]")).0;
            assert_eq!(result.status, EditStatus::Refused, "{edit}{lock}");
        }
    }
}

/// Read as a blank cell, it would open the row.
#[test]
fn a_lock_that_reads_a_page_that_is_not_loaded_closes_its_cells() {
    for lock in [
        r#"=Status!$A1=\"Done\""#,
        "=Status!$A1",
        "=NOT(ISBLANK(Status!$A1))",
    ] {
        let mut store = store();
        let status = store.new_paged_sheet(1, 40, 0, 1 << 20, 0).unwrap();
        store.set_sheet_name(status, "s2", "Status");
        let range = format!(r#"{{"id":"r1","areas":["A1:B2"],"lockedWhen":"{lock}"}}"#);
        put(&mut store, &[("protectedRange", &range)]);

        let result = apply(&mut store, &write("Data!A1", "1")).0;
        assert_eq!(result.status, EditStatus::Refused, "{lock}");
        assert_eq!(codes(&result)[0].0, ProblemCode::NotLoaded, "{lock}");
    }
}

/// Row 1 is locked, and the sort would put its cells into row 2, which is open.
#[test]
fn no_sort_takes_a_row_from_a_lock_that_reads_more_than_the_row() {
    for lock in [r#"=Status!$A1=\"Done\""#, "=SUM($A$1:$A1)=1"] {
        let mut store = store();
        let status = store.add_sheet(1, 2);
        store.set_sheet_name(status, "s2", "Status");
        store.set_string(status, 0, 0, "Done", 0);
        let written = apply(&mut store, &write("Data!A1:A2", "[[1],[2]]")).0;
        assert_eq!(written.status, EditStatus::Changed);
        let range = format!(r#"{{"id":"r1","areas":["A1:B2"],"lockedWhen":"{lock}"}}"#);
        put(&mut store, &[("protectedRange", &range)]);

        let sort = r#"[{"action":"sortRows","target":"Data!A1:B2","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}]"#;
        let result = apply(&mut store, sort).0;
        assert_eq!(result.status, EditStatus::Refused, "{lock}");
        assert_eq!(codes(&result)[0].0, ProblemCode::Protected, "{lock}");
        assert_eq!(store.get_cell(0, 0, 0).num().to_bits(), 1.0f64.to_bits());
    }
}
