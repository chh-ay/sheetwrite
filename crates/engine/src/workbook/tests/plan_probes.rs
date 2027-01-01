//! Probes of a reader for the plan of a refresh. They print what happens.

use sheetwrite_document::{blocks_from_bytes, edits_with_blocks, from_json};

use super::query_probes::*;
use super::*;
use crate::store::edits::confirmed_changes::changes_of;
use crate::tests::support::shown as cell_text;

fn table_json(workbook: &Workbook) -> String {
    workbook.store().sheet_objects(0, "table").unwrap()
}

fn put_table(workbook: &mut Workbook, json: &str) -> String {
    workbook
        .store
        .change_objects(&format!(r#"[{{"type":"table","sheetId":"s1","put":{json}}}]"#))
}

/// Same columns in another order, with readers of one of them, by name and by cell.
#[test]
fn p20_another_order() {
    let mut workbook = with_result();
    write(&mut workbook, "Data!A8", r#"[[{"formula":"=INDEX(Signups[Meal],1)"}]]"#);
    write(&mut workbook, "Data!A9", r#"[[{"formula":"=D3"}]]"#);
    tell("turned round", &try_edit(&mut workbook, &refresh(&["Meal", "Class", "Name"], r#"[["Soup","2b","Ana"],["Rice","2a","Ben"]]"#)));
    say("turned round", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone", &workbook);
}

/// A person renames Q2; a new column between both is first called Q2 by itself.
#[test]
fn p21_automatic_names_meet_a_renamed_column() {
    for (names, renamed) in [
        (["Q1", "New", "Q2"], "Mine"),
        (["Q1", "New", "Q2"], "Q9"),
        (["Q1", "New", "Q2"], "Q2"),
    ] {
        let mut workbook = new(11, 14);
        make(&mut workbook, &refresh(&["Q1", "Q2"], r#"[[1,2],[10,20]]"#));
        if renamed != "Q2" {
            write(&mut workbook, "Data!C2", &format!(r#"[["{renamed}"]]"#));
        }
        write(&mut workbook, "Data!A8", &format!(r#"[[{{"formula":"=SUM(Signups[{renamed}])"}}]]"#));
        write(&mut workbook, "Data!A9", r#"[[{"formula":"=SUM(C3:C4)"}]]"#);
        say(&format!("Q2 is called {renamed}"), &workbook);
        tell("refresh", &try_edit(&mut workbook, &refresh(&names, r#"[[1,5,2],[10,50,20]]"#)));
        say("A8 and A9 should both be 22", &workbook);
        tell("undo", &workbook.undo(&UndoOptions::default()));
        say("undone", &workbook);
    }
}

/// The same with what belongs to a column: its filter and its formula readers.
#[test]
fn p21b_what_the_renamed_column_loses() {
    for (names, rows, renamed) in [
        (&["Q1", "New", "Q2"][..], r#"[[1,5,2],[10,50,20]]"#, "Mine"),
        (&["Q1", "New", "Q2"], r#"[[1,5,2],[10,50,20]]"#, "Q2"),
        (&["Q1", "Q2"], r#"[[1,2],[10,20]]"#, "Mine"),
    ] {
        let mut workbook = new(11, 14);
        make(&mut workbook, &refresh(&["Q1", "Q2"], r#"[[1,2],[10,20]]"#));
        if renamed != "Q2" {
            write(&mut workbook, "Data!C2", &format!(r#"[["{renamed}"]]"#));
        }
        let filter = format!(r#"{{"id":"t1","name":"Signups","area":"B2:C4","columns":[{{"id":"column-2","name":"Q1"}},{{"id":"column-3","name":"{renamed}"}}],"filter":{{"columns":[{{"columnId":"column-3","hidesButton":true}}]}}}}"#);
        println!("   put: {}", put_table(&mut workbook, &filter));
        println!("   before {}", table_json(&workbook));
        tell(&format!("{names:?} after {renamed}"), &try_edit(&mut workbook, &refresh(names, rows)));
        println!("   after  {}", table_json(&workbook));
    }
}

/// A person has given the columns each other's names, and the result has another order too.
#[test]
fn p28_swapped_names_and_another_order() {
    for (typed, names) in [
        (r#"["Q2","Q1","Q3"]"#, ["Q2", "Q1", "Q3"]),
        (r#"["Q2","Q3","Q1"]"#, ["Q3", "Q2", "Q1"]),
        (r#"["Q3","Q1","Q2"]"#, ["Q2", "Q1", "Q3"]),
        (r#"["Q3","Q1","Q2"]"#, ["Q3", "Q2", "Q1"]),
        (r#"["Q2","Q3","Q1"]"#, ["Q1", "Q3", "Q2"]),
    ] {
        let mut workbook = new(11, 14);
        make(&mut workbook, &refresh(&["Q1", "Q2", "Q3"], r#"[["q1","q2","q3"]]"#));
        write(&mut workbook, "Data!B2:D2", r#"[["x","y","z"]]"#);
        write(&mut workbook, "Data!B2:D2", &format!("[{typed}]"));
        for (row, at) in [(8, "B"), (9, "C"), (10, "D")] {
            let header = cell_text(workbook.store(), 0, 1, row - 7);
            write(&mut workbook, &format!("Data!A{row}"), &format!(r#"[[{{"formula":"=INDEX(Signups[{header}],1)&\"{at}\""}}]]"#));
        }
        let before = columns(&workbook);
        let values: Vec<_> = names.iter().map(|name| name.to_lowercase()).collect();
        tell(&format!("{typed}, then {names:?}"), &try_edit(&mut workbook, &refresh(&names, &format!("[{values:?}]"))));
        let now = columns(&workbook);
        let readers: Vec<_> = (7..10).map(|row| cell_text(workbook.store(), 0, row, 0)).collect();
        let is_right = now[1..=3].iter().zip(["Q1", "Q2", "Q3"]).all(|(cells, name)| cells[0] == name && cells[1] == name.to_lowercase())
            && readers == ["q1B", "q2C", "q3D"];
        println!("   {} {:?} {readers:?}", if is_right { "RIGHT" } else { "WRONG" }, &now[1..=3]);
        workbook.undo(&UndoOptions::default());
        println!("   undo {}", if columns(&workbook) == before { "RIGHT" } else { "WRONG" });
        workbook.redo(&UndoOptions::default());
        println!("   redo {}", if columns(&workbook) == now { "RIGHT" } else { "WRONG" });
    }
}

/// As many columns as in `p14`, turned round.
#[test]
fn p29_growth_when_turned_round() {
    for count in [250_usize, 500, 1_000, 2_000] {
        let names: Vec<_> = (0..count).map(|number| format!("c{number}")).collect();
        let mut names: Vec<_> = names.iter().map(String::as_str).collect();
        let mut workbook = new(count + 4, 14);
        let row = |names: &[&str]| format!("[{names:?},{names:?}]");
        make(&mut workbook, &refresh(&names, &row(&names)));
        names.reverse();
        let start = std::time::Instant::now();
        let result = try_edit(&mut workbook, &refresh(&names, &row(&names)));
        println!("{count} columns turned round: {:?} {:?}", start.elapsed(), result.status);
    }
}

/// Two entries of a stored query that name one column.
#[test]
fn p30_one_column_named_twice() {
    for entries in [
        r#"{"name":"Name","columnId":"column-2"},{"name":"Class","columnId":"column-2"},{"name":"Meal","columnId":"column-4"}"#,
        r#"{"name":"Name","columnId":"column-2"},{"name":"name","columnId":"column-3"},{"name":"Meal","columnId":"column-4"}"#,
    ] {
        let mut workbook = with_result();
        write(&mut workbook, "Data!E2:E4", r#"[["Own"],["o1"],["o2"]]"#);
        let answer = workbook.store.change_objects(&format!(
            r#"[{{"type":"savedQuery","put":{{"id":"q1","name":"Signups","source":{{"host":{{"sourceId":"form","columns":[{{"id":"a","name":"A","type":"text"}}]}}}},"steps":[],"output":{{"tableId":"t1","tableName":"Signups","startCell":{{"sheetId":"s1","cell":"B2"}},"columns":[{entries}]}}}}}}]"#
        ));
        println!("== put: {}", &answer[..answer.len().min(160)]);
        tell("refresh", &try_edit(&mut workbook, &refresh(&THREE, TWO_ROWS)));
        say("after", &workbook);
    }
}

/// Alone: add a column, undo it, add one again. The others count on from the first.
#[test]
fn p31_numbers_after_a_persons_own_undo() {
    for (kind, add) in [
        ("resize", r#"{"action":"resizeTable","name":"Signups","target":"Data!B2:E4"}"#),
        ("columns", r#"{"action":"insertCells","target":"Data!C:C"}"#),
        ("cells", r#"{"action":"insertCells","target":"Data!C2:C4","shift":"right"}"#),
    ] {
        let mut workbook = with_result();
        make(&mut workbook, add);
        println!("== {kind}: {}", table_json(&workbook));
        workbook.undo(&UndoOptions::default());
        println!("   undone {}", table_json(&workbook));
        make(&mut workbook, add);
        println!("   again  {}", table_json(&workbook));
    }
}

fn formats_shown(workbook: &Workbook) -> String {
    let json = workbook.store().sheet_objects(0, "conditionalFormat").unwrap();
    json.replace(r#""condition":"#, "").replace(r#""priority":"#, "p").replace('"', "")
}

/// My edits of a format, an edit of somebody else after it, then my undo and redo.
#[test]
fn p33_formats_beside_others() {
    const OLD: &str = r#"{"id":"f1","areas":["B3:B8"],"priority":5,"condition":{"is":"duplicate"},"style":{"font":{"bold":true}}}"#;
    let set = |fields: &str| format!(r#"{{"action":"setObject","sheetName":"Data","type":"conditionalFormat","id":"f1","object":{fields}}}"#);
    let mine = [
        ("new one", r#"{"action":"setObject","sheetName":"Data","type":"conditionalFormat","object":{"areas":["D3:D8"],"priority":6,"condition":{"is":"unique"},"style":{}}}"#.to_owned()),
        ("priority", set(r#"{"priority":9}"#)),
        ("condition", set(r#"{"condition":{"formula":"=B3>1"}}"#)),
        ("areas", set(r#"{"areas":["B3:C10"]}"#)),
        ("removed", r#"{"action":"removeObject","sheetName":"Data","type":"conditionalFormat","id":"f1"}"#.to_owned()),
        ("twice in one edit", format!("{},{}", set(r#"{"priority":9}"#), set(r#"{"priority":10,"areas":["B3:B4"]}"#))),
    ];
    let line = |first, count| Lines::new(Axis::Row, first, count).unwrap();
    let their_put = |workbook: &mut Workbook, json: &str| {
        let objects: ObjectChanges = from_json(&format!(r#"[{{"type":"conditionalFormat","sheetId":"s1",{json}}}]"#)).unwrap();
        workbook.make_confirmed(vec![Change::Document(DocumentChanges::from(objects))]).map(|_| ())
    };
    for (what, edit) in &mine {
        for theirs in ["nothing", "a row above", "a row inside", "two rows gone inside", "all its rows gone", "priority", "condition", "removed"] {
            let mut workbook = new(6, 20);
            their_put(&mut workbook, &format!(r#""put":{OLD}"#)).unwrap();
            make(&mut workbook, edit);
            let after = formats_shown(&workbook);
            let shift = match theirs {
                "a row above" => Some(LineShift::Insert(line(0, 1))),
                "a row inside" => Some(LineShift::Insert(line(4, 1))),
                "two rows gone inside" => Some(LineShift::Remove(line(3, 2))),
                "all its rows gone" => Some(LineShift::Remove(line(1, 12))),
                _ => None,
            };
            if let Some(edit) = shift {
                let moved = Change::Move(MoveChange::Shift { sheet: SheetId::new("s1").unwrap(), shift: Shift::Lines(edit) });
                workbook.make_confirmed(vec![moved]).unwrap();
            }
            let now = OLD.replace("B3:B8", if *what == "areas" { "B3:C10" } else { "B3:B8" });
            let result = match theirs {
                "priority" => their_put(&mut workbook, &format!(r#""put":{}"#, now.replace(":5,", ":7,"))),
                "condition" => their_put(&mut workbook, &format!(r#""put":{}"#, now.replace("duplicate", "blank"))),
                "removed" => their_put(&mut workbook, r#""remove":"f1""#),
                _ => Ok(()),
            };
            println!("== mine {what}, theirs {theirs} {}", if result.is_ok() { "" } else { "REFUSED" });
            println!("   mine   {after}");
            println!("   theirs {}", formats_shown(&workbook));
            for name in ["undo", "redo", "undo"] {
                let result = if name == "undo" { workbook.undo(&UndoOptions::default()) } else { workbook.redo(&UndoOptions::default()) };
                println!("   {name}   {:?} {:?} {}", result.status, codes(&result), formats_shown(&workbook));
            }
        }
    }
}

/// As `p33`, but somebody else changes a single field, so that only the patch arrives.
#[test]
fn p34_formats_beside_a_single_field_of_others() {
    const OLD: &str = r#"{"id":"f1","areas":["B3:B8"],"priority":5,"condition":{"is":"duplicate"},"style":{"font":{"bold":true}}}"#;
    let set = |fields: &str| format!(r#"{{"action":"setObject","sheetName":"Data","type":"conditionalFormat","id":"f1","object":{fields}}}"#);
    let put = |workbook: &mut Workbook, json: &str| {
        let objects: ObjectChanges = from_json(&format!(r#"[{{"type":"conditionalFormat","sheetId":"s1","put":{json}}}]"#)).unwrap();
        workbook.make_confirmed(vec![Change::Document(DocumentChanges::from(objects))]).unwrap();
    };
    for (what, mine) in [
        ("priority", r#"{"priority":9}"#),
        ("condition", r#"{"condition":{"formula":"=B3>1"}}"#),
        ("areas", r#"{"areas":["B3:C10"]}"#),
        ("style", r#"{"style":{"font":{"italic":true}}}"#),
    ] {
        for (theirs, new, old) in [
            ("priority", OLD.replace(":5,", ":7,"), r#"{"priority":5}"#),
            ("condition", OLD.replace("duplicate", "blank"), r#"{"condition":{"is":"duplicate"}}"#),
            ("areas", OLD.replace("B3:B8", "B3:B6"), r#"{"areas":["B3:B8"]}"#),
        ] {
            // The way back to what they have is the patch that others hear of.
            let mut peer = new_sheet();
            put(&mut peer, &new);
            let mut patch = Vec::new();
            let list = edits_from_json(&format!("[{}]", set(old))).unwrap();
            peer.edit_and_see(list, &EditOptions::default(), |undo| patch = changes_of(undo));

            let mut workbook = new_sheet();
            put(&mut workbook, OLD);
            make(&mut workbook, &set(mine));
            println!("== mine {what}, theirs {theirs}, {} changes", patch.len());
            println!("   mine   {}", formats_shown(&workbook));
            workbook.make_confirmed(patch).unwrap();
            println!("   theirs {}", formats_shown(&workbook));
            for name in ["undo", "redo", "undo"] {
                let result = if name == "undo" { workbook.undo(&UndoOptions::default()) } else { workbook.redo(&UndoOptions::default()) };
                println!("   {name}   {:?} {:?} {}", result.status, codes(&result), formats_shown(&workbook));
            }
        }
    }
}

fn new_sheet() -> Workbook {
    new(6, 20)
}

/// The rows of a result as a block beside the text, and the same ones as JSON.
#[test]
fn p35_rows_as_a_block() {
    let edit_with = |workbook: &mut Workbook, names: &[&str], contents: &[Content]| {
        let bytes = block(contents.len() / names.len(), names.len(), contents, None).to_bytes();
        let blocks = blocks_from_bytes([bytes]).unwrap();
        match edits_with_blocks(&format!("[{}]", refresh(names, r#"{"block":0}"#)), blocks) {
            Ok(list) => {
                let result = workbook.edit(list, &EditOptions::default());
                format!("{:?} {:?}", result.status, result.problems.iter().map(|own| &own.message).collect::<Vec<_>>())
            }
            Err(problems) => format!("not read: {}", problems[0].message),
        }
    };
    let text = Content::Text;
    let mut workbook = new(11, 14);
    println!("== first: {}", edit_with(&mut workbook, &THREE, &[text("Ana"), text("=1+1"), Content::Blank, text("Ben"), Content::Number(2.5), Content::Bool(true)]));
    say("a block", &workbook);
    println!("   C3 as a formula: {:?}", formula_text(workbook.store(), 0, 2, 2));
    let by_block = columns(&workbook);
    let mut other = new(11, 14);
    make(&mut other, &refresh(&THREE, r#"[["Ana","=1+1",null],["Ben",2.5,true]]"#));
    println!("   same as JSON: {}", by_block == columns(&other));
    println!("== another order: {}", edit_with(&mut workbook, &["Meal", "New", "Name"], &[text("m1"), text("n1"), text("a1"), text("m2"), text("n2"), text("a2")]));
    say("another order", &workbook);
    println!("== a formula: {}", edit_with(&mut workbook, &["Name"], &[Content::Formula("=1+1")]));
    println!("== two names, three columns: {}", {
        let bytes = block(1, 3, &[text("a"), text("b"), text("c")], None).to_bytes();
        let list = edits_with_blocks(&format!("[{}]", refresh(&["A", "B"], r#"{"block":0}"#)), blocks_from_bytes([bytes]).unwrap()).unwrap();
        format!("{:?}", workbook.edit(list, &EditOptions::default()).status)
    });
}

/// A person fills a column of the query with a formula; then more rows come.
#[test]
fn p32_a_formula_in_a_column_of_the_query() {
    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"setTableRows","name":"Signups","totals":true}"#);
    write(&mut workbook, "Data!C3:C4", r#"[[{"formula":"=LEN([@Name])"}],[{"formula":"=LEN([@Name])"}]]"#);
    println!("   {}", table_json(&workbook));
    write(&mut workbook, "Data!A8", r#"[[{"formula":"=COUNTA(B3:B4)"}]]"#);
    write(&mut workbook, "Data!A9", r#"[[{"formula":"=B3"}]]"#);
    write(&mut workbook, "Data!A10", r#"[[{"formula":"=B4"}]]"#);
    let rows = r#"[["Ana","2b","Soup"],["Cem","3a","Rice"],["Dea","3b","Soup"],["Ben","2a","Rice"]]"#;
    tell("four rows", &try_edit(&mut workbook, &refresh(&THREE, rows)));
    say("all of Class must be values", &workbook);
    for row in 7..14 {
        println!("   A{} {}", row + 1, formula_text(workbook.store(), 0, row, 0));
    }
}

/// The undo of the first refresh, beside that of a plain new table.
#[test]
fn p27_undo_of_the_first_refresh() {
    let mut workbook = new(11, 14);
    make(&mut workbook, &refresh(&["Name", "Class"], r#"[["a","b"]]"#));
    tell("undo of the first refresh", &workbook.undo(&UndoOptions::default()));
    say("must be empty", &workbook);
    tell("refresh again", &try_edit(&mut workbook, &refresh(&["Name", "Class"], r#"[["a","b"]]"#)));
    say("after the second refresh", &workbook);
}

/// Another table that shares only some of the rows, or a merge, when a column comes.
#[test]
fn p22_half_beside_and_a_column_comes() {
    let second = r#"{"id":"t2","name":"Second","area":"F3:G6","columns":[{"id":"a","name":"P"},{"id":"b","name":"Q"}]}"#;
    for names in [
        ["Name", "Class", "Meal", "Age"],
        ["Name", "Age", "Class", "Meal"],
        ["Age", "Name", "Class", "Meal"],
    ] {
        let rows = r#"[["a","b","c","d"],["e","f","g","h"]]"#;
        let mut workbook = with_result();
        println!("{}", put_table(&mut workbook, second).len());
        tell(&format!("table half beside, {names:?}"), &try_edit(&mut workbook, &refresh(&names, rows)));
        let mut workbook = with_result();
        write(&mut workbook, "Data!F3", r#"[["merged"]]"#);
        make(&mut workbook, r#"{"action":"mergeCells","target":"Data!F3:G6"}"#);
        tell(&format!("merge half beside, {names:?}"), &try_edit(&mut workbook, &refresh(&names, rows)));
        let mut workbook = with_result();
        write(&mut workbook, "Data!B8", r#"[["over"]]"#);
        make(&mut workbook, r#"{"action":"mergeCells","target":"Data!B8:G8"}"#);
        tell(&format!("merge across below, {names:?}"), &try_edit(&mut workbook, &refresh(&names, rows)));
        say("after", &workbook);
        let merges = workbook.store().probe_objects("merge");
        println!("   merges {merges}");
    }
}

/// Numbers from a file or from somebody else.
#[test]
fn p23_numbers_without_a_limit() {
    for (last, id) in [("4294967295", "x"), ("4294967294", "x"), ("1000000000", "x"), ("5", "column-1000000000"), ("5", "column-4294967295")] {
        let outcome = std::panic::catch_unwind(|| {
            let mut workbook = new(11, 14);
            let json = format!(r#"{{"id":"t1","name":"Signups","area":"B2:C4","columns":[{{"id":"{id}","name":"P"}},{{"id":"y","name":"Q"}}],"lastRemovedNumber":{last}}}"#);
            let answer = put_table(&mut workbook, &json);
            println!("   put: {answer}");
            for area in ["B2:D4", "B2:E4", "B2:F4"] {
                tell(area, &try_edit(&mut workbook, &format!(r#"{{"action":"resizeTable","name":"Signups","target":"Data!{area}"}}"#)));
            }
            println!("   {}", table_json(&workbook));
        });
        println!("== last {last}, id {id}: {}", if outcome.is_ok() { "ended" } else { "PANIC" });
    }
}

/// Readers that lie across the table and what is beside it.
#[test]
fn p24_readers_across_the_edge() {
    for names in [
        &["Name", "Age", "Class", "Meal"][..],
        &["Age", "Name", "Class", "Meal"],
        &["Age", "Town", "Name", "Class", "Meal"],
        &["Name", "Class", "Meal", "Age"],
        &["Class"],
    ] {
        let mut workbook = with_neighbours();
        write(&mut workbook, "Data!A8", r#"[[{"formula":"=COUNTA(B3:F3)"}]]"#);
        write(&mut workbook, "Data!A9", r#"[[{"formula":"=E3&F4"}]]"#);
        write(&mut workbook, "Data!A10", r#"[[{"formula":"=COUNTA(D3:E4)"}]]"#);
        write(&mut workbook, "Data!A11", r#"[[{"formula":"=E8"}]]"#);
        write(&mut workbook, "Data!A12", r#"[[{"formula":"=COUNTA(E3:F4)"}]]"#);
        let row: Vec<_> = names.iter().map(|name| format!("{name}x")).collect();
        tell(&format!("{names:?}"), &try_edit(&mut workbook, &refresh(names, &format!("[{row:?},{row:?}]"))));
        for row in 7..12 {
            println!("   A{} {} {}", row + 1, formula_text(workbook.store(), 0, row, 0), cell_text(workbook.store(), 0, row, 0));
        }
        workbook.undo(&UndoOptions::default());
        for row in 7..12 {
            println!("   undone A{} {} {}", row + 1, formula_text(workbook.store(), 0, row, 0), cell_text(workbook.store(), 0, row, 0));
        }
    }
}

/// At the last column: as many go as come.
#[test]
fn p25_as_many_come_as_go_at_the_edge() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(16_384, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = workbook_of(store);
    save(&mut workbook, "q1", "Signups", "t1", "XFB2");
    make(&mut workbook, &refresh(&THREE, TWO_ROWS));
    tell("another last column", &try_edit(&mut workbook, &refresh(&["Name", "Class", "Age"], r#"[["Ana","2b",8]]"#)));
    tell("one more", &try_edit(&mut workbook, &refresh(&["Name", "Class", "Meal", "Age"], r#"[["Ana","2b","Soup",8]]"#)));
}

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % end
    }
}

fn letters(column: usize) -> String {
    if column < 26 {
        char::from(b'A' + column as u8).to_string()
    } else {
        format!("{}{}", char::from(b'A' + (column / 26 - 1) as u8), char::from(b'A' + (column % 26) as u8))
    }
}

fn table_width(workbook: &Workbook) -> usize {
    table_json(workbook).matches(r#""id":"column-"#).count()
}

fn column(workbook: &Workbook, at: usize) -> [String; 3] {
    [1, 2, 3].map(|row| cell_text(workbook.store(), 0, row, at))
}

fn columns(workbook: &Workbook) -> Vec<[String; 3]> {
    (0..45).map(|at| column(workbook, at)).collect()
}

const POOL: [&str; 7] = ["Q1", "Q2", "Q3", "Q4", "Name", "Name2", "Column1"];

/// Refreshes, own columns, renames and deletes at random, beside a model of who owns what.
#[test]
fn p26_random() {
    let mut faults: Vec<String> = Vec::new();
    let (mut refreshes, mut refused) = (0, 0);
    for seed in 0..400_u64 {
        let mut random = Random(seed * 7_919 + 13);
        let mut history: Vec<String> = Vec::new();
        let mut workbook = new(45, 20);
        let mut version = 0;
        let mut owns: Vec<String> = Vec::new();
        // The name of the query's column, and the row of a formula that reads it since it came.
        let mut readers: Vec<(String, usize)> = Vec::new();
        let mut next_row = 8;
        let mut has_neighbours = false;
        for step in 0..9 {
            let action = if step == 0 { 0 } else { random.below(6) };
            let width = table_width(&workbook);
            match action {
                0..=2 => {
                    let mut rest = POOL.to_vec();
                    let count = 1 + random.below(5);
                    let mut names = Vec::new();
                    for _ in 0..count {
                        names.push(rest.remove(random.below(rest.len())));
                    }
                    if std::env::var("KEEP_ORDER").is_ok() || random.below(3) > 0 {
                        names.sort_unstable();
                    }
                    version += 1;
                    let row = |number: usize| names.iter().map(|name| format!("{name}v{version}r{number}")).collect::<Vec<_>>();
                    let edit = refresh(&names, &format!("[{:?},{:?}]", row(1), row(2)));
                    history.push(format!("refresh {names:?}"));
                    let before = columns(&workbook);
                    let result = try_edit(&mut workbook, &edit);
                    refreshes += 1;
                    if result.status != EditStatus::Changed {
                        refused += 1;
                        faults.push(format!("{seed} REFUSED {:?} {history:?}", result.problems));
                        break;
                    }
                    let now = columns(&workbook);
                    let width = table_width(&workbook);
                    let table = &now[1..=width];
                    let mut wrong = Vec::new();
                    if width != names.len() + owns.len() {
                        wrong.push(format!("{width} columns"));
                    }
                    for name in &names {
                        let values = [1, 2].map(|number| format!("{name}v{version}r{number}"));
                        let found: Vec<_> = table.iter().filter(|cells| cells[1..] == values).collect();
                        match found.as_slice() {
                            [cells] if cells[0] == *name => {}
                            _ => wrong.push(format!("column {name}: {found:?}")),
                        }
                    }
                    let shown: Vec<_> = table.iter().filter_map(|cells| cells[1].strip_suffix("-1")).collect();
                    if shown != owns {
                        wrong.push(format!("own columns {shown:?}, not {owns:?}"));
                    }
                    if has_neighbours && now[width + 2][1..] != ["n1".to_owned(), "n2".to_owned()] {
                        wrong.push(format!("neighbours {:?}", now[width + 2]));
                    }
                    readers.retain(|(name, _)| names.contains(&name.as_str()));
                    for (name, at) in &readers {
                        let value = cell_text(workbook.store(), 0, *at, 0);
                        if value != format!("{name}v{version}r1") {
                            wrong.push(format!("reader of {name}: {value} {}", formula_text(workbook.store(), 0, *at, 0)));
                        }
                    }
                    workbook.undo(&UndoOptions::default());
                    let undone = columns(&workbook);
                    if let Some(at) = (0..45).find(|&at| step > 0 && undone[at] != before[at]) {
                        wrong.push(format!("undo {at}: {:?} was {:?}", undone[at], before[at]));
                    }
                    workbook.redo(&UndoOptions::default());
                    if columns(&workbook) != now {
                        wrong.push("redo".to_owned());
                    }
                    if !wrong.is_empty() {
                        faults.push(format!("{seed} {wrong:?} {history:?} {table:?}"));
                        break;
                    }
                    if !has_neighbours {
                        has_neighbours = true;
                        let at = letters(width + 2);
                        write(&mut workbook, &format!("Data!{at}3:{at}4"), r#"[["n1"],["n2"]]"#);
                    }
                    for name in names {
                        if next_row < 19 && readers.iter().all(|(other, _)| other != name) {
                            write(&mut workbook, &format!("Data!A{}", next_row + 1), &format!(r#"[[{{"formula":"=INDEX(Signups[{name}],1)"}}]]"#));
                            readers.push((name.to_owned(), next_row));
                            next_row += 1;
                        }
                    }
                }
                3 => {
                    let place = 1 + random.below(width);
                    let name = format!("o{step}");
                    let at = letters(1 + place);
                    if place == width {
                        let last = letters(width + 1);
                        make(&mut workbook, &format!(r#"{{"action":"insertCells","target":"Data!{at}:{at}"}}"#));
                        make(&mut workbook, &format!(r#"{{"action":"resizeTable","name":"Signups","target":"Data!B2:{last}4"}}"#));
                    } else {
                        make(&mut workbook, &format!(r#"{{"action":"insertCells","target":"Data!{at}2:{at}4","shift":"right"}}"#));
                    }
                    let header = if random.below(2) == 0 { format!("Own{step}") } else { POOL[random.below(7)].to_owned() };
                    let is_taken = (1..=width + 1).any(|other| column(&workbook, other)[0] == header);
                    let header = if is_taken { format!("Own{step}") } else { header };
                    write(&mut workbook, &format!("Data!{at}2:{at}4"), &format!(r#"[["{header}"],["{name}-1"],["{name}-2"]]"#));
                    history.push(format!("own {name} called {header} at {place}"));
                    let table = columns(&workbook)[1..=width + 1].to_vec();
                    owns = table.iter().filter_map(|cells| cells[1].strip_suffix("-1").map(str::to_owned)).collect();
                    if POOL.contains(&header.as_str()) {
                        // The query's column of that name gets a number then: no fixed expectation.
                        write(&mut workbook, &format!("Data!{at}2"), &format!(r#"[["Own{step}"]]"#));
                    }
                }
                4 if width > 1 => {
                    let place = 1 + random.below(width);
                    let gone = column(&workbook, place);
                    let at = letters(place);
                    make(&mut workbook, &format!(r#"{{"action":"deleteCells","target":"Data!{at}2:{at}4","shift":"left"}}"#));
                    history.push(format!("deleted {gone:?}"));
                    owns.retain(|own| gone[1] != format!("{own}-1"));
                    readers.retain(|(name, _)| !gone[1].starts_with(&format!("{name}v")));
                }
                _ => {
                    let place = 1 + random.below(width);
                    let old = column(&workbook, place);
                    let header = POOL[random.below(7)];
                    if old[1].ends_with("-1") || (1..=width).any(|other| column(&workbook, other)[0] == header) {
                        continue;
                    }
                    write(&mut workbook, &format!("Data!{}2", letters(place)), &format!(r#"[["{header}"]]"#));
                    history.push(format!("renamed {} to {header}", old[0]));
                }
            }
        }
    }
    println!("== random: {refreshes} refreshes, {refused} refused, {} faults", faults.len());
    for kind in ["reader", "undo", "redo", "column ", "columns\"", "own columns", "neighbours", "REFUSED"] {
        let of_kind: Vec<_> = faults.iter().filter(|fault| fault.contains(kind)).collect();
        println!("   KIND {kind}: {}", of_kind.len());
        if let Some(shortest) = of_kind.iter().min_by_key(|fault| fault.len()) {
            println!("      {shortest}");
        }
    }
}
