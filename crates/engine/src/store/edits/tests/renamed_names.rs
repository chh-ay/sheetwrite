//! Formulas follow a defined name to its new spelling. Recorded in Excel 16.0 (build 20625), but
//! for a formula beside a sheet's own name: there Excel keeps a text that means the sheet's name.

use std::rc::Rc;

use sheetwrite_document::{
    from_json, Change, DocumentObject, ObjectChange, ObjectChanges, ObjectScope, SheetId, Table,
    Undo,
};

use super::{apply, clear, codes, store, write};
use crate::eval::custom::CustomFunction;
use crate::store::edits::confirmed_changes::changes_of;
use crate::store::CellStore;
use crate::tests::support::{formula_text, number, shown as value_shown};
use crate::types::Value;

/// `Data` and `Notes`, with the names of the workbook `Total` (100) and `Extra` (99).
fn workbook() -> CellStore {
    let mut store = store();
    let notes = store.add_sheet(8, 12);
    store.set_sheet_name(notes, "s2", "Notes");
    let names = [("n1", "Total", "=100"), ("n2", "Extra", "=99")];
    for (id, name, formula) in names {
        define(&mut store, "", id, name, formula);
    }
    store
}

/// `of_sheet` is empty for a name of the workbook.
fn define(store: &mut CellStore, of_sheet: &str, id: &str, name: &str, formula: &str) {
    let answer = store.change_objects(&format!(
        r#"[{{"type":"name",{of_sheet}"put":{{"id":"{id}","name":"{name}","target":{{"formula":"{formula}"}}}}}}]"#
    ));
    assert!(!answer.contains("\"code\""), "{answer}");
}

/// `Data` also has a `Rate` of its own (7).
fn with_own_rate() -> CellStore {
    let mut store = workbook();
    define(&mut store, r#""sheetId":"s1","#, "own", "Rate", "=7");
    store
}

fn put(store: &mut CellStore, changes: &str) {
    let answer = store.change_objects(changes);
    assert!(!answer.contains("\"code\""), "{answer}");
}

/// A table in C1:C3 of `Data` with the column `Units`.
fn table_called(name: &str) -> String {
    format!(
        r#"{{"id":"t1","name":"{name}","area":"C1:C3","columns":[{{"id":"a","name":"Units"}}]}}"#
    )
}

fn sales_called(name: &str) -> String {
    let table = table_called(name);
    format!(r#"{{"type":"table","sheetId":"s1","put":{table}}}"#)
}

/// The table under this name and a name of the workbook, in one change.
fn confirm_together(store: &mut CellStore, table_name: &str, name: &str) {
    let table: Table = from_json(&table_called(table_name)).unwrap();
    let changes = ObjectChanges::new(vec![
        ObjectChange::Put {
            scope: ObjectScope::Sheet(SheetId::new("s1").unwrap()),
            object: DocumentObject::Table(Box::new(table)),
        },
        ObjectChange::Put {
            scope: ObjectScope::Workbook,
            object: DocumentObject::DefinedName(from_json(name).unwrap()),
        },
    ]);
    let change = Change::Document(changes.unwrap().into());
    store.make_confirmed(&[change]).unwrap();
}

fn rename(names: &[(&str, &str)]) -> String {
    let edits: Vec<_> = names
        .iter()
        .map(|(id, name)| {
            format!(
                r#"{{"action":"setObject","type":"name","id":"{id}","object":{{"name":"{name}"}}}}"#
            )
        })
        .collect();
    format!("[{}]", edits.join(","))
}

fn make(store: &mut CellStore, edits: &str) -> Undo {
    let (result, made) = apply(store, edits);
    assert_eq!(codes(&result), [], "{edits}");
    made.unwrap().changes.undo
}

fn type_formula(store: &mut CellStore, cell: &str, formula: &str) {
    make(
        store,
        &write(cell, &format!(r#"[[{{"formula":"{formula}"}}]]"#)),
    );
}

/// The formula and the value of the first cell of a sheet.
fn first_cell(store: &CellStore, sheet: u32) -> (String, f64) {
    (formula_text(store, sheet, 0, 0), number(store, sheet, 0, 0))
}

fn shown(text: &str, value: f64) -> (String, f64) {
    (text.to_owned(), value)
}

#[test]
fn a_formula_follows_its_name_and_comes_back_with_an_undo() {
    for (typed, names, expected, value) in [
        ("=Total+1", &[("n1", "Orders")][..], "=Orders+1", 101.0),
        // Another name takes the old spelling in the same edit.
        (
            "=Total+1",
            &[("n1", "Orders"), ("n2", "Total")],
            "=Orders+1",
            101.0,
        ),
        (
            "=Total*2+Extra",
            &[("n1", "Spare"), ("n2", "Total"), ("n1", "Extra")],
            "=Extra*2+Total",
            299.0,
        ),
        (
            "=Notes!Total+1",
            &[("n1", "Orders")],
            "=Notes!Orders+1",
            101.0,
        ),
        // A variable would take the name.
        (
            "=LET(rate,3,rate+Total)",
            &[("n1", "Rate")],
            "=LET(rate,3,rate+[0]!Rate)",
            103.0,
        ),
    ] {
        let mut store = workbook();
        type_formula(&mut store, "Data!A1", typed);
        let before = first_cell(&store, 0);
        let mut other = workbook();
        type_formula(&mut other, "Data!A1", typed);

        let undo = make(&mut store, &rename(names));

        assert_eq!(first_cell(&store, 0), shown(expected, value), "{typed}");
        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(first_cell(&store, 0), before, "undo of {names:?}");
        other.make_confirmed(&changes_of(&redo)).unwrap();
        assert_eq!(first_cell(&other, 0), shown(expected, value), "{typed}");

        // The same text, typed again, means the same.
        store.make_undo(&redo).unwrap();
        make(&mut store, &clear("Data!A1"));
        type_formula(&mut store, "Data!A1", expected);
        assert_eq!(first_cell(&store, 0), shown(expected, value), "{typed}");
    }
}

#[test]
fn a_call_follows_the_name_of_its_function() {
    let mut store = workbook();
    define(&mut store, "", "f", "Double", "=LAMBDA(x,x*2)");
    type_formula(&mut store, "Data!A1", "=Double(3)+SUM(1,2)");

    let undo = make(&mut store, &rename(&[("f", "Twofold")]));

    assert_eq!(first_cell(&store, 0), shown("=Twofold(3)+SUM(1,2)", 9.0));
    store.make_undo(&undo).unwrap();
    assert_eq!(first_cell(&store, 0), shown("=Double(3)+SUM(1,2)", 9.0));
}

#[test]
fn a_call_goes_on_running_the_function_of_the_workbook() {
    let mut store = workbook();
    define(&mut store, "", "f", "Double", "=LAMBDA(x,x*2)");
    let of_data = r#""sheetId":"s1","#;
    define(&mut store, of_data, "own", "Times", "=LAMBDA(x,x*10)");
    type_formula(&mut store, "Data!A1", "=Double(3)+1");

    let undo = make(&mut store, &rename(&[("f", "Times")]));

    assert_eq!(first_cell(&store, 0), shown("=[0]!Times(3)+1", 7.0));
    store.make_undo(&undo).unwrap();
    assert_eq!(first_cell(&store, 0), shown("=Double(3)+1", 7.0));
}

/// A word before a bracket means the function, whatever names there are.
#[test]
fn a_called_name_can_get_the_name_of_a_function() {
    let of_data = r#""sheetId":"s1","#;
    for (of_sheet, typed, new_name, expected, value) in [
        ("", "=Twice(3)+1", "Sum", "=[0]!Sum(3)+1", 7.0),
        ("", "=Twice(3)+1", "TextJoin", "=[0]!TextJoin(3)+1", 7.0),
        (
            "",
            "=Twice(Total)+Total",
            "Let",
            "=[0]!Let(Total)+Total",
            300.0,
        ),
        (
            "",
            "=SUM(MAP(D1:D2,Twice))",
            "Abs",
            "=SUM(MAP(D1:D2,Abs))",
            6.0,
        ),
        (of_data, "=Twice(3)+1", "Sum", "=Data!Sum(3)+1", 7.0),
    ] {
        let mut store = workbook();
        define(&mut store, of_sheet, "f", "Twice", "=LAMBDA(x,x*2)");
        make(&mut store, &write("Data!D1:D2", "[[1],[2]]"));
        type_formula(&mut store, "Data!A1", typed);
        let before = first_cell(&store, 0);
        let edit = if of_sheet.is_empty() {
            rename(&[("f", new_name)])
        } else {
            format!(
                r#"[{{"action":"setObject","sheetName":"Data","type":"name","id":"f","object":{{"name":"{new_name}"}}}}]"#
            )
        };

        let undo = make(&mut store, &edit);

        assert_eq!(first_cell(&store, 0), shown(expected, value), "{typed}");
        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(first_cell(&store, 0), before, "undo of {new_name}");
        store.make_undo(&redo).unwrap();
        assert_eq!(first_cell(&store, 0), shown(expected, value), "redo");
    }
}

/// While the name exists, the engine lets it come before the app's function.
#[test]
fn a_call_of_the_apps_function_keeps_its_text_when_a_name_gets_its_spelling() {
    let mut store = workbook();
    let own = CustomFunction {
        implementation: Rc::new(|_, _| Value::Number(50.0)),
        volatile: false,
    };
    assert!(store.install_custom_function("Own", own));
    define(&mut store, "", "f", "Twice", "=LAMBDA(x,x*2)");
    type_formula(&mut store, "Data!A1", "=Twice(3)");
    type_formula(&mut store, "Notes!A1", "=Own(3)");

    let undo = make(&mut store, &rename(&[("f", "Own")]));

    assert_eq!(first_cell(&store, 0), shown("=[0]!Own(3)", 6.0));
    assert_eq!(formula_text(&store, 1, 0, 0), "=Own(3)");
    let redo = store.make_undo(&undo).unwrap().undo;
    assert_eq!(first_cell(&store, 0), shown("=Twice(3)", 6.0));
    assert_eq!(first_cell(&store, 1), shown("=Own(3)", 50.0));
    store.make_undo(&redo).unwrap();
    assert_eq!(first_cell(&store, 0), shown("=[0]!Own(3)", 6.0));
}

/// Many everyday names are spelled like a function.
#[test]
fn a_name_that_is_not_called_needs_no_form_of_its_own() {
    for (typed, expected) in [
        ("=Total*2", "=Rate*2"),
        ("=MAX(Total,1)*2", "=MAX(Rate,1)*2"),
    ] {
        let mut store = workbook();
        type_formula(&mut store, "Data!A1", typed);

        let undo = make(&mut store, &rename(&[("n1", "Rate")]));

        assert_eq!(first_cell(&store, 0), shown(expected, 200.0));
        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(first_cell(&store, 0), shown(typed, 200.0));
        store.make_undo(&redo).unwrap();
        assert_eq!(first_cell(&store, 0), shown(expected, 200.0));
    }
}

/// `[0]!Let(Total,3)` is a call of the name, so it declares no variable `Total`.
#[test]
fn a_name_called_let_declares_no_variables() {
    let mut store = workbook();
    define(&mut store, "", "f", "Let", "=LAMBDA(x,y,z,x+y+z)");
    type_formula(&mut store, "Data!A1", "=[0]!Let(Total,1,Total)");

    make(&mut store, &rename(&[("n1", "Orders")]));

    let expected = shown("=[0]!Let(Orders,1,Orders)", 201.0);
    assert_eq!(first_cell(&store, 0), expected);
}

/// A formula of the workbook is read on every sheet, also on the one with a `Rate` of its own.
#[test]
fn formulas_of_names_and_rules_follow_too() {
    let mut store = with_own_rate();
    define(&mut store, "", "twice", "Twice", "=Total*2");
    for (sheet, id) in [("s1", "v1"), ("s2", "v2")] {
        let rule = format!(
            r#"[{{"type":"validationRule","sheetId":"{sheet}","put":{{"id":"{id}","areas":["C1"],"condition":{{"formula":"=Total>4"}},"alert":{{"style":"stop"}}}}}}]"#
        );
        assert!(!store.change_objects(&rule).contains("\"code\""));
    }
    type_formula(&mut store, "Data!A1", "=Twice+1");
    let texts = |store: &CellStore| {
        let names = store.document().own_name(&ObjectScope::Workbook, "Twice");
        let rules = [0, 1].map(|sheet| store.sheet_objects(sheet, "validationRule").unwrap());
        (format!("{:?}", names.unwrap().target), rules)
    };
    let before = texts(&store);

    let undo = make(&mut store, &rename(&[("n1", "Rate")]));

    assert_eq!(first_cell(&store, 0), shown("=Twice+1", 201.0));
    let (name, [on_data, on_notes]) = texts(&store);
    assert!(name.contains("=[0]!Rate*2"), "{name}");
    assert!(on_data.contains("=[0]!Rate>4"), "{on_data}");
    assert!(on_notes.contains("=Rate>4"), "{on_notes}");
    store.make_undo(&undo).unwrap();
    assert_eq!(texts(&store), before);
    assert_eq!(first_cell(&store, 0), shown("=Twice+1", 201.0));
}

/// The formula of `Twice` means another name on each sheet then, as when a name is added. A rule
/// belongs to one sheet, so it goes on reading the same name.
#[test]
fn a_sheets_own_name_comes_first_in_a_formula_of_the_workbook() {
    let mut store = with_own_rate();
    define(&mut store, "", "twice", "Twice", "=Total*2");
    let rule = r#"[{"type":"validationRule","sheetId":"s1","put":{"id":"v1","areas":["C1"],"condition":{"formula":"=Total>Rate"},"alert":{"style":"stop"}}}]"#;
    put(&mut store, rule);
    type_formula(&mut store, "Data!A1", "=Twice+1");
    let texts = |store: &CellStore| {
        let name = store.document().own_name(&ObjectScope::Workbook, "Twice");
        let rules = store.sheet_objects(0, "validationRule").unwrap();
        (format!("{:?}", name.unwrap().target), rules)
    };
    let before = texts(&store);
    let edit = r#"[{"action":"setObject","sheetName":"Data","type":"name","id":"own","object":{"name":"Total"}}]"#;

    let undo = make(&mut store, edit);

    assert_eq!(first_cell(&store, 0), shown("=Twice+1", 15.0));
    let (name, rules) = texts(&store);
    assert!(name.contains("=Total*2"), "{name}");
    assert!(rules.contains("=[0]!Total>Total"), "{rules}");
    store.make_undo(&undo).unwrap();
    assert_eq!(texts(&store), before);
    assert_eq!(first_cell(&store, 0), shown("=Twice+1", 201.0));
}

/// No text of `Twice` could keep both sheets, so it stays, and the undo brings everything back.
#[test]
fn a_formula_that_means_another_name_on_each_sheet_keeps_its_text() {
    let own = r#"[{"action":"setObject","sheetName":"Data","type":"name","id":"own","object":{"name":"Local"}}]"#;
    let of_workbook = rename(&[("n1", "Factor")]);
    for (formula, edit, on_data, on_notes) in [
        ("=Rate*2", own, "201", "201"),
        ("=Rate*2", &of_workbook, "15", "#NAME?"),
        ("=[0]!Rate*2", own, "201", "201"),
        ("=[0]!Rate*2", &of_workbook, "201", "201"),
    ] {
        let mut store = with_own_rate();
        make(&mut store, &rename(&[("n1", "Rate")]));
        define(&mut store, "", "twice", "Twice", formula);
        type_formula(&mut store, "Data!A1", "=Twice+1");
        type_formula(&mut store, "Notes!A1", "=Twice+1");
        let state = |store: &CellStore| {
            let name = store.document().own_name(&ObjectScope::Workbook, "Twice");
            let text = format!("{:?}", name.unwrap().target);
            (text, [0, 1].map(|sheet| value_shown(store, sheet, 0, 0)))
        };
        let before = state(&store);

        let undo = make(&mut store, edit);

        let after = state(&store);
        assert_eq!(after.1, [on_data, on_notes], "{formula}, {edit}");
        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(state(&store), before, "undo of {formula}, {edit}");
        store.make_undo(&redo).unwrap();
        assert_eq!(state(&store), after, "redo of {formula}, {edit}");
    }
}

/// They hold the name alone, as a text that is no formula.
/// They hold the name alone, as a text that is no formula.
#[test]
fn charts_and_sparklines_follow_the_name_that_they_read() {
    let chart = r#"{"id":"c1","anchor":{"span":{"from":{"cell":"E5","xOffsetInEmu":0,"yOffsetInEmu":0},"to":{"cell":"G9","xOffsetInEmu":0,"yOffsetInEmu":0}}},"layer":2,"chartType":"column","data":{"series":[{"name":{"cells":{"name":"Extra"}},"values":{"cells":{"name":"Total"}},"categories":{"cells":{"name":"Notes!Total"}}}]}}"#;
    let sparklines = r#"{"id":"g1","sparklineType":"line","sparklines":[{"cell":"D1","source":{"name":"Total"}}],"dates":{"name":"Extra"}}"#;
    for (new_name, alone) in [("Orders", "Orders"), ("Rate", "[0]!Rate")] {
        let mut store = with_own_rate();
        put(
            &mut store,
            &format!(
                r#"[{{"type":"chart","sheetId":"s1","put":{chart}}},{{"type":"sparklineGroup","sheetId":"s1","put":{sparklines}}}]"#
            ),
        );
        let texts = |store: &CellStore| {
            ["chart", "sparklineGroup"].map(|kind| store.sheet_objects(0, kind).unwrap())
        };
        let before = texts(&store);

        let undo = make(&mut store, &rename(&[("n1", new_name)]));

        let after = texts(&store);
        let on_notes = format!(r#""categories":{{"cells":{{"name":"Notes!{new_name}"}}}}"#);
        for (text, expected) in [
            (
                &after[0],
                format!(r#""values":{{"cells":{{"name":"{alone}"}}}}"#),
            ),
            (&after[0], on_notes),
            (&after[0], r#""name":{"cells":{"name":"Extra"}}"#.to_owned()),
            (&after[1], format!(r#""source":{{"name":"{alone}"}}"#)),
            (&after[1], r#""dates":{"name":"Extra"}"#.to_owned()),
        ] {
            assert!(text.contains(&expected), "{expected} in {text}");
        }
        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(texts(&store), before, "undo");
        store.make_undo(&redo).unwrap();
        assert_eq!(texts(&store), after, "redo");
    }
}

/// `=ROWS(Sales)+Total` names both alone, so their texts can't be told apart halfway.
#[test]
fn a_table_and_a_name_can_trade_their_names() {
    let start = || {
        let mut store = workbook();
        make(&mut store, &write("Data!C1:C3", r#"[["Units"],[2],[3]]"#));
        put(&mut store, &format!("[{}]", sales_called("Sales")));
        type_formula(
            &mut store,
            "Data!A1",
            "=ROWS(Sales)+SUM(Sales[Units])+Total",
        );
        let rule = r#"[{"type":"validationRule","sheetId":"s1","put":{"id":"v1","areas":["D1"],"condition":{"formula":"=ROWS(Sales)>Total"},"alert":{"style":"stop"}}}]"#;
        put(&mut store, rule);
        store
    };
    let texts = |store: &CellStore| {
        let rules = store.sheet_objects(0, "validationRule").unwrap();
        (first_cell(store, 0), rules)
    };
    let assert_traded = |store: &CellStore, how: &str| {
        let (cell, rules) = texts(store);
        let traded = "=ROWS(Total)+SUM(Total[Units])+Sales";
        assert_eq!(cell, shown(traded, 107.0), "{how}");
        assert!(rules.contains("=ROWS(Total)>Sales"), "{how}: {rules}");
    };

    let rename_table = |name: &str| {
        format!(
            r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{{"name":"{name}"}}}}"#
        )
    };
    let rename_name = rename(&[("n1", "Sales")]);
    let name_only = &rename_name[1..rename_name.len() - 1];
    let edits = format!(
        "[{},{name_only},{}]",
        rename_table("Spare"),
        rename_table("Total")
    );
    let mut store = start();
    let before = texts(&store);
    let undo = make(&mut store, &edits);
    assert_traded(&store, "three edits");
    let redo = store.make_undo(&undo).unwrap().undo;
    assert_eq!(texts(&store), before, "undo");
    let mut other = start();
    other.make_confirmed(&changes_of(&redo)).unwrap();
    assert_traded(&other, "somebody else's");
    store.make_undo(&redo).unwrap();
    assert_traded(&store, "redo");

    let mut at_once = start();
    let name = r#"{"id":"n1","name":"Sales","target":{"formula":"=100"}}"#;
    confirm_together(&mut at_once, "Total", name);
    assert_traded(&at_once, "one change");
}

/// Somebody else's table and name arrive as one change. The table is new, or takes the name of a
/// function.
#[test]
fn a_table_that_takes_the_old_name_of_another_takes_none_of_its_formulas() {
    let mut store = workbook();
    make(&mut store, &write("Data!C1:C3", r#"[["Units"],[2],[3]]"#));
    type_formula(&mut store, "Data!A1", "=Total+1");
    let name = r#"{"id":"n1","name":"Orders","target":{"formula":"=100"}}"#;
    confirm_together(&mut store, "Total", name);
    assert_eq!(first_cell(&store, 0), shown("=Orders+1", 101.0));

    let mut with_function = workbook();
    make(
        &mut with_function,
        &write("Data!C1:C3", r#"[["Units"],[2],[3]]"#),
    );
    define(&mut with_function, "", "f", "Double", "=LAMBDA(x,x*2)");
    put(&mut with_function, &format!("[{}]", sales_called("Sales")));
    type_formula(&mut with_function, "Data!A1", "=ROWS(Sales)+Double(3)");
    let function = r#"{"id":"f","name":"Sales","target":{"formula":"=LAMBDA(x,x*2)"}}"#;
    confirm_together(&mut with_function, "Double", function);
    let expected = shown("=ROWS(Double)+Sales(3)", 8.0);
    assert_eq!(first_cell(&with_function, 0), expected);
}

#[test]
fn a_table_and_a_name_are_renamed_in_one_list() {
    let mut store = workbook();
    make(&mut store, &write("Data!C1:C3", r#"[["Units"],[2],[3]]"#));
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"C1:C3","columns":[{"id":"a","name":"Units"}]}}]"#;
    assert!(!store.change_objects(table).contains("\"code\""));
    type_formula(&mut store, "Data!A1", "=SUM(Sales[Units])+Total");
    let rename_table = r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Orders"}}"#;
    let rename_name = rename(&[("n1", "Sales")]);
    let both = format!("[{rename_table},{}", &rename_name[1..]);

    let undo = make(&mut store, &both);

    assert_eq!(
        first_cell(&store, 0),
        shown("=SUM(Orders[Units])+Sales", 105.0)
    );
    store.make_undo(&undo).unwrap();
    assert_eq!(
        first_cell(&store, 0),
        shown("=SUM(Sales[Units])+Total", 105.0)
    );
}

/// Without this, the text would mean the sheet's own name, and the value would change later.
#[test]
fn a_formula_beside_a_name_of_its_sheet_goes_on_reading_that_of_the_workbook() {
    let mut store = with_own_rate();
    type_formula(&mut store, "Data!A1", "=Total+1");
    type_formula(&mut store, "Notes!A1", "=Total+1");

    let undo = make(&mut store, &rename(&[("n1", "Rate")]));

    assert_eq!(first_cell(&store, 0), shown("=[0]!Rate+1", 101.0));
    assert_eq!(first_cell(&store, 1), shown("=Rate+1", 101.0));
    store.make_undo(&undo).unwrap();
    assert_eq!(first_cell(&store, 0), shown("=Total+1", 101.0));
    assert_eq!(first_cell(&store, 1), shown("=Total+1", 101.0));
}

/// Excel writes the same into its files for a name of the workbook.
#[test]
fn a_name_of_the_workbook_can_be_read_where_every_sheet_has_its_own() {
    let mut store = with_own_rate();
    define(&mut store, r#""sheetId":"s2","#, "own2", "Rate", "=8");
    type_formula(&mut store, "Data!A1", "=Total+1");

    make(&mut store, &rename(&[("n1", "Rate")]));

    assert_eq!(first_cell(&store, 0), shown("=[0]!Rate+1", 101.0));
    type_formula(&mut store, "Notes!A1", "=[0]!Rate+1");
    assert_eq!(first_cell(&store, 1), shown("=[0]!Rate+1", 101.0));
}

/// Both are allowed in Excel. After a rename, it goes on showing 101 until it calculates everything
/// again, and then 8. An added name counts at once.
#[test]
fn a_sheets_own_name_can_get_a_name_that_the_workbook_has() {
    let renamed = r#"[{"action":"setObject","sheetName":"Data","type":"name","id":"own","object":{"name":"Total"}}]"#;
    let added = r#"[{"action":"setObject","sheetName":"Data","type":"name","object":{"name":"Total","target":{"formula":"=7"}}}]"#;
    for edit in [renamed, added] {
        let mut store = with_own_rate();
        type_formula(&mut store, "Data!A1", "=Total+1");
        type_formula(&mut store, "Notes!A1", "=Total+1");
        type_formula(&mut store, "Data!B1", "=Rate+1");
        type_formula(&mut store, "Notes!B1", "=Data!Rate+1");
        let cells = |store: &CellStore| {
            [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(sheet, column)| {
                let text = formula_text(store, sheet, 0, column);
                (text, number(store, sheet, 0, column))
            })
        };
        let before = cells(&store);

        let undo = make(&mut store, edit);

        let after = cells(&store);
        let [on_data, on_notes, own, own_from_notes] = after.clone();
        assert_eq!(on_notes, shown("=Total+1", 101.0), "{edit}");
        if edit == renamed {
            assert_eq!(on_data, shown("=[0]!Total+1", 101.0));
            assert_eq!(own, shown("=Total+1", 8.0));
            assert_eq!(own_from_notes, shown("=Data!Total+1", 8.0));
        } else {
            assert_eq!(on_data, shown("=Total+1", 8.0));
        }
        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(cells(&store), before, "undo of {edit}");
        store.make_undo(&redo).unwrap();
        assert_eq!(cells(&store), after, "redo of {edit}");
    }
}

#[test]
fn a_name_that_the_workbook_does_not_have_is_an_error() {
    let mut store = with_own_rate();
    for typed in ["=[0]!Rate+1", "=[0]!rate+1", "=[0]!Nothing"] {
        type_formula(&mut store, "Data!A1", typed);

        assert_eq!(formula_text(&store, 0, 0, 0), typed);
        let value = crate::tests::support::shown(&store, 0, 0, 0);
        assert_eq!(value, "#NAME?", "{typed}");
    }

    define(&mut store, "", "late", "Rate", "=100");
    type_formula(&mut store, "Data!A1", "=[0]!rate+1");
    assert_eq!(first_cell(&store, 0), shown("=[0]!rate+1", 101.0));
}

/// The text stays when nothing stands in its way any more.
#[test]
fn a_formula_that_names_the_workbook_stays_when_the_sheets_own_name_goes() {
    let mut store = with_own_rate();
    type_formula(&mut store, "Data!A1", "=Total+1");
    make(&mut store, &rename(&[("n1", "Rate")]));

    let remove = r#"[{"action":"removeObject","sheetName":"Data","type":"name","id":"own"}]"#;
    make(&mut store, remove);

    assert_eq!(first_cell(&store, 0), shown("=[0]!Rate+1", 101.0));
}

#[test]
fn formulas_follow_a_name_that_belongs_to_a_sheet() {
    let mut store = with_own_rate();
    type_formula(&mut store, "Data!A1", "=Rate+1");
    type_formula(&mut store, "Notes!A1", "=Data!Rate+1");
    let edit = r#"[{"action":"setObject","sheetName":"Data","type":"name","id":"own","object":{"name":"Local"}}]"#;

    let undo = make(&mut store, edit);

    assert_eq!(first_cell(&store, 0), shown("=Local+1", 8.0));
    assert_eq!(first_cell(&store, 1), shown("=Data!Local+1", 8.0));
    store.make_undo(&undo).unwrap();
    assert_eq!(first_cell(&store, 0), shown("=Rate+1", 8.0));
    assert_eq!(first_cell(&store, 1), shown("=Data!Rate+1", 8.0));
}
