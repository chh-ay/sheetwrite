//! Random edits of every kind over every kind of lock.

use sheetwrite_document::{edits_from_json, EditStatus, ProblemCode};

use super::locks::protect;
use super::{apply, check, put, store, write};
use crate::store::CellStore;
use crate::types::KIND_NUMBER;

const ROUNDS: u32 = 150;

pub(super) struct Random(pub(super) u32);

impl Random {
    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        usize::try_from(self.0).unwrap() % limit
    }

    pub(super) fn one_of<'t>(&mut self, texts: &[&'t str]) -> &'t str {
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

    pub(super) fn edit(&mut self, action: &str) -> String {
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
            _ => String::new(),
        };
        let separator = if fields.is_empty() { "" } else { "," };
        format!(r#"{{"action":"{action}"{separator}{fields}}}"#)
    }
}

/// The names of all kinds, as the answer to an unknown one gives them.
pub(super) fn all_actions() -> Vec<String> {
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

/// The numbers that stood in closed cells and don't any more, `None` if the edit changed
/// nothing.
fn lost_numbers(kind: &str, edit: &str) -> Option<Vec<u32>> {
    let mut store = locked_workbook(kind);
    let mut numbers = closed_numbers(&mut store);
    let result = apply(&mut store, &format!("[{edit}]")).0;
    if result.status != EditStatus::Changed {
        return None;
    }

    let after = closed_numbers(&mut store);
    numbers.retain(|number| after.binary_search(number).is_err());
    Some(numbers)
}

/// How many random edits of a kind changed a locked workbook, and what they did wrong.
fn try_edits(action: &str, random: &mut Random, wrong: &mut Vec<String>) -> usize {
    let mut changed = 0;
    for kind in ["sheet", "range", "formula", "formula on another sheet"] {
        for edit in (0..ROUNDS).map(|_| random.edit(action)) {
            let lost = lost_numbers(kind, &edit);
            changed += usize::from(lost.is_some());
            if let Some(numbers) = lost.filter(|numbers| !numbers.is_empty()) {
                wrong.push(format!("{kind}: {edit} loses or opens {numbers:?}"));
            }
        }
    }
    changed
}

/// Nobody has a permission here. So each number in a closed cell is still there afterwards,
/// perhaps in another place, and its cell is still closed.
#[test]
fn no_edit_changes_a_locked_cell_or_opens_it() {
    let mut random = Random(0x2545_F491);
    let mut wrong = Vec::new();

    for action in all_actions() {
        let changed = try_edits(&action, &mut random, &mut wrong);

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
