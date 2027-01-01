//! Throwaway: I edit a table, somebody else changes the same table, I undo and redo. What they
//! did has to stay, or the result has to say so. And names that only a file can have.

use sheetwrite_document::{Change, EditStatus, UndoOptions};

use super::challenge_tables::fault;
use super::{empty, make, workbook_of};
use crate::store::edits::confirmed_changes::changes_of;
use crate::store::edits::tests::apply;
use crate::store::CellStore;
use crate::workbook::Workbook;

fn start(name: &str) -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(14, 12);
        store.set_sheet_name(sheet, id, name);
    }
    for (column, name) in ["Item", "Units", "Price"].iter().enumerate() {
        store.set_string(0, 0, column, name, 0);
        for row in 1..4 {
            store.set_number(0, row, column, (row * 10 + column) as f64, 0);
        }
    }
    store.commit_sources();
    let table = format!(r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t1","name":"{name}","area":"A1:C4","columns":[{{"id":"c0","name":"Item"}},{{"id":"c1","name":"Units"}},{{"id":"c2","name":"Price"}}]}}}}]"#);
    let answer = store.change_objects(&table);
    assert!(!answer.contains("\"code\""), "{answer}");
    if name == "Sales" {
        store.set_formula(1, 0, 0, "=SUM(Sales[Units])", 0);
        store.set_formula(1, 1, 0, "=ROWS(Sales)", 0);
        store.commit_sources();
    }
    workbook_of(store)
}

/// What the others hear of `theirs`, made where `mine` is there already.
fn sent(mine: &str, theirs: &str) -> Option<Vec<Change>> {
    let mut author = start("Sales");
    make(&mut author, mine);
    let mut store = author.into_store();
    let (_, made) = apply(&mut store, &format!("[{theirs}]"));
    let sent = store.make_undo(&made?.changes.undo).ok()?.undo;
    Some(changes_of(&sent))
}

fn seen(workbook: &Workbook) -> String {
    let store = workbook.store();
    let mut all = store.sheet_objects(0, "table").unwrap_or_default();
    for row in 0..store.row_count(0) {
        for column in 0..store.col_count(0) {
            let cell = store.get_cell(0, row, column);
            if cell.kind() != 0 {
                all.push_str(&format!("|{row},{column}:{}/{}", cell.num(), cell.string().unwrap_or_default()));
            }
        }
    }
    all
}

#[test]
fn challenge_their_change() {
    let mine = [
        ("wider", r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:E6"}"#),
        ("narrower", r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:B3"}"#),
        ("renamed", r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Mine"}}"#),
        ("header off", r#"{"action":"setTableRows","name":"Sales","header":false}"#),
        ("totals on", r#"{"action":"setTableRows","name":"Sales","totals":true}"#),
        ("cut", r#"{"action":"moveCells","source":"Data!A1:C4","startCell":"Data!F6"}"#),
        ("column in", r#"{"action":"insertCells","target":"Data!B:B"}"#),
        ("column out", r#"{"action":"deleteCells","target":"Data!B:B"}"#),
        ("row out", r#"{"action":"deleteCells","target":"Data!3:3"}"#),
        ("header typed", r#"{"action":"writeCells","target":"Data!B1","values":[["Mine"]]}"#),
        ("sorted", r#"{"action":"sortRows","target":"Data!A2:C4","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#),
    ];
    let rename = r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Theirs"}}"#;
    let mut counts = [0_u32; 4];
    for (name, edit) in mine {
        let table = if name == "renamed" { "Mine" } else { "Sales" };
        let header = if name == "cut" { "F6" } else { "A1" };
        let resized = if name == "cut" { "F6:I11" } else { "A1:D8" };
        let theirs = [
            ("rename", rename.to_owned(), true),
            ("first header", format!(r#"{{"action":"writeCells","target":"Data!{header}","values":[["Theirs"]]}}"#), true),
            ("totals", format!(r#"{{"action":"setTableRows","name":"{table}","totals":{}}}"#, name != "totals on"), false),
            ("resize", format!(r#"{{"action":"resizeTable","name":"{table}","target":"Data!{resized}"}}"#), false),
            ("first column in", r#"{"action":"insertCells","target":"Data!A:A"}"#.to_owned(), false),
            ("row in", r#"{"action":"insertCells","target":"Data!2:2"}"#.to_owned(), false),
            ("plain cells", format!(r#"{{"action":"tableToCells","name":"{table}"}}"#), false),
        ];
        for (their_name, their_edit, has_word) in theirs {
            let Some(changes) = sent(edit, &their_edit) else {
                counts[0] += 1;
                continue;
            };
            let mut workbook = start("Sales");
            make(&mut workbook, edit);
            if workbook.make_confirmed(changes).is_err() {
                println!("## REFUSES {name} + {their_name}: their change can't be taken in");
                continue;
            }
            let between = seen(&workbook);
            let mut line = String::new();
            for step in ["undo", "redo", "undo again"] {
                let options = UndoOptions::default();
                let result = if step == "redo" { workbook.redo(&options) } else { workbook.undo(&options) };
                let codes: Vec<String> = result.problems.iter().map(|own| format!("{:?}", own.code)).collect();
                let now = seen(&workbook);
                let is_gone = has_word && !now.contains("Theirs");
                let wrong = fault(&mut workbook.store);
                let word = if is_gone && codes.is_empty() {
                    counts[1] += 1;
                    "LOST"
                } else if wrong.is_some() {
                    counts[2] += 1;
                    "BROKEN"
                } else {
                    counts[3] += 1;
                    "fine"
                };
                // Nothing is made and nobody says why.
                let is_silent = result.status != EditStatus::Changed && codes.is_empty() && step == "undo";
                line.push_str(&format!(" {step} {word}{} {:?} {codes:?}{}", if is_silent { " SILENT" } else { "" }, result.status, wrong.map_or_else(String::new, |own| format!(" {own:?}"))));
                if word != "fine" {
                    line.push_str(&format!("\n     between {between}\n     now     {now}"));
                }
            }
            println!("## {name} + {their_name}:{line}");
        }
    }
    println!("## their edit refused {}, LOST {}, BROKEN {}, fine {}", counts[0], counts[1], counts[2], counts[3]);
}

/// Nobody undoes anything: they rename the table, and my edit from the same moment comes after it.
#[test]
fn challenge_same_moment() {
    let rename = r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Theirs"}}"#;
    for (name, edit) in [
        ("sorted", r#"{"action":"sortRows","target":"Data!A2:C4","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#),
        ("style", r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"style":{"name":"TableStyleDark1"}}}"#),
        ("row in", r#"{"action":"insertCells","target":"Data!3:3"}"#),
    ] {
        let mut store = start("Sales").into_store();
        let (_, made) = apply(&mut store, &format!("[{edit}]"));
        let mine = changes_of(&store.make_undo(&made.unwrap().changes.undo).unwrap().undo);

        let mut there = start("Sales");
        make(&mut there, rename);
        let taken = there.make_confirmed(mine).is_ok();
        let table = there.store().sheet_objects(0, "table").unwrap_or_default();
        println!("## same moment {}: {name}, taken in {taken}", if table.contains("Theirs") { "kept" } else { "LOST" });
    }
}

/// All five settings, when my sort from the same moment reaches them after their change.
#[test]
fn challenge_all_settings_same_moment() {
    let sort = r#"{"action":"sortRows","target":"Data!A2:C4","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;
    let set = |object: &str| format!(r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{object}}}"#);
    for (name, theirs, word) in [
        ("name", set(r#"{"name":"Theirs"}"#), r#""name":"Theirs""#),
        ("style", set(r#"{"style":{"name":"TableStyleDark1"}}"#), "TableStyleDark1"),
        ("filter", set(r#"{"filter":{"columns":[]}}"#), r#""filter""#),
        ("totals", r#"{"action":"setTableRows","name":"Sales","totals":true}"#.to_owned(), r#""totals":true"#),
        ("header off", r#"{"action":"setTableRows","name":"Sales","header":false}"#.to_owned(), r#""hideHeader":true"#),
    ] {
        let mut store = start("Sales").into_store();
        let (_, made) = apply(&mut store, &format!("[{sort}]"));
        let mine = changes_of(&store.make_undo(&made.unwrap().changes.undo).unwrap().undo);
        let mut there = start("Sales");
        make(&mut there, &theirs);
        let taken = there.make_confirmed(mine).is_ok();
        let table = there.store().sheet_objects(0, "table").unwrap_or_default();
        let wrong = fault(&mut there.store);
        println!("## setting {}: {name}, taken in {taken}, has keys {}, {wrong:?}", if table.contains(word) { "kept" } else { "LOST" }, table.contains("sortKeys"));
    }
}

/// Which fields of a table that others changed survive the undo of an edit that moves its rows?
#[test]
fn challenge_sorted_then_changed() {
    let set = |object: &str| format!(r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{object}}}"#);
    let sort = |area: &str| format!(r#"{{"action":"sortRows","target":"Data!{area}","keys":[{{"column":"A","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":true}}]}}"#);
    let mine = [
        ("sorted whole", sort("A2:C4")),
        ("sorted one column", sort("A2:A4")),
        ("row out", r#"{"action":"deleteCells","target":"Data!3:3"}"#.to_owned()),
        ("row in", r#"{"action":"insertCells","target":"Data!3:3"}"#.to_owned()),
        ("cells in above", r#"{"action":"insertCells","target":"Data!1:1"}"#.to_owned()),
        ("row cut", r#"{"action":"moveCells","source":"Data!A2:C2","startCell":"Data!A8"}"#.to_owned()),
        ("table cut", r#"{"action":"moveCells","source":"Data!A1:C4","startCell":"Data!F6"}"#.to_owned()),
    ];
    for (name, edit) in &mine {
        for (their_name, their_edit) in [
            ("name", set(r#"{"name":"Theirs"}"#)),
            ("style", set(r#"{"style":{"name":"TableStyleDark1"}}"#)),
            ("filter", set(r#"{"filter":{"columns":[]}}"#)),
            ("totals", r#"{"action":"setTableRows","name":"Sales","totals":true}"#.to_owned()),
            ("header off", r#"{"action":"setTableRows","name":"Sales","header":false}"#.to_owned()),
        ] {
            let Some(changes) = sent(edit, &their_edit) else {
                println!("## {name} + {their_name}: theirs is refused");
                continue;
            };
            let mut workbook = start("Sales");
            make(&mut workbook, edit);
            if workbook.make_confirmed(changes).is_err() {
                println!("## {name} + {their_name}: can't be taken in");
                continue;
            }
            let table = |workbook: &Workbook| workbook.store().sheet_objects(0, "table").unwrap_or_default();
            let has = |json: &str| match their_name {
                "name" => json.contains(r#""name":"Theirs""#),
                "style" => json.contains("TableStyleDark1"),
                "filter" => json.contains(r#""filter""#),
                "totals" => json.contains(r#""totals":true"#),
                _ => json.contains(r#""hideHeader":true"#),
            };
            let between = table(&workbook);
            assert!(has(&between), "{name} + {their_name}: {between}");
            let result = workbook.undo(&UndoOptions::default());
            let after = table(&workbook);
            let codes: Vec<String> = result.problems.iter().map(|own| format!("{:?}", own.code)).collect();
            let word = if has(&after) { "kept" } else if codes.is_empty() { "LOST" } else { "told" };
            println!("## field {word}: {name} + {their_name}: {:?} {codes:?}{}", result.status, if word == "LOST" { format!("\n     {after}") } else { String::new() });
        }
    }
}

/// A file can have a name that nobody may give. It has to live through edits and come back.
#[test]
fn challenge_names_of_files() {
    let _ = empty();
    for old in ["a b", "AB12", "R1C1", "Sales"] {
        let quoted = |action: &str| action.replace("NAME", old);
        for (what, edit) in [
            ("rename", r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Good"}}"#.to_owned()),
            ("style", r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"style":{"name":"TableStyleMedium3"}}}"#.to_owned()),
            ("wider", quoted(r#"{"action":"resizeTable","name":"NAME","target":"Data!A1:D5"}"#)),
            ("totals", quoted(r#"{"action":"setTableRows","name":"NAME","totals":true}"#)),
            ("cut", r#"{"action":"moveCells","source":"Data!A1:C4","startCell":"Data!F6"}"#.to_owned()),
            ("copy", r#"{"action":"copyCells","source":"Data!A1:C4","target":"Data!F6"}"#.to_owned()),
        ] {
            let mut workbook = start(old);
            let before = seen(&workbook);
            let edits = sheetwrite_document::edits_from_json(&format!("[{edit}]")).unwrap();
            let result = workbook.edit(edits, &sheetwrite_document::EditOptions::default());
            let codes: Vec<String> = result.problems.iter().map(|own| own.message.to_string()).collect();
            let after = seen(&workbook);
            let steps = [0, 1, 2].map(|place| {
                let options = UndoOptions::default();
                if place == 1 { workbook.redo(&options); } else { workbook.undo(&options); }
                seen(&workbook) == if place == 1 { after.clone() } else { before.clone() }
            });
            println!("## name {old:?} {what}: {:?} {codes:?}, undo, redo, undo right: {steps:?}", result.status);
        }
        for new in ["a b", "AB12", "R1C1", "ab12", "R", "C", "XFD1048576", "XFE1", "Sälës", "1x", ""] {
            let mut workbook = start("Sales");
            let edit = format!(r#"[{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{{"name":"{new}"}}}}]"#);
            if old != "Sales" {
                continue;
            }
            let status = sheetwrite_document::edits_from_json(&edit).map(|edits| workbook.edit(edits, &sheetwrite_document::EditOptions::default()).status);
            println!("## renamed to {new:?}: {}", status.map_or_else(|_| "can't be read".to_owned(), |own| format!("{own:?}")));
        }
    }
}
