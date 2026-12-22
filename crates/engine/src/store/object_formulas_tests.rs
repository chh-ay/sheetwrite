use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineShift, Lines, Row, Shift};

use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

/// Sheets named `Data` and `My plan`, with a conditional format on `A2:A9` of the
/// first.
fn store_with_a_format(formula: &str) -> (CellStore, [SheetHandle; 2]) {
    let mut store = CellStore::new();
    let sheets = [("s1", "Data"), ("s2", "My plan")].map(|(id, name)| {
        let sheet = store.add_sheet(8, 40);
        assert!(store.set_sheet_name(sheet, id, name));
        SheetHandle::from_raw(sheet)
    });

    let answer = store.change_objects(&format!(
        r#"[{{"type":"conditionalFormat","sheetId":"s1","put":{{"id":"f","areas":["A2:A9"],"priority":1,"condition":{{"formula":"{formula}"}}}}}}]"#
    ));
    assert!(!answer.contains("refused"), "{answer}");

    (store, sheets)
}

/// The formulas of the formats on a sheet, in the order of their ids.
fn formulas(store: &CellStore, sheet: SheetHandle) -> Vec<String> {
    let formats = store
        .sheet_objects(sheet.raw(), "conditionalFormat")
        .unwrap();
    let after_key = formats.split(r#""condition":{"formula":""#).skip(1);

    after_key
        .map(|rest| rest.split_once(r#""}"#).unwrap().0.to_owned())
        .collect()
}

/// The changes that are left to do after the cells moved back.
fn undo_of(answer: &str) -> String {
    let undo = answer.split_once(r#""undo":"#).unwrap().1;
    let end = undo.find(r#","afterMovingBack""#).unwrap();

    undo[..end].to_owned()
}

fn lines(axis: Axis, first: u32, count: u32) -> Lines {
    Lines::new(axis, first, count).unwrap()
}

/// A formula, an edit, and the formulas afterwards.
type Case<'c> = (&'c str, Shift, &'c [&'c str]);

/// Each formula is written for the first cell of its format.
#[test]
fn formulas_of_rules_keep_their_text_and_follow_their_references() {
    let insert = Shift::Lines(LineShift::Insert(lines(Axis::Row, 4, 2)));
    let remove = Shift::Lines(LineShift::Remove(lines(Axis::Row, 4, 2)));
    let remove_column = Shift::Lines(LineShift::Remove(lines(Axis::Column, 1, 1)));

    let cases: [Case<'_>; 9] = [
        ("=$B4>C$1", insert, &["=$B4>C$1", "=$B7>C$1"]),
        ("= sum( $b2, 1 )>c$1", insert, &["= sum( $b2, 1 )>c$1"]),
        (
            "=SUM($B:$B)>SUM(2:3)",
            insert,
            &["=SUM($B:$B)>SUM(2:3)", "=SUM($B:$B)>SUM(4:7)"],
        ),
        ("=SUM($B$3:$B$8)>1", remove, &["=SUM($B$3:$B$6)>1"]),
        ("=$B$6>1", remove, &["=#REF!>1"]),
        ("=SUM($D$6#)>1", insert, &["=SUM($D$8#)>1"]),
        (
            "='My plan'!$B$6>Data!$B$6",
            insert,
            &["='My plan'!$B$6>Data!$B$8"],
        ),
        (
            "=SUM('Data:My plan'!$B$6)>1",
            insert,
            &["=SUM('Data:My plan'!$B$6)>1"],
        ),
        ("=$C2>Rate", remove_column, &["=$B2>Rate"]),
    ];

    for (formula, shift, expected) in cases {
        let (mut store, [sheet, _]) = store_with_a_format(formula);
        assert!(store.objects_follow_shift(sheet, shift));
        assert_eq!(formulas(&store, sheet), expected, "{formula}");

        let undo = store.take_moved_objects().as_deref().map(undo_of);
        assert!(store.objects_follow_shift(sheet, shift.reversed()));
        if let Some(changes) = undo {
            store.change_objects(&changes);
        }
        assert_eq!(formulas(&store, sheet), [formula], "undo of {formula}");
    }
}

/// Recorded in Excel: a cell that a rule reads is cut to another sheet, and a rule
/// is cut there itself.
#[test]
fn a_reference_changes_its_sheet_with_the_cut() {
    let cut = |first: (u32, u32), last: (u32, u32), to| {
        let source = Area::new(cell(first.0, first.1), cell(last.0, last.1));
        Cut::new(source, to).unwrap()
    };

    let (mut store, sheets) = store_with_a_format("=$B$12>1");
    assert!(store.objects_follow_cut(sheets, cut((11, 1), (11, 1), cell(2, 7))));
    assert_eq!(formulas(&store, sheets[0]), ["='My plan'!$H$3>1"]);

    let (mut store, sheets) = store_with_a_format("='My plan'!$B2>Data!C$1");
    assert!(store.objects_follow_cut(sheets, cut((3, 0), (4, 0), cell(8, 5))));
    assert_eq!(formulas(&store, sheets[1]), ["=$B9>H$1"]);
}

/// A formula has at most 8,192 characters, and the new name is longer.
#[test]
fn a_sheet_keeps_its_name_when_a_rule_has_no_room_for_a_new_one() {
    let long = format!("='My plan'!$B$2{}", "+1".repeat(4_085));
    let (mut store, [sheet, plan]) = store_with_a_format(&long);
    store.set_formula(sheet.raw(), 0, 0, "='My plan'!A1", 0);

    assert!(!store.rename_sheet(plan.raw(), "s2", "My plan for the next year"));
    let answer = store.take_moved_objects().unwrap();
    assert!(answer.contains("formula-too-long"), "{answer}");
    assert_eq!(formulas(&store, sheet), [long]);
    assert_eq!(
        store.formula_source(sheet.raw(), 0, 0).as_deref(),
        Some("='My plan'!A1")
    );

    assert!(store.rename_sheet(plan.raw(), "s2", "Plan"));
    assert_eq!(
        store.formula_source(sheet.raw(), 0, 0).as_deref(),
        Some("=Plan!A1")
    );
}

#[test]
fn formulas_of_rules_follow_a_renamed_and_a_removed_sheet() {
    let (mut store, [sheet, plan]) = store_with_a_format("='My plan'!$B$2>data!$C$1");
    assert!(store.rename_sheet(plan.raw(), "s2", "Year's end"));
    assert_eq!(formulas(&store, sheet), ["='Year''s end'!$B$2>data!$C$1"]);

    assert!(store.remove_sheet(plan.raw()));
    assert_eq!(formulas(&store, sheet), ["=#REF!>data!$C$1"]);

    let answer = store.take_moved_objects().unwrap();
    store.change_objects(&undo_of(&answer));
    assert_eq!(formulas(&store, sheet), ["='Year''s end'!$B$2>data!$C$1"]);
}
