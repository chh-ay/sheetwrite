//! Probes of a reader. They print what happens; nothing here is asserted.

use sheetwrite_document::from_json;

use super::*;
use crate::tests::support::shown as cell_text;

pub(super) fn new(columns: usize, rows: usize) -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(columns, rows);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = workbook_of(store);
    save(&mut workbook, "q1", "Signups", "t1", "B2");
    workbook
}

pub(super) fn save(workbook: &mut Workbook, id: &str, name: &str, table: &str, start: &str) {
    let answer = workbook.store.change_objects(&format!(
        r#"[{{"type":"savedQuery","put":{{"id":"{id}","name":"{name}","source":{{"host":{{"sourceId":"form","columns":[{{"id":"a","name":"A","type":"text"}}]}}}},"steps":[],"output":{{"tableId":"{table}","tableName":"{name}","startCell":{{"sheetId":"s1","cell":"{start}"}}}}}}}}]"#
    ));
    assert!(!answer.contains("\"code\""), "{answer}");
}

pub(super) fn refresh_of(id: &str, name: &str, names: &[&str], rows: &str) -> String {
    format!(
        r#"{{"action":"setQueryResult","id":"{id}","definitions":[{{"id":"{id}","object":{{"name":"{name}","source":{{"host":{{"sourceId":"form","columns":[{{"id":"a","name":"A","type":"text"}}]}}}},"steps":[]}}}}],"columnNames":{names:?},"rows":{rows}}}"#
    )
}

pub(super) fn refresh(names: &[&str], rows: &str) -> String {
    refresh_of("q1", "Signups", names, rows)
}

pub(super) fn try_edit(workbook: &mut Workbook, edits: &str) -> EditResult {
    let list = edits_from_json(&format!("[{edits}]")).unwrap();
    workbook.edit(list, &EditOptions::default())
}

pub(super) fn say(what: &str, workbook: &Workbook) {
    println!("-- {what}");
    let (columns, rows) = (11, 12);
    for row in 0..rows {
        let cells: Vec<_> = (0..columns)
            .map(|column| {
                if workbook.store().get_cell(0, row, column).kind() == 0 {
                    ".".to_owned()
                } else {
                    cell_text(workbook.store(), 0, row, column)
                }
            })
            .collect();
        if cells.iter().any(|cell| cell != ".") {
            println!("   {} | {}", row + 1, cells.join(" "));
        }
    }
    println!("   tables {}", workbook.store().sheet_objects(0, "table").unwrap());
    let query = workbook.store().probe_objects("savedQuery");
    let outputs: Vec<_> = query.split("\"output\"").skip(1).collect();
    println!("   outputs {outputs:?}");
}

pub(super) fn tell(what: &str, result: &EditResult) {
    println!("== {what}: {:?}", result.status);
    for problem in &result.problems {
        println!(
            "     {:?} {:?} {:?} {}",
            problem.code,
            problem.location.as_ref().map(ToString::to_string),
            problem.severity,
            problem.message
        );
    }
}

pub(super) const THREE: [&str; 3] = ["Name", "Class", "Meal"];
pub(super) const TWO_ROWS: &str = r#"[["Ana","2b","Soup"],["Ben","2a","Rice"]]"#;

pub(super) fn with_result() -> Workbook {
    let mut workbook = new(11, 14);
    make(&mut workbook, &refresh(&THREE, TWO_ROWS));
    workbook
}

#[test]
pub(super) fn p01_own_column_after_a_deleted_last_column() {
    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"deleteCells","target":"Data!D2:D4","shift":"left"}"#);
    say("last column of the query deleted", &workbook);
    make(&mut workbook, r#"{"action":"resizeTable","name":"Signups","target":"Data!B2:D4"}"#);
    write(&mut workbook, "Data!D2:D4", r#"[["Paid"],["mine1"],["mine2"]]"#);
    say("own column added in its place", &workbook);
    let result = try_edit(&mut workbook, &refresh(&THREE, TWO_ROWS));
    tell("refresh", &result);
    say("after the refresh", &workbook);
}

#[test]
pub(super) fn p01b_own_column_inserted_in_the_middle_after_a_delete() {
    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"deleteCells","target":"Data!D2:D4","shift":"left"}"#);
    make(&mut workbook, r#"{"action":"insertCells","target":"Data!C2:C4","shift":"right"}"#);
    write(&mut workbook, "Data!C2:C4", r#"[["Paid"],["mine1"],["mine2"]]"#);
    let result = try_edit(&mut workbook, &refresh(&["Name", "Class"], r#"[["Ana","2b"],["Ben","2a"]]"#));
    tell("refresh without Meal", &result);
    say("after a refresh whose result no longer has Meal", &workbook);
}

#[test]
pub(super) fn p02_a_new_first_column() {
    let mut workbook = with_result();
    write(&mut workbook, "Data!A1", r#"[[{"formula":"=COUNTA(Signups[Name])"}]]"#);
    say("before", &workbook);
    make(&mut workbook, &refresh(&["No", "Name", "Class", "Meal"], r#"[[1,"Ana","2b","Soup"],[2,"Ben","2a","Rice"]]"#));
    say("new first column", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone", &workbook);
    tell("redo", &workbook.redo(&UndoOptions::default()));
    say("redone", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone again", &workbook);
}

pub(super) fn with_neighbours() -> Workbook {
    let mut workbook = with_result();
    write(&mut workbook, "Data!E2:F5", r#"[["e2","f2"],["e3","f3"],["e4","f4"],["e5","f5"]]"#);
    write(&mut workbook, "Data!E8", r#"[["e8"]]"#);
    workbook
}

#[test]
pub(super) fn p02b_a_new_column_beside_neighbours() {
    for names in [
        ["No", "Name", "Class", "Meal"],
        ["Name", "No", "Class", "Meal"],
        ["Name", "Class", "Meal", "No"],
    ] {
        let mut workbook = with_neighbours();
        let row = |own: u32| {
            let cells = names.map(|name| if name == "No" { own.to_string() } else { format!("\"{name}{own}\"") });
            format!("[{}]", cells.join(","))
        };
        tell(&format!("{names:?}"), &try_edit(&mut workbook, &refresh(&names, &format!("[{},{}]", row(1), row(2)))));
        say("neighbours in E and F", &workbook);
        tell("undo", &workbook.undo(&UndoOptions::default()));
        say("undone", &workbook);
    }
}

#[test]
pub(super) fn p02c_the_first_column_goes() {
    let mut workbook = with_neighbours();
    tell("without Name", &try_edit(&mut workbook, &refresh(&["Class", "Meal"], r#"[["2b","Soup"],["2a","Rice"]]"#)));
    say("without Name", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone", &workbook);
    tell("all others", &try_edit(&mut workbook, &refresh(&["X", "Y"], r#"[[1,2],[3,4]]"#)));
    say("all other columns", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone", &workbook);
}

#[test]
pub(super) fn p02d_plain_insert_beside_the_table() {
    // Is the stray header a fault of any inserted column, or of the refresh?
    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"insertCells","target":"Data!C2:C4","shift":"right"}"#);
    say("inserted", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone", &workbook);
}

#[test]
pub(super) fn p03_headers_that_meet_own_ones() {
    let mut workbook = new(11, 14);
    make(&mut workbook, &refresh(&["A", "A2"], r#"[[1,2]]"#));
    make(&mut workbook, r#"{"action":"resizeTable","name":"Signups","target":"Data!B2:D3"}"#);
    write(&mut workbook, "Data!B2", r#"[["X"]]"#);
    write(&mut workbook, "Data!D2:D3", r#"[["A"],["own"]]"#);
    say("own column A, query's A called X", &workbook);
    for _ in 0..2 {
        tell("refresh", &try_edit(&mut workbook, &refresh(&["A", "A2"], r#"[[1,2]]"#)));
        say("refreshed", &workbook);
    }
}

#[test]
pub(super) fn p04_refusals() {
    let wider = refresh(&["Name", "Class", "Meal", "Age", "Town"], r#"[["Ana","2b","Soup",8,"X"],["Ben","2a","Rice",7,"Y"]]"#);
    let mut workbook = with_result();
    protect(&mut workbook, r#"{"id":"r1","areas":["H8:H9"]}"#);
    tell("a locked cell to the right below, two new columns", &try_edit(&mut workbook, &wider));

    let mut workbook = with_result();
    protect(&mut workbook, r#"{"id":"r1","areas":["B9"]}"#);
    tell("a locked cell below, more rows", &try_edit(&mut workbook, &refresh(&THREE, r#"[["Ana","2b","Soup"],["Ben","2a","Rice"],["C","2a","Rice"]]"#)));
    tell("the same with new columns", &try_edit(&mut workbook, &wider.replace("Y\"]]", "Y\"],[1,2,3,4,5]]")));

    let mut workbook = with_result();
    write(&mut workbook, "Data!K1", r#"[["edge"]]"#);
    tell("a value in the last stored column", &try_edit(&mut workbook, &wider));

    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"mergeCells","target":"Data!D7:E8"}"#);
    tell("a merge half below the table, more rows", &try_edit(&mut workbook, &refresh(&THREE, r#"[["Ana","2b","Soup"],["Ben","2a","Rice"],["C","2a","Rice"]]"#)));
    tell("a merge half below the table, new columns", &try_edit(&mut workbook, &wider));
    say("after", &workbook);
}

#[test]
pub(super) fn p05_filled_own_column_and_shrinking() {
    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"resizeTable","name":"Signups","target":"Data!B2:E4"}"#);
    write(&mut workbook, "Data!E2:E4", r#"[["Paid"],["paid Ana"],["paid Ben"]]"#);
    make(&mut workbook, &refresh(&THREE, r#"[["Ana","2b","Soup"],["C","2a","Rice"],["Ben","2a","Rice"]]"#));
    say("typed values in an own column, one row more in the middle", &workbook);
    make(&mut workbook, &refresh(&THREE, r#"[["Ben","2a","Rice"]]"#));
    say("one row left", &workbook);
    tell("empty", &try_edit(&mut workbook, &refresh(&THREE, "[]")));
    say("empty", &workbook);
    tell("empty again", &try_edit(&mut workbook, &refresh(&THREE, "[]")));
    for _ in 0..3 {
        tell("undo", &workbook.undo(&UndoOptions::default()));
    }
    say("three undone", &workbook);
}

pub(super) fn put_as_other(workbook: &mut Workbook, json: &str) {
    let objects: ObjectChanges = from_json(json).unwrap();
    let change = Change::Document(DocumentChanges::from(objects));
    println!("   other: {:?}", workbook.make_confirmed(vec![change]));
}

#[test]
pub(super) fn p06_undo_beside_others() {
    let other = |what: &str, change: &dyn Fn(&mut Workbook)| {
        let mut workbook = with_result();
        make(&mut workbook, &refresh(&["No", "Name", "Class", "Meal"], r#"[[1,"Ana","2b","Soup"],[2,"Ben","2a","Rice"],[3,"Cem","2a","Soup"]]"#));
        change(&mut workbook);
        say(what, &workbook);
        tell("undo", &workbook.undo(&UndoOptions::default()));
        say("undone", &workbook);
        tell("redo", &workbook.redo(&UndoOptions::default()));
        say("redone", &workbook);
        tell("and a refresh after it", &try_edit(&mut workbook, &refresh(&THREE, TWO_ROWS)));
        say("refreshed", &workbook);
    };
    other("they write into a result cell", &|workbook| {
        write_as_other(workbook, (2, 2), Content::Text("theirs"));
    });
    other("they insert a row above", &|workbook| {
        let shift = Shift::Lines(LineShift::Insert(Lines::new(Axis::Row, 0, 1).unwrap()));
        let made = workbook.make_confirmed(vec![Change::Move(MoveChange::Shift {
            sheet: SheetId::new("s1").unwrap(),
            shift,
        })]);
        println!("   other: {made:?}");
    });
}

#[test]
pub(super) fn p07_table_is_gone() {
    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"tableToCells","name":"Signups"}"#);
    tell("refresh when the table became cells", &try_edit(&mut workbook, &refresh(&THREE, TWO_ROWS)));
    make(&mut workbook, r#"{"action":"clearCells","target":"Data!B2:D4"}"#);
    make(&mut workbook, r#"{"action":"insertCells","target":"Data!1:1"}"#);
    tell("refresh on blank cells", &try_edit(&mut workbook, &refresh(&["Meal", "Name"], r#"[["Soup","Ana"]]"#)));
    say("a new table, one row lower", &workbook);
    tell("columns change", &try_edit(&mut workbook, &refresh(&["Name", "Meal"], r#"[["Ana","Soup"]]"#)));
    say("swapped", &workbook);
}

#[test]
pub(super) fn p08_two_in_one_edit() {
    let mut workbook = with_result();
    save(&mut workbook, "q2", "Teams", "t2", "F2");
    make(&mut workbook, &refresh_of("q2", "Teams", &["Team", "Size"], r#"[["Red",3]]"#));
    say("two tables beside each other", &workbook);
    let both = format!(
        "{},{}",
        refresh(&["Name", "Age", "Class", "Meal"], r#"[["Ana",8,"2b","Soup"],["Ben",7,"2a","Rice"],["Cem",7,"2a","Rice"]]"#),
        refresh_of("q2", "Teams", &["Size", "Lead", "Team"], r#"[[3,"Dea","Red"],[4,"Eva","Blue"]]"#)
    );
    tell("both, the first gets wider", &try_edit(&mut workbook, &both));
    say("both", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone", &workbook);
    let twice = format!("{},{}", refresh(&["Name"], r#"[["Ana"]]"#), refresh(&THREE, TWO_ROWS));
    tell("the same query twice", &try_edit(&mut workbook, &twice));
    say("twice", &workbook);
}

#[test]
pub(super) fn p09_formats() {
    let mut workbook = with_result();
    make(&mut workbook, r#"{"action":"setCellStyle","target":"Data!B3:B4","style":{"numberFormat":{"code":"yyyy-mm-dd"}}}"#);
    make(&mut workbook, r#"{"action":"setCellStyle","target":"Data!D3:D4","style":{"numberFormat":{"code":"0.00"}}}"#);
    let format = |workbook: &Workbook| {
        for row in 1..7 {
            let ids: Vec<_> = (1..7).map(|column| workbook.store().get_cell(0, row, column).style()).collect();
            println!("   formats row {}: {ids:?}", row + 1);
        }
    };
    format(&workbook);
    make(&mut workbook, &refresh(&["Name", "New", "Class", "Meal"], r#"[[1,1,1,1],[2,2,2,2],[3,3,3,3],[4,4,4,4]]"#));
    println!("-- two rows and one column more");
    format(&workbook);
    make(&mut workbook, &refresh(&["Meal", "Name", "Class"], r#"[[1,1,1],[2,2,2]]"#));
    println!("-- another order: Meal Name Class");
    format(&workbook);
}

#[test]
pub(super) fn p10_totals_and_no_header() {
    let mut workbook = with_result();
    tell("totals", &try_edit(&mut workbook, r#"{"action":"setTableRows","name":"Signups","totals":true}"#));
    tell("a total", &try_edit(&mut workbook, r#"{"action":"writeCells","target":"Data!D5","values":[[{"formula":"=SUBTOTAL(103,Signups[Meal])"}]]}"#));
    tell("no header", &try_edit(&mut workbook, r#"{"action":"setTableRows","name":"Signups","header":false}"#));
    say("no header, with totals", &workbook);
    tell("refresh", &try_edit(&mut workbook, &refresh(&["Age", "Name", "Meal"], r#"[[8,"Ana","Soup"],[7,"Ben","Rice"],[9,"Cem","Rice"]]"#)));
    say("refreshed", &workbook);
    tell("empty", &try_edit(&mut workbook, &refresh(&["Age", "Name", "Meal"], "[]")));
    say("empty", &workbook);
}

#[test]
pub(super) fn p13_two_people_add_a_step_with_the_same_id() {
    let mut workbook = with_result();
    let step = |what: &str| format!(r#"{{"action":"setObject","type":"savedQuery","id":"q1","object":{{"steps":[{{"put":{{"id":"1","order":0,"step":{what}}}}}]}}}}"#);
    let mine = edits_from_json(&format!("[{}]", step(r#"{"select":["a"]}"#))).unwrap();
    make(&mut workbook, &step(r#"{"filter":{"isNull":"a"}}"#));
    println!("-- theirs: {}", workbook.store().probe_objects("savedQuery"));
    tell("mine, made without having seen it", &workbook.edit(mine, &EditOptions::default()));
    println!("-- after: {}", workbook.store().probe_objects("savedQuery"));
}

#[test]
pub(super) fn p15_others_during_a_refresh() {
    let mut workbook = with_result();
    let whole = workbook.store().probe_objects("savedQuery");
    let query = whole.trim_start_matches('[').strip_suffix(']').unwrap().replace("\"cell\":\"B2\"", "\"cell\":\"B9\"");
    // They let it load elsewhere; my undo of an older refresh brings `output` back whole.
    make(&mut workbook, &refresh(&["Name", "Class"], r#"[["Ana","2b"]]"#));
    put_as_other(&mut workbook, &format!(r#"[{{"type":"savedQuery","put":{}}}]"#, query.replace("Signups\",\"start", "Other\",\"start")));
    say("they change table name and start cell", &workbook);
    tell("undo", &workbook.undo(&UndoOptions::default()));
    say("undone", &workbook);
}

#[test]
pub(super) fn p16_own_columns_beside_new_ones() {
    let mut workbook = with_neighbours();
    make(&mut workbook, r#"{"action":"insertCells","target":"Data!B2:B4","shift":"right"}"#);
    tell("resize", &try_edit(&mut workbook, r#"{"action":"resizeTable","name":"Signups","target":"Data!B2:E4"}"#));
    tell("own", &try_edit(&mut workbook, r#"{"action":"writeCells","target":"Data!B2:B4","values":[["Mine"],["m1"],["m2"]]}"#));
    say("own column in front", &workbook);
    tell("new first", &try_edit(&mut workbook, &refresh(&["No", "Name", "Class", "Meal"], r#"[[1,"Ana","2b","Soup"],[2,"Ben","2a","Rice"]]"#)));
    say("refreshed", &workbook);
    tell("only own left and a new one", &try_edit(&mut workbook, &refresh(&["Z"], r#"[[1],[2]]"#)));
    say("refreshed", &workbook);
}

#[test]
pub(super) fn p17_a_table_from_a_file() {
    // As an import gives it: the query names the table, and no columns.
    let mut workbook = new(11, 14);
    write(&mut workbook, "Data!B2:D4", r#"[["Name","Class","Meal"],["Ana","2b","Soup"],["Ben","2a","Rice"]]"#);
    let answer = workbook.store.change_objects(r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Signups","area":"B2:D4","columns":[{"id":"1","name":"Name"},{"id":"2","name":"Class"},{"id":"3","name":"Meal"}]}}]"#);
    println!("{answer}");
    tell("the first refresh has no Meal", &try_edit(&mut workbook, &refresh(&["Name", "Class"], r#"[["Eva","3a"],["Fay","3b"]]"#)));
    say("refreshed", &workbook);
    tell("the second one neither", &try_edit(&mut workbook, &refresh(&["Name", "Class"], r#"[["Gil","3a"],["Hal","3b"]]"#)));
    say("refreshed", &workbook);
}

#[test]
pub(super) fn p18_both_add_a_step() {
    // Two changes made for the same query, each with a new step of its own.
    use sheetwrite_document::{Document, DocumentObject};
    let _ = std::any::type_name::<(Document, DocumentObject)>();
    let mut workbook = with_result();
    let add = |what: &str| format!(r#"{{"action":"setObject","type":"savedQuery","id":"q1","object":{{"steps":[{{"put":{{"id":"3","order":7,"step":{what}}}}}]}}}}"#);
    make(&mut workbook, &add(r#"{"select":["a"]}"#));
    // Theirs comes first on the server: mine is taken off, theirs is made, mine goes on again.
    tell("mine off", &workbook.undo(&UndoOptions::default()));
    make(&mut workbook, &add(r#"{"filter":{"isNull":"a"}}"#));
    tell("mine again", &try_edit(&mut workbook, &add(r#"{"select":["a"]}"#)));
    println!("{}", workbook.store().probe_objects("savedQuery"));
}

#[test]
pub(super) fn p19_edge_of_the_sheet() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(16_384, 6);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = workbook_of(store);
    save(&mut workbook, "q1", "Signups", "t1", "XFB2");
    make(&mut workbook, &refresh(&THREE, TWO_ROWS));
    tell("one column too many", &try_edit(&mut workbook, &refresh(&["Name", "Class", "Meal", "Age"], r#"[["Ana","2b","Soup",8]]"#)));
    println!("   tables {}", workbook.store().sheet_objects(0, "table").unwrap());
    let mut workbook = with_result();
    write(&mut workbook, "Data!XFD9", r#"[["edge"]]"#);
    tell("a value in the last column of Excel", &try_edit(&mut workbook, &refresh(&["Name", "Class", "Meal", "Age"], r#"[["Ana","2b","Soup",8]]"#)));
}

#[test]
pub(super) fn p14_growth() {
    for count in [250, 500, 1000, 2000] {
        let names: Vec<_> = (0..count).map(|number| format!("c{number}")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let row = format!("[[{}]]", vec!["1"; count].join(","));
        let mut workbook = new(count + 5, 6);
        let start = std::time::Instant::now();
        make(&mut workbook, &refresh(&names, &row));
        let first = start.elapsed();
        let start = std::time::Instant::now();
        make(&mut workbook, &refresh(&names, &row.replace('1', "2")));
        let same = start.elapsed();
        let mut other = names.clone();
        let extra: Vec<_> = (0..count / 10).map(|number| format!("n{number}")).collect();
        other.extend(extra.iter().map(String::as_str));
        let start = std::time::Instant::now();
        let row = format!("[[{}]]", vec!["3"; other.len()].join(","));
        make(&mut workbook, &refresh(&other, &row));
        println!("{count} columns: first {first:?}, same again {same:?}, a tenth new {:?}", start.elapsed());
    }
}
