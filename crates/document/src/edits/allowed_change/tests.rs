use sheetwrite_base::{Axis, Lines};

use super::{restyled, AllowedChange, JudgedCells, SheetArea, StyleRuns};
use crate::edits::plan::tests::model::{area, Model};
use crate::edits::workbook::EditedWorkbook;
use crate::ids::SheetId;
use crate::line_runs::LineRuns;
use crate::line_settings::ColumnPatch;
use crate::record::from_json;
use crate::sheet_settings::SettingsChange;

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
        AllowedChange::settings(&sheet, change, &model, &model.permissions).is_ok()
    };

    assert!(is_allowed(1, r#"{"width":20,"isHidden":true}"#));
    assert!(!is_allowed(1, r#"{"format":{"font":{"bold":true}}}"#));
    assert!(!is_allowed(1, r#"{"numberLocale":"de-DE"}"#));
    assert!(is_allowed(2, r#"{"format":{"font":{"bold":true}}}"#));
}
