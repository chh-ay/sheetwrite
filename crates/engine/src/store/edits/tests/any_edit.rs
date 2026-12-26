//! Random edits of every kind over every kind of lock.

use sheetwrite_document::{edits_from_json, EditStatus, ProblemCode};

use super::locks::protect;
use super::{apply, check, put, store, write};
use crate::store::CellStore;
use crate::types::KIND_NUMBER;

const ROUNDS: u32 = 150;

struct Random(u32);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        usize::try_from(self.0).unwrap() % limit
    }

    fn one_of<'t>(&mut self, texts: &[&'t str]) -> &'t str {
        texts[self.below(texts.len())]
    }

    fn cell(&mut self) -> String {
        let column = self.one_of(&["A", "B", "C", "D", "E"]);
        format!("Data!{column}{}", self.below(12) + 1)
    }

    fn area(&mut self) -> String {
        let row = self.below(8) + 1;
        let last = row + self.below(3);
        let cells = [
            "A1:C3", "B2", "A1:E12", "D1:E4", "A:A", "B:C", "1:1", "3:4", "12:12",
        ];
        match self.below(3) {
            0 => format!("Data!{}", self.one_of(&cells)),
            1 => format!("Data!A{row}:C{last}"),
            _ => format!("Data!{row}:{last}"),
        }
    }

    fn style(&mut self) -> &'static str {
        self.one_of(&[
            r#"{"protection":{"locked":false}}"#,
            r#"{"font":{"bold":true}}"#,
            r#"{"font":{"bold":true},"protection":{"locked":false}}"#,
        ])
    }

    fn edit(&mut self, action: &str) -> String {
        let (area, other, cell) = (self.area(), self.area(), self.cell());
        let style = self.style();
        let fields = match action {
            "writeCells" => match self.below(3) {
                0 => format!(r#""target":"{area}","values":7"#),
                1 => format!(
                    r#""target":"{cell}","styles":{{"new":{style}}},"cellStyles":[["new"]]"#
                ),
                _ => format!(
                    r#""target":"{cell}","values":[[7]],"styles":{{"new":{style}}},"cellStyles":[["new"]]"#
                ),
            },
            "enterText" => format!(r#""target":"{area}","text":"50%""#),
            "setCellStyle" => format!(r#""target":"{area}","style":{style}"#),
            "clearCells" => {
                let parts = self.one_of(&["", r#","parts":["styles"]"#]);
                format!(r#""target":"{area}"{parts}"#)
            }
            "copyCells" => {
                let parts = self.one_of(&["", r#","parts":["styles"]"#, r#","parts":["values"]"#]);
                format!(r#""source":"{other}","target":"{cell}"{parts}"#)
            }
            "fillCells" => {
                let row = self.below(4) + 1;
                format!(
                    r#""source":"Data!A{row}:D{row}","target":"Data!A{}:D{}""#,
                    row + 1,
                    row + 4
                )
            }
            "insertCells" => {
                let shift = self.one_of(&["down", "right"]);
                format!(r#""target":"{cell}","shift":"{shift}""#)
            }
            "deleteCells" => {
                let shift = self.one_of(&["up", "left"]);
                format!(r#""target":"{cell}","shift":"{shift}""#)
            }
            "moveCells" => {
                if self.below(2) == 0 {
                    format!(r#""source":"{area}","startCell":"{cell}""#)
                } else {
                    let row = self.below(10) + 1;
                    let mode = r#""destinationMode":"insert""#;
                    format!(r#""source":"Data!{row}:{row}","startCell":"{cell}",{mode}"#)
                }
            }
            "sortRows" => {
                // On the protected sheet, the rows from 5 on are open.
                let first = self.one_of(&["1", "5"]);
                let last = self.below(6) + 6;
                let key = r#"{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}"#;
                format!(r#""target":"Data!A{first}:D{last}","keys":[{key}]"#)
            }
            "mergeCells" => format!(r#""target":"{area}""#),
            "setObject" => {
                let (id, object) = match self.below(4) {
                    0 => (
                        "",
                        r#""type":"note","object":{"cell":"E3","text":"new"}"#.to_owned(),
                    ),
                    1 => (
                        r#""id":"r1","#,
                        r#""type":"protectedRange","object":{"areas":["H12"]}"#.to_owned(),
                    ),
                    2 => (
                        r#""id":"r1","#,
                        r#""type":"protectedRange","object":{"lockedWhen":"=1=2"}"#.to_owned(),
                    ),
                    _ => {
                        let cells = area.trim_start_matches("Data!");
                        let object = format!(
                            r#""type":"protectedRange","object":{{"areas":["{cells}"],"lockedWhen":"=1=2"}}"#
                        );
                        ("", object)
                    }
                };
                format!(r#""sheetName":"Data",{id}{object}"#)
            }
            "removeObject" => {
                let named = self.one_of(&[
                    r#""type":"note","id":"n1""#,
                    r#""type":"protectedRange","id":"r1""#,
                    r#""type":"protectedRange","id":"r2""#,
                ]);
                format!(r#""sheetName":"Data",{named}"#)
            }
            _ => String::new(),
        };
        let separator = if fields.is_empty() { "" } else { "," };
        format!(r#"{{"action":"{action}"{separator}{fields}}}"#)
    }
}

/// The names of all kinds, as the answer to an unknown one gives them.
fn all_actions() -> Vec<String> {
    let problems = edits_from_json(r#"[{"action":"?"}]"#).unwrap_err();
    let hint = problems[0].hint.trim_end_matches('.');
    let (_, names) = hint.split_once(" are ").unwrap();
    names.split(", ").map(str::to_owned).collect()
}

/// Rows 1 and 3 are done. Every cell of A1:D6 has a number of its own, so that it can be
/// found again.
fn locked_workbook(kind: &str) -> CellStore {
    let mut store = store();
    let status = store.add_sheet(2, 12);
    store.set_sheet_name(status, "s2", "Status");
    store.begin_mutation();
    for row in 0..6 {
        for column in 0..4 {
            let number = f64::from(u32::try_from(1_000 + row * 10 + column).unwrap());
            store.set_number(0, row, column, number, 0);
        }
    }
    for row in [0, 2] {
        store.set_string(status, row, 0, "Done", 0);
        store.set_string(0, row, 7, "Done", 0);
    }
    store.commit_sources();

    put(
        &mut store,
        &[("note", r#"{"id":"n1","cell":"E9","text":"old"}"#)],
    );
    let range = |lock: &str| format!(r#"{{"id":"r1","areas":["A1:D6"]{lock}}}"#);
    let of_status = r#"{"id":"r2","areas":["H1:H12"]}"#;
    match kind {
        "sheet" => {
            let open = r#"[{"action":"setCellStyle","target":"Data!A2:D2,A5:H12","style":{"protection":{"locked":false}}}]"#;
            assert_eq!(apply(&mut store, open).0.status, EditStatus::Changed);
            protect(
                &mut store,
                r#"{"allowsFormattingCells":true,"allowsInsertingRows":true,"allowsDeletingRows":true,"allowsSorting":true}"#,
            );
        }
        "range" => put(&mut store, &[("protectedRange", &range(""))]),
        "formula" => {
            let own = range(r#","lockedWhen":"=$H1=\"Done\"""#);
            put(
                &mut store,
                &[("protectedRange", &own), ("protectedRange", of_status)],
            );
        }
        _ => {
            let own = range(r#","lockedWhen":"=Status!$A1=\"Done\"""#);
            put(&mut store, &[("protectedRange", &own)]);
        }
    }
    store
}

/// One of each type that follows its cells.
const OBJECTS: [(&str, &str, &str); 7] = [
    ("merge", "m1", r#"{"id":"m1","area":"A10:B11"}"#),
    ("note", "n1", r#"{"id":"n1","cell":"C4","text":"note"}"#),
    (
        "link",
        "l1",
        r#"{"id":"l1","areas":["B6"],"target":{"web":"https://example.com/"}}"#,
    ),
    (
        "validationRule",
        "v1",
        r#"{"id":"v1","areas":["A3:C5"],"condition":{"formula":"=1=1"},"alert":{"style":"stop"}}"#,
    ),
    (
        "conditionalFormat",
        "f1",
        r#"{"id":"f1","areas":["B2:B9"],"priority":1,"condition":{"formula":"=1=1"}}"#,
    ),
    (
        "table",
        "t1",
        r#"{"id":"t1","name":"Sales","area":"D2:E5","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Amount"}]}"#,
    ),
    (
        "protectedRange",
        "p1",
        r#"{"id":"p1","areas":["C8:D8"],"lockedWhen":"=1=2"}"#,
    ),
];

/// These stand on blank cells in Excel's last row, where an insert has no room for them.
const OBJECTS_AT_THE_END: [(&str, &str, &str); 3] = [
    (
        "validationRule",
        "v2",
        r#"{"id":"v2","areas":["A1048576:C1048576"],"condition":{"formula":"=1=1"},"alert":{"style":"stop"}}"#,
    ),
    (
        "conditionalFormat",
        "f2",
        r#"{"id":"f2","areas":["A1048576:C1048576"],"priority":2,"condition":{"formula":"=1=1"}}"#,
    ),
    (
        "protectedRange",
        "p2",
        r#"{"id":"p2","areas":["A1048576:C1048576"],"lockedWhen":"=1=2"}"#,
    ),
];

fn name_of(row: usize, column: usize) -> String {
    let letter = char::from(b'A' + u8::try_from(column).unwrap());
    format!("Data!{letter}{}", row + 1)
}

/// The numbers from 1,000 on in cells that nobody may write into, in order.
fn closed_numbers(store: &mut CellStore) -> Vec<u32> {
    let (rows, columns) = (
        store.sheets[0].cells.row_count(),
        store.sheets[0].cells.n_cols(),
    );
    let mut closed = Vec::new();
    for (row, column) in (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column))) {
        let cell = store.get_cell(0, row, column);
        if cell.kind() != KIND_NUMBER || cell.num() < 1_000.0 {
            continue;
        }
        let number = cell.num();
        let tried = check(store, &write(&name_of(row, column), "-1"));
        if tried.status == EditStatus::Refused {
            closed.push(format!("{number}").parse().unwrap());
        }
    }
    closed.sort_unstable();
    closed.dedup();
    closed
}

#[test]
fn no_edit_loses_an_object_that_its_result_does_not_name() {
    let mut random = Random(0x1234_5678);
    let mut wrong = Vec::new();

    for objects in [&OBJECTS[..], &OBJECTS_AT_THE_END] {
        let put_objects: Vec<_> = objects
            .iter()
            .map(|(kind, _, json)| (*kind, *json))
            .collect();
        for action in all_actions() {
            for _ in 0..ROUNDS {
                let mut store = store();
                apply(&mut store, &write("Data!A1:C9", "3"));
                put(&mut store, &put_objects);

                let edit = random.edit(&action);
                let result = apply(&mut store, &format!("[{edit}]")).0;
                let is_there = |kind: &str, id: &str| {
                    let all = store.sheet_objects(0, kind).unwrap_or_default();
                    all.contains(&format!(r#"{{"id":"{id}""#))
                };
                let is_named = |id: &str| {
                    let mut changed = result.changed_objects.iter();
                    changed.any(|(key, object)| key.id.as_str() == id && object.is_none())
                };
                // In Excel, rules and conditional formats fall off the sheet. An insert that
                // would push off a protected range is refused.
                let is_pushed = edit.contains(r#""shift":"down""#) || action == "moveCells";
                let may_go = |id: &str| match id {
                    "v2" | "f2" => is_pushed,
                    "p2" => false,
                    _ => true,
                };
                let lost: Vec<_> = objects
                    .iter()
                    .filter(|(kind, id, _)| !is_there(kind, id) && !(may_go(id) && is_named(id)))
                    .map(|(_, id, _)| id)
                    .collect();
                if !lost.is_empty() {
                    wrong.push(format!("{edit} loses {lost:?}"));
                }
            }
        }
    }

    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Nobody has a permission here. So each number in a closed cell is still there afterwards,
/// perhaps in another place, and its cell is still closed.
#[test]
fn no_edit_changes_a_locked_cell_or_opens_it() {
    let mut random = Random(0x2545_F491);
    let mut wrong = Vec::new();

    for action in all_actions() {
        let mut changed = 0;
        for kind in ["sheet", "range", "formula", "formula on another sheet"] {
            for _ in 0..ROUNDS {
                let mut store = locked_workbook(kind);
                let before = closed_numbers(&mut store);
                let edit = random.edit(&action);
                let result = apply(&mut store, &format!("[{edit}]")).0;
                if result.status != EditStatus::Changed {
                    continue;
                }

                changed += 1;
                let after = closed_numbers(&mut store);
                let lost: Vec<_> = before
                    .iter()
                    .filter(|number| after.binary_search(number).is_err())
                    .collect();
                if !lost.is_empty() {
                    wrong.push(format!("{kind}: {edit} loses or opens {lost:?}"));
                }
            }
        }

        // A kind that can be made has to be among the edits above.
        let unmade = format!(r#"[{{"action":"{action}"}}]"#);
        let is_unknown_here = edits_from_json(&unmade).is_ok_and(|_| {
            let result = apply(&mut store(), &unmade).0;
            result.problems[0].code == ProblemCode::EditNotSupported
        });
        assert_eq!(changed == 0, is_unknown_here, "{action}: {changed} changed");
    }

    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
