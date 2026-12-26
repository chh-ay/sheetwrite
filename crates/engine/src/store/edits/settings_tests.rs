//! Edits of rows and of a sheet's settings on a real store.

use sheetwrite_document::{
    to_json, ColumnSettings, EditStatus, FrozenColumnCount, FrozenPanes, FrozenRowCount,
    ProblemCode, RowSettings, SheetId, SheetSettings,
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
fn rows_are_grouped_and_a_group_closes_when_edits_together_hide_all_of_it() {
    let mut store = store();
    let edit = |target: &str, layout: &str| {
        format!(r#"{{"action":"setRowLayout","target":"Data!{target}",{layout}}}"#)
    };
    let group = format!(
        "[{},{}]",
        edit("3:6", r#""groupDepth":1"#),
        edit("4:5", r#""groupDepth":2"#)
    );
    let (_, grouped) = apply(&mut store, &group);
    let depth_of = |number: u32| row(&store, number).group_depth.map_or(0, |own| own.get());
    let depths = [2, 3, 4, 5, 6, 7].map(depth_of);
    assert_eq!(depths, [0, 1, 2, 2, 1, 0]);

    let hide = format!(
        "[{},{}]",
        edit("3:4", r#""hidden":true"#),
        edit("5:6", r#""hidden":true"#)
    );
    let (result, closed) = apply(&mut store, &hide);
    assert_eq!(result.status, EditStatus::Changed);
    assert!(row(&store, 7).has_collapsed_group);
    assert!(!row(&store, 6).has_collapsed_group, "the inner one is open");

    let undo = closed.unwrap().changes.undo;
    store.make_confirmed(undo.changes()).unwrap();
    assert_eq!(row(&store, 7), RowSettings::default());

    let (_, ungrouped) = apply(
        &mut store,
        &format!("[{}]", edit("3:6", r#""groupDepth":null"#)),
    );
    assert_eq!(settings(&store), SheetSettings::default());
    for step in [ungrouped, grouped] {
        let undo = step.unwrap().changes.undo;
        store.make_confirmed(undo.changes()).unwrap();
    }
    assert_eq!(settings(&store), SheetSettings::default());
}

/// The default font has 11 points, then 22. A digit is twice as wide in it.
#[test]
fn columns_get_a_width_in_digits_of_the_default_font() {
    let set = |layout: &str| {
        format!(r#"[{{"action":"setColumnLayout","target":"Data!B:C,E:E",{layout}}}]"#)
    };
    let mut store = store();
    let column = |store: &CellStore, index: u32| {
        let all = settings(store).columns;
        all.get(index).cloned().unwrap_or_default()
    };

    let all_of_it = set(r#""widthInPixels":140,"hidden":true,"numberLocale":"de-DE""#);
    let (result, made) = apply(&mut store, &all_of_it);
    assert_eq!(
        (result.status, codes(&result)),
        (EditStatus::Changed, vec![])
    );
    for index in [1, 2, 4] {
        let own = column(&store, index);
        assert_eq!(own.width.unwrap().get().to_bits(), 20_f64.to_bits());
        assert!(own.is_hidden, "{index}");
        assert_eq!(own.number_locale.as_deref(), Some("de-DE"));
    }
    assert_eq!(column(&store, 3), ColumnSettings::default());
    let (again, _) = apply(&mut store, &all_of_it);
    assert_eq!(codes(&again)[0].0, ProblemCode::NoChange);

    store
        .set_plain_style(r#"{"font":{"name":"Calibri","size":22}}"#)
        .unwrap();
    let (_, narrower) = apply(&mut store, &set(r#""widthInPixels":140"#));
    let own = column(&store, 1);
    assert_eq!(own.width.unwrap().get().to_bits(), 10_f64.to_bits());
    assert!(own.is_hidden && own.number_locale.is_some());

    let (_, usual) = apply(
        &mut store,
        &set(r#""widthInPixels":null,"numberLocale":null"#),
    );
    let own = column(&store, 1);
    assert_eq!((own.width, own.number_locale), (None, None));

    for step in [usual, narrower, made] {
        let undo = step.unwrap().changes.undo;
        store.make_confirmed(undo.changes()).unwrap();
    }
    assert_eq!(settings(&store), SheetSettings::default());
}

/// A program finds the column by its name, wherever it is by then.
#[test]
fn a_column_keeps_its_name_when_it_moves() {
    let name = |target: &str, name: &str| {
        format!(r#"[{{"action":"setColumnLayout","target":"{target}","name":{name}}}]"#)
    };
    let names = |store: &CellStore| to_json(&settings(store).column_names);
    let mut store = store();

    let (_, first) = apply(&mut store, &name("Data!B:B", r#""price""#));
    let (_, other) = apply(&mut store, &name("Data!B:B", r#""cost""#));
    assert_eq!(names(&store), r#"[{"name":"cost","column":"B"}]"#);
    let (again, _) = apply(&mut store, &name("Data!B:B", r#""cost""#));
    assert_eq!(codes(&again)[0].0, ProblemCode::NoChange);

    let insert = r#"[{"action":"insertCells","target":"Data!A:A"}]"#;
    let (_, inserted) = apply(&mut store, insert);
    assert_eq!(names(&store), r#"[{"name":"cost","column":"C"}]"#);
    let delete = r#"[{"action":"deleteCells","target":"Data!C:C"}]"#;
    let (_, deleted) = apply(&mut store, delete);
    assert_eq!(names(&store), "[]");

    let undo = deleted.unwrap().changes.undo;
    store.make_confirmed(undo.changes()).unwrap();
    assert_eq!(names(&store), r#"[{"name":"cost","column":"C"}]"#);
    let (_, unnamed) = apply(&mut store, &name("Data!C:C", "null"));
    assert_eq!(names(&store), "[]");

    for step in [unnamed, inserted, other] {
        let undo = step.unwrap().changes.undo;
        store.make_confirmed(undo.changes()).unwrap();
    }
    assert_eq!(names(&store), r#"[{"name":"price","column":"B"}]"#);
    let undo = first.unwrap().changes.undo;
    store.make_confirmed(undo.changes()).unwrap();
    assert_eq!(settings(&store), SheetSettings::default());
}

/// How typed numbers read is part of what cells hold, and a width isn't.
#[test]
fn a_locked_cell_keeps_the_number_locale_of_its_column() {
    let mut store = store();
    let locked = r#"{"id":"r1","areas":["B4"],"label":"Totals"}"#;
    put(&mut store, &[("protectedRange", locked)]);

    let width = r#"[{"action":"setColumnLayout","target":"Data!B:B","widthInPixels":80}]"#;
    assert_eq!(apply(&mut store, width).0.status, EditStatus::Changed);
    let locale = r#"[{"action":"setColumnLayout","target":"Data!A:B","numberLocale":"de-DE"}]"#;
    let (result, made) = apply(&mut store, locale);
    assert_eq!(codes(&result)[0].0, ProblemCode::Protected);
    assert!(made.is_none());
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
    let wrong_edits = [
        (
            r#"{"action":"setRowLayout","target":"Data!A1:B2","hidden":true}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"setRowLayout","target":"Gone!1:2","hidden":true}"#,
            ProblemCode::SheetNotFound,
        ),
        (
            r#"{"action":"setColumnLayout","target":"Data!2:3","hidden":true}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"setColumnLayout","target":"Data!A:B","name":"price"}"#,
            ProblemCode::InvalidEdit,
        ),
        // Excel's widest column has 256 digits of 7 pixels here.
        (
            r#"{"action":"setColumnLayout","target":"Data!A:A","widthInPixels":1793}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"updateSheetSettings","sheetName":"Gone","settings":{"frozenRowCount":1}}"#,
            ProblemCode::SheetNotFound,
        ),
    ];

    let mut store = store();
    for (edit, code) in wrong_edits {
        let (result, made) = apply(&mut store, &format!("[{edit}]"));
        let found: Vec<_> = codes(&result).into_iter().map(|(own, _)| own).collect();
        assert_eq!(found, [code], "{edit}");
        assert!(made.is_none(), "{edit}");
    }
}
