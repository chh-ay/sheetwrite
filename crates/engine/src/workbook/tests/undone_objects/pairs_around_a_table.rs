//! Each of my edits around a table beside each of somebody else's edits of that table.

use super::their_fields::sent_after;
use super::*;

const TABLE: &str = r#"{"id":"o","name":"Sales","area":"A3:C7","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Price"}]}"#;

const MINE: [&str; 24] = [
    r#"{"action":"deleteCells","target":"Data!1:1"}"#,
    r#"{"action":"deleteCells","target":"Data!4:4"}"#,
    r#"{"action":"deleteCells","target":"Data!5:5"}"#,
    r#"{"action":"deleteCells","target":"Data!7:7"}"#,
    r#"{"action":"deleteCells","target":"Data!6:7"}"#,
    r#"{"action":"deleteCells","target":"Data!7:8"}"#,
    r#"{"action":"deleteCells","target":"Data!9:9"}"#,
    r#"{"action":"deleteCells","target":"Data!A:A"}"#,
    r#"{"action":"deleteCells","target":"Data!B:B"}"#,
    r#"{"action":"deleteCells","target":"Data!C:C"}"#,
    r#"{"action":"deleteCells","target":"Data!D:D"}"#,
    r#"{"action":"deleteCells","target":"Data!B3:B7","shift":"left"}"#,
    r#"{"action":"deleteCells","target":"Data!A5:C5","shift":"up"}"#,
    r#"{"action":"deleteCells","target":"Data!A7:C7","shift":"up"}"#,
    r#"{"action":"insertCells","target":"Data!1:1"}"#,
    r#"{"action":"insertCells","target":"Data!5:5"}"#,
    r#"{"action":"insertCells","target":"Data!8:8"}"#,
    r#"{"action":"insertCells","target":"Data!B:B"}"#,
    r#"{"action":"insertCells","target":"Data!B3:B7","shift":"right"}"#,
    r#"{"action":"insertCells","target":"Data!A5:C5","shift":"down"}"#,
    r#"{"action":"moveCells","source":"Data!A3:C7","startCell":"Data!A14"}"#,
    r#"{"action":"resizeTable","name":"Sales","target":"Data!A3:C6"}"#,
    r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
    r#"{"action":"writeCells","target":"Data!B3","values":"Count"}"#,
];

type IsStillThere = fn(&Table) -> bool;

/// `AREA` is where the table is after my edit, `LARGER` has more rows and fewer columns.
const THEIRS: [(&str, IsStillThere); 5] = [
    (
        r#"{"action":"setObject","sheetName":"Data","type":"table","id":"o","object":{"name":"Orders"}}"#,
        |table| table.name.as_str() == "Orders",
    ),
    (
        r#"{"action":"setTableRows","name":"Sales","header":false}"#,
        |table| table.hides_header,
    ),
    (
        r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
        |table| table.has_totals,
    ),
    (
        r#"{"action":"resizeTable","name":"Sales","target":"Data!LARGER"}"#,
        // My undo may take one of its rows or give it one.
        |table| table.area.last().row.index() - table.area.first().row.index() >= 6,
    ),
    (
        r#"{"action":"moveCells","source":"Data!AREA","startCell":"Data!A12"}"#,
        |table| table.area.first().row.index() >= 10,
    ),
];

fn start() -> Workbook {
    let mut workbook = with("table", TABLE);
    let cells = r#"[["Item","Units","Price"],["a",2,10],["b",3,20],["a",5,30],["c",7,40]]"#;
    write(&mut workbook, "Data!A3:C7", cells);
    workbook
}

fn table_of(workbook: &Workbook) -> Table {
    let scope = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    let objects = workbook.store().document().objects();
    let mut tables = objects.iter(&scope, ObjectType::Table);
    match tables.next() {
        Some(DocumentObject::Table(table)) => (**table).clone(),
        other => panic!("there is one table: {other:?}"),
    }
}

fn with_places(edit: &str, workbook: &Workbook) -> String {
    let saved = objects(workbook, "table");
    let (_, from_area) = saved.split_once(r#""area":""#).unwrap();
    let (area, _) = from_area.split_once('"').unwrap();
    let first_row = table_of(workbook).area.first().row.index() + 1;
    let larger = format!("A{first_row}:B{}", first_row + 7);
    edit.replace("AREA", area).replace("LARGER", &larger)
}

/// Their edit is still there after my undo, or the undo says that it has met it.
#[test]
fn an_undo_never_loses_somebody_elses_edit_of_a_table_without_a_word() {
    let mut lost = Vec::new();
    for mine in MINE {
        for (theirs, is_there) in THEIRS {
            if mine == theirs {
                // It would change nothing any more.
                continue;
            }
            let mut workbook = start();
            make(&mut workbook, mine);
            let sent = sent_after(start(), mine, &with_places(theirs, &workbook));
            workbook.make_confirmed(sent).unwrap();
            let with_theirs = table_of(&workbook);
            assert!(is_there(&with_theirs), "{mine} | {theirs}");

            let undone = workbook.undo(&UndoOptions::default());

            let is_told = codes(&undone).contains(&ProblemCode::ChangedByOther);
            if !is_there(&table_of(&workbook)) && !is_told {
                lost.push(format!("{mine} | {theirs}"));
            }
        }
    }
    assert_eq!(lost, Vec::<String>::new());
}
