//! Each edit of sheets, rows, columns and settings after each other one, in one edit and in two,
//! with undo and redo.

use sheetwrite_document::{to_json, NewIds, Opening, Undo};

use super::two_sheets;
use crate::store::edits::tests::{apply_with_ids, codes};
use crate::store::CellStore;
use crate::tests::support::{formula_text, number, string};

const ACTIONS: [&str; 34] = [
    r#"{"action":"addSheet","sheetName":"Later"}"#,
    r#"{"action":"addSheet","sheetName":"More","settings":{"tabIndex":0,"frozenColumnCount":1}}"#,
    r#"{"action":"addSheet","sheetName":"Board","kind":"dashboard"}"#,
    r#"{"action":"removeSheet","sheetName":"Data"}"#,
    r#"{"action":"removeSheet","sheetName":"Sum"}"#,
    r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"name":"Plan"}}"#,
    r#"{"action":"updateSheetSettings","sheetName":"Sum","settings":{"name":"Later"}}"#,
    r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"tabIndex":1}}"#,
    r#"{"action":"updateSheetSettings","sheetName":"Sum","settings":{"tabIndex":0,"visibility":"hidden"}}"#,
    r##"{"action":"updateSheetSettings","sheetName":"Data","settings":{"tabColor":"#ff0000"}}"##,
    r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"frozenRowCount":3,"frozenColumnCount":1}}"#,
    r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"frozenRowCount":0}}"#,
    r#"{"action":"setRowLayout","target":"Data!2:4","hidden":true}"#,
    r#"{"action":"setRowLayout","target":"Data!1:3","hidden":false}"#,
    r#"{"action":"setRowLayout","target":"Data!3:3","heightInPixels":40}"#,
    r#"{"action":"setRowLayout","target":"Data!2:5","groupDepth":1}"#,
    r#"{"action":"setRowLayout","target":"Data!3:4","groupDepth":2,"hidden":true}"#,
    r#"{"action":"setColumnLayout","target":"Data!B:B","widthInPixels":80}"#,
    r#"{"action":"setColumnLayout","target":"Data!B:C","hidden":true}"#,
    r#"{"action":"setColumnLayout","target":"Data!C:C","name":"price"}"#,
    r#"{"action":"setColumnLayout","target":"Data!A:A","name":"price"}"#,
    r#"{"action":"setColumnLayout","target":"Data!A:B","numberLocale":"de-DE"}"#,
    r#"{"action":"setColumnLayout","target":"Data!E:F","groupDepth":1,"hidden":true}"#,
    r#"{"action":"updateWorkbookSettings","settings":{"iterativeCalculation":true,"maxIterations":3}}"#,
    r#"{"action":"insertCells","target":"Data!2:3"}"#,
    r#"{"action":"insertCells","target":"Data!B:B"}"#,
    r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    r#"{"action":"deleteCells","target":"Data!A:A"}"#,
    r#"{"action":"deleteCells","target":"Data!3:5"}"#,
    r#"{"action":"moveCells","source":"Data!2:2","startCell":"Data!A6","destinationMode":"insert"}"#,
    r#"{"action":"moveCells","source":"Data!A:A","startCell":"Data!H1","destinationMode":"insert"}"#,
    r#"{"action":"moveCells","source":"Data!2:3","startCell":"Data!A8"}"#,
    r#"{"action":"sortRows","target":"Data!A1:A3","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
    r#"{"action":"writeCells","target":"Data!H1:H3","values":[[{"formula":"=Later!A1"}],[{"formula":"=SUM(Sum!A1:A4)"}],[{"formula":"=H3+1"}]]}"#,
];

/// Every tab with its settings and its filled cells, and the settings of the workbook. A sheet
/// stands under its name: two lists can give a new one different ids.
fn shown(store: &CellStore) -> Vec<String> {
    let document = store.objects.document();
    let mut lines = vec![format!(
        "workbook: {}",
        to_json(document.workbook_settings())
    )];
    for (place, tab) in document.tabs().as_slice().iter().enumerate() {
        let name = tab.name.as_str();
        let look = (tab.visibility, tab.kind, to_json(&tab.color));
        lines.push(format!("{name}: tab {place} {look:?}"));
        if let Some(settings) = document.settings(&tab.sheet_id) {
            lines.push(format!("{name}: {}", to_json(settings)));
        }

        let sheet = store.tabs.with_id(&tab.sheet_id).unwrap();
        let cells = &store.sheets[sheet].cells;
        let places = (0..cells.row_count())
            .flat_map(|row| (0..cells.n_cols()).map(move |column| (row, column)));
        for (row, column) in places {
            let formula = formula_text(store, sheet.raw(), row, column);
            let text = string(store, sheet.raw(), row, column);
            let value = number(store, sheet.raw(), row, column);
            if !formula.is_empty() || text.is_some() || value != 0.0 {
                lines.push(format!(
                    "{name}: {row},{column} {formula:?} {text:?} {value}"
                ));
            }
        }
    }
    lines
}

fn differences(what: &str, store: &CellStore, expected: &[String]) -> Vec<String> {
    let now = shown(store);
    let missing = expected.iter().filter(|line| !now.contains(line));
    let extra = now.iter().filter(|line| !expected.contains(line));
    missing
        .map(|line| format!("  {what}: misses {line}"))
        .chain(extra.map(|line| format!("  {what}: has {line}")))
        .collect()
}

/// `None` when the edits are refused. Then nothing has changed.
fn try_to_make(store: &mut CellStore, edits: &str, new_ids: &NewIds) -> Option<Undo> {
    let before = shown(store);
    let (result, made) = apply_with_ids(store, edits, new_ids);
    if made.is_none() {
        assert_eq!(shown(store), before, "{edits}: {:?}", codes(&result));
    }
    made.map(|edit| edit.changes.undo)
}

/// `None` when one of the two is refused, or the second one has nothing left to change.
fn differences_of_pair(start: &[String], first: &str, second: &str) -> Option<Vec<String>> {
    let new_ids = NewIds::new(Opening::new(1));
    let mut apart = two_sheets();
    let undo_first = try_to_make(&mut apart, &format!("[{first}]"), &new_ids)?;
    let between = shown(&apart);
    let undo_second = try_to_make(&mut apart, &format!("[{second}]"), &new_ids)?;
    let end = shown(&apart);

    let mut together = two_sheets();
    let both = format!("[{first},{second}]");
    let undo_both = try_to_make(&mut together, &both, &NewIds::new(Opening::new(1)))?;
    let mut wrong = differences("one edit", &together, &end);

    for turn in 1..=2 {
        let redo_second = apart.make_undo(&undo_second).unwrap().undo;
        wrong.extend(differences(
            &format!("undo of the second, {turn}"),
            &apart,
            &between,
        ));
        let redo_first = apart.make_undo(&undo_first).unwrap().undo;
        wrong.extend(differences(&format!("undo of both, {turn}"), &apart, start));
        apart.make_undo(&redo_first).unwrap();
        wrong.extend(differences(
            &format!("redo of the first, {turn}"),
            &apart,
            &between,
        ));
        apart.make_undo(&redo_second).unwrap();
        wrong.extend(differences(&format!("redo of both, {turn}"), &apart, &end));
    }

    let redo_both = together.make_undo(&undo_both).unwrap().undo;
    wrong.extend(differences("undo of one edit", &together, start));
    together.make_undo(&redo_both).unwrap();
    wrong.extend(differences("redo of one edit", &together, &end));
    Some(wrong)
}

#[test]
fn two_changes_of_sheets_do_the_same_in_one_edit_and_in_two() {
    let start = shown(&two_sheets());
    let mut compared = 0;
    let mut never_second = ACTIONS.to_vec();
    let mut wrong = Vec::new();
    let all = ACTIONS
        .iter()
        .flat_map(|first| ACTIONS.map(|second| (*first, second)));
    for (first, second) in all {
        if let Some(found) = differences_of_pair(&start, first, second) {
            compared += 1;
            never_second.retain(|action| *action != second);
            if !found.is_empty() {
                wrong.push(format!("{first}\n{second}\n{}", found.join("\n")));
            }
        }
    }
    assert!(compared > 700, "{compared}");
    assert!(never_second.is_empty(), "{never_second:#?}");
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n\n")
    );
}
