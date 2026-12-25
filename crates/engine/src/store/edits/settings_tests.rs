//! Edits of rows and of a sheet's settings on a real store.

use sheetwrite_document::{
    EditStatus, FrozenColumnCount, FrozenPanes, FrozenRowCount, ProblemCode, RowSettings, SheetId,
    SheetSettings,
};

use super::tests::{apply, codes, put, store};
use crate::store::CellStore;

fn settings(store: &CellStore) -> SheetSettings {
    let document = store.objects.document();
    let own = document.settings(&SheetId::new("s1").unwrap());
    own.cloned().unwrap_or_default()
}

fn row(store: &CellStore, number: u32) -> RowSettings {
    let all = settings(store).rows;
    all.get(number - 1).cloned().unwrap_or_default()
}

fn frozen(rows: u32, columns: u32) -> FrozenPanes {
    FrozenPanes {
        rows: FrozenRowCount::new(rows),
        columns: FrozenColumnCount::new(columns),
    }
}

/// Row 4 is locked. Its height is no content.
#[test]
fn rows_get_a_height_and_are_hidden_also_beside_a_locked_cell() {
    let mut store = store();
    let locked = r#"{"id":"r1","areas":["A4:H4"],"label":"Totals"}"#;
    put(&mut store, &[("protectedRange", locked)]);

    let layout =
        r#"[{"action":"setRowLayout","target":"Data!3:5","heightInPixels":40,"hidden":true}]"#;
    let (result, made) = apply(&mut store, layout);
    assert_eq!(
        (result.status, codes(&result)),
        (EditStatus::Changed, vec![])
    );
    for number in 3..=5 {
        let own = row(&store, number);
        assert!(own.is_hidden, "{number}");
        assert_eq!(own.height.unwrap().points.get().to_bits(), 30_f64.to_bits());
    }
    assert_eq!(row(&store, 6), RowSettings::default());

    // Only what the edit names changes.
    let show = r#"[{"action":"setRowLayout","target":"Data!4:4","hidden":false}]"#;
    let (_, shown) = apply(&mut store, show);
    assert!(!row(&store, 4).is_hidden && row(&store, 4).height.is_some());

    for step in [shown, made] {
        let undo = step.unwrap().changes.undo;
        store.make_confirmed(undo.changes()).unwrap();
    }
    assert_eq!(settings(&store), SheetSettings::default());
}

#[test]
fn a_sheet_freezes_rows_and_keeps_its_frozen_columns() {
    let mut store = store();
    for (update, expected) in [
        (
            r#"{"frozenRowCount":2,"frozenColumnCount":1}"#,
            frozen(2, 1),
        ),
        (r#"{"frozenRowCount":3}"#, frozen(3, 1)),
        (r#"{"frozenRowCount":0}"#, frozen(0, 1)),
    ] {
        let edit = format!(
            r#"[{{"action":"updateSheetSettings","sheetName":"data","settings":{update}}}]"#
        );
        let (result, _) = apply(&mut store, &edit);
        assert_eq!(result.status, EditStatus::Changed, "{update}");
        assert_eq!(settings(&store).frozen, expected, "{update}");

        let (again, made) = apply(&mut store, &edit);
        assert_eq!(codes(&again), [(ProblemCode::NoChange, String::new())]);
        assert!(made.is_none(), "{update}");
    }
}

#[test]
fn an_edit_of_settings_says_what_is_wrong_with_it() {
    let mut store = store();
    for (edit, code) in [
        (
            r#"{"action":"setRowLayout","target":"Data!A1:B2","hidden":true}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"setRowLayout","target":"Gone!1:2","hidden":true}"#,
            ProblemCode::SheetNotFound,
        ),
        (
            r#"{"action":"updateSheetSettings","sheetName":"Gone","settings":{"frozenRowCount":1}}"#,
            ProblemCode::SheetNotFound,
        ),
    ] {
        let (result, made) = apply(&mut store, &format!("[{edit}]"));
        let found: Vec<_> = codes(&result).into_iter().map(|(own, _)| own).collect();
        assert_eq!(found, [code], "{edit}");
        assert!(made.is_none(), "{edit}");
    }
}
