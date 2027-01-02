use sheetwrite_base::{Axis, Lines};

use super::{restyled, AllowedChange, JudgedCells, SheetArea, StyleRuns};
use crate::edits::locks::closed_cells::Asked;
use crate::edits::plan::tests::model::{area, Model};
use crate::edits::workbook::EditedWorkbook;
use crate::ids::SheetId;
use crate::line_runs::LineRuns;
use crate::line_settings::ColumnPatch;
use crate::record::from_json;
use crate::sheet_settings::SettingsChange;
use crate::tabs::TabChange;

#[test]
fn nothing_is_changed_beyond_the_open_cells() {
    let cells = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: area((0, 0), (3, 1)),
    };
    let closed = vec![area((2, 0), (3, 1))];
    let open = JudgedCells { cells, closed }.open();

    let [upper] = open.as_slice() else {
        panic!("rows 1 and 2 are one piece");
    };
    for (last_row, is_allowed) in [(0, true), (1, true), (2, false)] {
        let styled = StyleRuns::uniform(area((0, 0), (last_row, 1)), 1);
        let change = restyled(upper.cells(), styled);
        assert_eq!(change.is_some(), is_allowed, "{last_row}");
    }
}

/// Recorded in Excel, but for the last four: a sheet that is protected as a whole, once for
/// each permission that it gives.
#[test]
fn a_protected_sheet_says_which_settings_can_change() {
    let of_rows = |patch: &str| {
        format!(r#"{{"rows":[{{"firstIndex":2,"lastIndex":5,"settings":{patch}}}]}}"#)
    };
    let of_columns = |patch: &str| {
        format!(r#"{{"columns":[{{"firstIndex":1,"lastIndex":2,"settings":{patch}}}]}}"#)
    };
    let nothing = "{}";
    let cells = r#"{"allowsFormattingCells":true}"#;
    let rows = r#"{"allowsFormattingRows":true}"#;
    let columns = r#"{"allowsFormattingColumns":true}"#;
    let filters = r#"{"allowsFiltering":true}"#;
    let sorts = r#"{"allowsSorting":true}"#;

    let all = [nothing, cells, rows, columns, filters, sorts];
    for (change, allowed_with) in [
        (of_rows(r#"{"isHidden":true}"#), vec![rows]),
        (of_rows(r#"{"hasCollapsedGroup":true}"#), vec![rows]),
        (of_rows(r#"{"groupDepth":1}"#), vec![]),
        (of_columns(r#"{"width":20}"#), vec![columns]),
        (of_columns(r#"{"isHidden":true}"#), vec![columns]),
        (of_columns(r#"{"groupDepth":1}"#), vec![]),
        (r#"{"frozen":{"rowCount":2}}"#.to_owned(), all.to_vec()),
        (of_rows(r#"{"format":{"font":{"bold":true}}}"#), vec![cells]),
        (
            of_columns(r#"{"format":{"font":{"bold":true}}}"#),
            vec![cells],
        ),
        (r#"{"filter":null}"#.to_owned(), vec![filters]),
        (r#"{"sort":null}"#.to_owned(), vec![sorts]),
    ] {
        for protection in all {
            let model = Model {
                sheet_protection: Some(from_json(protection).unwrap()),
                ..Model::default()
            };
            let sheet = model.sheet("Data").unwrap();
            let own: SettingsChange = from_json(&change).unwrap();
            let asked = Asked::for_edit(&model.permissions);
            let judged = AllowedChange::settings(&sheet, own, &model, &asked);

            let is_allowed = allowed_with.contains(&protection);
            assert_eq!(judged.is_ok(), is_allowed, "{change} with {protection}");
        }
    }
}

/// Recorded in Excel, where every cell of the sheet was locked. Protected ranges are ours.
#[test]
fn a_protected_sheet_can_be_removed_and_one_with_a_closed_range_cannot() {
    let protected = Model {
        sheet_protection: Some(from_json("{}").unwrap()),
        ..Model::default()
    };
    let with_range = Model::default().protect(r#"{"id":"r1","areas":["B4"]}"#);

    for (model, is_allowed) in [(protected, true), (with_range, false)] {
        let sheet = model.sheet("Data").unwrap();
        let removed = vec![TabChange::Remove {
            sheet_id: sheet.sheet_id.clone(),
        }];
        let asked = Asked::for_edit(&model.permissions);
        let judged = AllowedChange::tabs(&sheet, removed, &model, &asked);
        assert_eq!(judged.is_ok(), is_allowed);
    }
}

/// One locked cell in column B stops a new format for the column, and no new width.
#[test]
fn a_column_with_a_locked_cell_keeps_its_format() {
    let range = r#"{"id":"r1","areas":["B2"],"label":"Rate"}"#;
    let model = Model {
        protected: vec![from_json(range).unwrap()],
        ..Model::default()
    };
    let sheet = model.sheet("Data").unwrap();
    let is_allowed = |column: u32, json: &str| {
        let patch: ColumnPatch = from_json(json).unwrap();
        let lines = Lines::new(Axis::Column, column, 1).unwrap();
        let change = SettingsChange::Columns(LineRuns::new([(lines, patch)]).unwrap());
        let asked = Asked::for_edit(&model.permissions);
        AllowedChange::settings(&sheet, change, &model, &asked).is_ok()
    };

    assert!(is_allowed(1, r#"{"width":20,"isHidden":true}"#));
    assert!(!is_allowed(1, r#"{"format":{"font":{"bold":true}}}"#));
    assert!(!is_allowed(1, r#"{"numberLocale":"de-DE"}"#));
    assert!(is_allowed(2, r#"{"format":{"font":{"bold":true}}}"#));
}
