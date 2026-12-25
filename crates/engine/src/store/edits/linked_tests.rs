//! Linked workbooks as edits, on a real store. Excel 16.0 gave the values of missing and updated
//! links, and what Ctrl+Z does after an update.

use sheetwrite_document::{edits_from_json, EditStatus, NewIds, ProblemCode, Undo, UndoList};

use super::open_workbook::MadeEdit;
use super::tests::{apply, apply_with_ids, codes, put, store};
use super::whole_store::whole_store;
use crate::store::CellStore;

const ADD: &str = r#"[{"action":"setObject","type":"linkedWorkbook","object":{
    "name":"Budget.xlsx","address":"https://files.example/Budget.xlsx",
    "names":[{"name":"Total","formula":"Annual!$A$1:$A$3"}],
    "sheets":[{"id":"annual","name":"Annual"}]}}]"#;

/// The formulas of Excel's recording, and one with a name of the linked workbook.
fn formulas_that_wait() -> CellStore {
    let mut store = store();
    assert!(store.set_named_formula("Far", -1, "=[Budget.xlsx]Annual!$A$1:$A$3"));
    for (row, formula) in [
        "=[Budget.xlsx]Annual!A1",
        "=SUM([Budget.xlsx]Annual!A1:A3)",
        "=IFERROR([Budget.xlsx]Annual!A1,\"none\")",
        "=SUM(Far)",
        "=SUM(Budget.xlsx!Total)",
    ]
    .iter()
    .enumerate()
    {
        store.set_formula(0, row, 0, formula, 0);
    }
    store.recompute(0);
    store
}

fn changed(store: &mut CellStore, edits: &str) -> MadeEdit {
    let (result, made) = apply(store, edits);
    assert_eq!(result.status, EditStatus::Changed, "{:?}", codes(&result));
    made.unwrap()
}

fn values(rows: &str) -> String {
    format!(
        r#"[{{"action":"setLinkedValues","id":"{}","sheets":[{{"name":"Annual",
            "blocks":[{{"firstCell":"A1","values":{rows}}}]}}]}}]"#,
        NewIds::new(1).next().as_str()
    )
}

fn shown(store: &CellStore) -> Vec<String> {
    (0..5)
        .map(|row| {
            let cell = store.get_cell(0, row, 0);
            cell.string().unwrap_or_else(|| cell.num().to_string())
        })
        .collect()
}

fn sources(store: &CellStore) -> Vec<String> {
    (0..5)
        .map(|row| store.formula_source(0, row, 0).unwrap())
        .collect()
}

/// Without what every edit counts on.
fn everything(store: &CellStore) -> Vec<String> {
    let lines = whole_store(store).into_iter();
    lines
        .filter(|line| !line.starts_with("edit ") && !line.contains(" unsaved "))
        .collect()
}

fn undone(store: &mut CellStore, undo: &Undo) -> Undo {
    store.make_undo(undo).unwrap().undo
}

const MISSING: [&str; 5] = ["#REF!", "#REF!", "none", "#REF!", "#REF!"];

#[test]
fn formulas_typed_before_the_workbook_read_it_once_it_is_there() {
    let mut store = formulas_that_wait();
    assert_eq!(shown(&store), MISSING);
    let before = sources(&store);

    let added = changed(&mut store, ADD);
    let update = changed(&mut store, &values("[[1],[2],[3]]"));
    assert_eq!(shown(&store), ["1", "6", "1", "6", "6"]);
    assert_eq!(update.undo_list, UndoList::LeftOut);
    let with_values = everything(&store);

    let redo = undone(&mut store, &added.changes.undo);
    assert_eq!(shown(&store), MISSING);
    assert_eq!(sources(&store), before);

    undone(&mut store, &redo);
    assert_eq!(shown(&store), ["1", "6", "1", "6", "6"]);
    assert_eq!(everything(&store), with_values);
}

#[test]
fn more_rows_than_before_keep_every_reader() {
    let mut store = formulas_that_wait();
    changed(&mut store, ADD);
    changed(&mut store, &values("[[1],[2],[3]]"));

    let many: Vec<String> = (0..1500).map(|_| "[1,2]".to_owned()).collect();
    changed(&mut store, &values(&format!("[{}]", many.join(","))));
    store.set_formula(0, 5, 0, "=SUM([Budget.xlsx]Annual!A:B)", 0);
    store.recompute(0);
    assert_eq!(store.get_cell(0, 5, 0).num(), 4500.0);
    assert_eq!(shown(&store), ["1", "3", "1", "3", "3"]);

    // What the other workbook doesn't have any more is gone here, too.
    changed(&mut store, &values("[[5]]"));
    assert_eq!(store.get_cell(0, 5, 0).num(), 5.0);
}

#[test]
fn after_new_values_an_undo_takes_back_what_was_typed_before_them() {
    let mut store = formulas_that_wait();
    changed(&mut store, ADD);
    let typed = changed(
        &mut store,
        r#"[{"action":"writeCells","target":"Data!B1","values":"typed"}]"#,
    );
    changed(&mut store, &values("[[50]]"));

    undone(&mut store, &typed.changes.undo);
    assert_eq!(store.get_cell(0, 0, 1).string(), None);
    assert_eq!(shown(&store)[0], "50");
}

#[test]
fn another_source_is_named_by_every_formula() {
    let mut store = formulas_that_wait();
    changed(&mut store, ADD);
    changed(&mut store, &values("[[1],[2],[3]]"));
    store.set_formula(0, 5, 0, "='C:\\Old\\[Budget.xlsx]Annual'!A2", 0);
    store.recompute(0);
    let before = everything(&store);

    let id = NewIds::new(1).next();
    let rename = |name: &str| {
        format!(
            r#"[{{"action":"setObject","type":"linkedWorkbook","id":"{}","object":{{"name":"{name}"}}}}]"#,
            id.as_str()
        )
    };
    let renamed = changed(&mut store, &rename("Sales 2.xlsx"));
    assert_eq!(shown(&store), ["1", "6", "1", "6", "6"]);
    assert_eq!(sources(&store)[0], "='[Sales 2.xlsx]Annual'!A1");
    assert_eq!(sources(&store)[4], "=SUM('Sales 2.xlsx'!Total)");
    let moved = store.formula_source(0, 5, 0).unwrap();
    assert_eq!(moved, "='[Sales 2.xlsx]Annual'!A2");
    let far = store.named_formula_source("Far", -1).unwrap();
    assert_eq!(far, "='[Sales 2.xlsx]Annual'!$A$1:$A$3");

    undone(&mut store, &renamed.changes.undo);
    assert_eq!(everything(&store), before);
}

/// What people meet: a name on a linked sheet, new values with one row more, then Ctrl+Z and Ctrl+Y.
#[test]
fn a_name_reads_its_cells_after_new_values_an_undo_and_a_redo() {
    let mut store = store();
    changed(&mut store, ADD);
    changed(&mut store, &values("[[1],[2],[3]]"));
    let far = "='[Budget.xlsx]Annual'!$A$1:$A$3";
    assert!(store.set_named_formula("Far", -1, far));
    let typed = changed(
        &mut store,
        r#"[{"action":"writeCells","target":"Data!A1","values":{"formula":"=SUM(Far)"}}]"#,
    );
    assert_eq!(store.get_cell(0, 0, 0).num(), 6.0);

    changed(&mut store, &values("[[10],[20],[30],[40]]"));
    assert_eq!(store.get_cell(0, 0, 0).num(), 60.0);
    let redo = undone(&mut store, &typed.changes.undo);
    assert_eq!(store.formula_source(0, 0, 0), None);
    undone(&mut store, &redo);
    assert_eq!(store.get_cell(0, 0, 0).num(), 60.0);
    assert_eq!(store.named_formula_source("Far", -1).as_deref(), Some(far));
}

/// Recorded in Excel: all formulas name Sales, show its values, and one link is left.
#[test]
fn a_link_that_gets_the_source_of_another_becomes_one_with_it() {
    let mut store = formulas_that_wait();
    changed(&mut store, ADD);
    changed(&mut store, &values("[[1],[2],[3]]"));

    let sales_ids = NewIds::new(2);
    let sales_id = sales_ids.next();
    let add = ADD
        .replace("Budget", "Sales")
        .replace("\"annual\"", "\"sales\"");
    let fill =
        values("[[100],[101],[102]]").replace(NewIds::new(1).next().as_str(), sales_id.as_str());
    for edits in [&add, &fill] {
        let (result, _) = apply_with_ids(&mut store, edits, &NewIds::new(2));
        assert_eq!(result.status, EditStatus::Changed, "{:?}", codes(&result));
    }
    store.set_formula(0, 5, 0, "=[Sales.xlsx]Annual!A1", 0);
    assert!(store.set_named_formula("Always", -1, "='[Sales.xlsx]Annual'!$A$2"));
    store.set_formula(0, 6, 0, "=Always", 0);
    store.recompute(0);
    let always = |store: &CellStore| [5, 6].map(|row| store.get_cell(0, row, 0).num());
    let before = everything(&store);

    let change_source = |name: &str, address: &str| {
        format!(
            r#"[{{"action":"setObject","type":"linkedWorkbook","id":"{}","object":{{"name":"{name}"{address}}}}}]"#,
            NewIds::new(1).next().as_str()
        )
    };
    let other_file = change_source(
        "sales.xlsx",
        r#","address":"https://other.example/Sales.xlsx""#,
    );
    let (refused, _) = apply(&mut store, &other_file);
    assert_eq!(codes(&refused)[0].0, ProblemCode::NameTaken);

    let joined = changed(&mut store, &change_source("sales.xlsx", ""));
    assert_eq!(shown(&store), ["100", "303", "100", "303", "303"]);
    assert_eq!(always(&store), [100.0, 101.0]);
    assert_eq!(sources(&store)[0], "=[Sales.xlsx]Annual!A1");
    assert!(store.sheet_called("[Budget.xlsx]Annual").is_none());
    let after = everything(&store);

    let redo = undone(&mut store, &joined.changes.undo);
    assert_eq!(shown(&store), ["1", "6", "1", "6", "6"]);
    assert_eq!(always(&store), [100.0, 101.0]);
    assert_eq!(everything(&store), before);

    undone(&mut store, &redo);
    assert_eq!(everything(&store), after);
}

#[test]
fn a_broken_link_leaves_what_the_formulas_showed() {
    let mut store = formulas_that_wait();
    changed(&mut store, ADD);
    changed(&mut store, &values("[[1],[{\"error\":\"#N/A\"}],[3]]"));
    store.set_formula(0, 0, 2, "=[Budget.xlsx]Annual!A1:A3", 0);
    store.set_formula(0, 5, 2, "=ISNA(C2)", 0);
    store.recompute(0);
    let before = everything(&store);
    let break_links = format!(
        r#"[{{"action":"breakLinks","ids":["{}"]}}]"#,
        NewIds::new(1).next().as_str()
    );

    let lock = r#"{"id":"r1","areas":["C1:C3"],"label":"Spill"}"#;
    put(&mut store, &[("protectedRange", lock)]);
    let (refused, _) = apply(&mut store, &break_links);
    assert_eq!(codes(&refused)[0].0, ProblemCode::Protected);
    assert!(store.formula_source(0, 0, 0).is_some());
    let answer =
        store.change_objects(r#"[{"type":"protectedRange","sheetId":"s1","remove":"r1"}]"#);
    assert!(!answer.contains("refused"), "{answer}");

    let broken = changed(&mut store, &break_links);
    assert_eq!(shown(&store)[..3], ["1", "#N/A", "1"]);
    for row in 0..5 {
        assert_eq!(store.formula_source(0, row, 0), None);
        assert_eq!(store.formula_source(0, row, 2), None);
    }
    let spilled = [0, 2].map(|row| store.get_cell(0, row, 2).num());
    assert_eq!(spilled, [1.0, 3.0]);
    assert_eq!(store.get_cell(0, 5, 2).num(), 1.0, "a real error");
    assert!(
        store.sheet_called("[Budget.xlsx]Annual").is_some(),
        "Far reads it"
    );

    undone(&mut store, &broken.changes.undo);
    assert_eq!(everything(&store), before);
}

#[test]
fn a_linked_workbook_goes_only_when_nothing_reads_it() {
    let mut store = formulas_that_wait();
    changed(&mut store, ADD);
    let remove = format!(
        r#"[{{"action":"removeObject","type":"linkedWorkbook","id":"{}"}}]"#,
        NewIds::new(1).next().as_str()
    );
    let (refused, _) = apply(&mut store, &remove);
    let problem = &refused.problems.as_slice()[0];
    assert_eq!(problem.code, ProblemCode::LinkedWorkbookInUse);
    assert!(problem.message.contains("Data!A1"), "{}", problem.message);

    changed(
        &mut store,
        r#"[{"action":"clearCells","target":"Data!A1:A5"}]"#,
    );
    let (refused, _) = apply(&mut store, &remove);
    assert!(refused.problems.as_slice()[0].message.contains("Far"));

    assert!(store.remove_named_range("Far", -1));
    changed(&mut store, &remove);
    assert!(store.sheet_called("[Budget.xlsx]Annual").is_none());
}

#[test]
fn no_other_edit_reaches_the_cells_of_a_linked_sheet() {
    let mut store = formulas_that_wait();
    changed(&mut store, ADD);
    let before = everything(&store);

    let write = r#"[{"action":"writeCells","target":"'[Budget.xlsx]Annual'!A1","values":9}]"#;
    let refused = edits_from_json(write).unwrap_err();
    assert_eq!(refused.as_slice()[0].code, ProblemCode::InvalidAddress);
    let mixed = values("[[1]]").replace(
        "[{\"action\"",
        r#"[{"action":"clearCells","target":"Data!H1"},{"action""#,
    );
    let (result, _) = apply_with_ids(&mut store, &mixed, &NewIds::new(1));
    assert_eq!(codes(&result)[0].0, ProblemCode::InvalidEdit);
    assert_eq!(everything(&store), before);
}
