//! Random edits of every kind over every kind of lock.

use std::collections::BTreeSet;

use sheetwrite_document::{
    edits_from_json, BlockCells, CellChange, EditOptions, EditStatus, NewIds, OnRefusedCell,
    ProblemCode, SheetId, UndoOptions,
};

use super::locks::{protect, protect_as};
use super::{apply, put, size, store, write};
use crate::convert::usize_from_u32;
use crate::store::edits::held_cells::cells_of;
use crate::store::edits::made_changes::tests::{at, block, Content};
use crate::store::CellStore;
use crate::workbook::Workbook;

const ROUNDS: u32 = 150;
const QUERY_SOURCE: &str = r#""source":{"host":{"sourceId":"form","columns":[{"id":"a","name":"A","type":"text"}]}},"steps":[]"#;
const COLUMNS: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "H"];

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

    /// The name of a row or a column.
    fn line(&mut self) -> String {
        if self.below(2) == 0 {
            self.one_of(&COLUMNS).to_owned()
        } else {
            (self.below(10) + 1).to_string()
        }
    }

    fn cells_or_lines(&mut self, cell: &str, shift: &str) -> String {
        let first = self.below(6) + 1;
        let last = first + self.below(2);
        match self.below(6) {
            0 => format!(r#""target":"Data!{first}:{last}""#),
            1 => format!(
                r#""target":"Data!{first}:{first},{}:{}""#,
                last + 2,
                last + 2
            ),
            2 => {
                let column = self.one_of(&COLUMNS);
                format!(r#""target":"Data!{column}:{column}""#)
            }
            _ => format!(r#""target":"{cell}","shift":"{shift}""#),
        }
    }

    fn style(&mut self) -> &'static str {
        self.one_of(&[
            r#"{"protection":{"locked":false}}"#,
            r#"{"font":{"bold":true}}"#,
            r#"{"font":{"bold":true},"protection":{"locked":false}}"#,
        ])
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one short arm for each kind of edit, best read as one list"
    )]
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
                self.cells_or_lines(&cell, shift)
            }
            "deleteCells" => {
                let shift = self.one_of(&["up", "left"]);
                self.cells_or_lines(&cell, shift)
            }
            "moveCells" => {
                if self.below(2) == 0 {
                    format!(r#""source":"{area}","startCell":"{cell}""#)
                } else {
                    let line = self.line();
                    let mode = r#""destinationMode":"insert""#;
                    format!(r#""source":"Data!{line}:{line}","startCell":"{cell}",{mode}"#)
                }
            }
            "sortRows" => {
                // On the protected sheet, the rows from 5 on are open.
                let first = self.one_of(&["1", "5"]);
                let last = self.below(6) + 6;
                let key = r#"{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}"#;
                format!(r#""target":"Data!A{first}:D{last}","keys":[{key}]"#)
            }
            "setRowLayout" => {
                let first = self.below(6) + 1;
                let layout = self.one_of(&[r#""hidden":true"#, r#""heightInPixels":40"#]);
                format!(
                    r#""target":"Data!{first}:{}",{layout}"#,
                    first + self.below(3)
                )
            }
            "setColumnLayout" => {
                let column = self.one_of(&COLUMNS);
                let layout = self.one_of(&[
                    r#""hidden":true"#,
                    r#""widthInPixels":80"#,
                    r#""numberLocale":"de-DE""#,
                    r#""name":"price""#,
                ]);
                format!(r#""target":"Data!{column}:{column}",{layout}"#)
            }
            "addSheet" => {
                let name = self.one_of(&["New", "Later"]);
                let settings = self.one_of(&["", r#","settings":{"tabIndex":0}"#]);
                format!(r#""sheetName":"{name}"{settings}"#)
            }
            "updateSheetSettings" => self
                .one_of(&[
                    r#""sheetName":"Data","settings":{"frozenRowCount":1}"#,
                    r#""sheetName":"Data","settings":{"tabIndex":1}"#,
                    // The locks of some kinds read this sheet.
                    r#""sheetName":"Status","settings":{"name":"Done"}"#,
                    r#""sheetName":"Status","settings":{"visibility":"hidden"}"#,
                ])
                .to_owned(),
            "removeSheet" => {
                let name = self.one_of(&["Data", "Status"]);
                format!(r#""sheetName":"{name}""#)
            }
            "updateWorkbookSettings" => {
                r#""settings":{"iterativeCalculation":true,"maxIterations":3}"#.to_owned()
            }
            "mergeCells" => format!(r#""target":"{area}""#),
            "setObject" => {
                let cells = area.trim_start_matches("Data!");
                let object = match self.below(5) {
                    0 => r#""type":"note","object":{"cell":"B9","text":"new"}"#.to_owned(),
                    1 => format!(
                        r#""type":"link","object":{{"areas":["{cells}"],"target":{{"web":"https://example.com/"}}}}"#
                    ),
                    2 => format!(
                        r#""type":"validationRule","object":{{"areas":["{cells}"],"condition":{{"formula":"=A1>1"}},"alert":{{"style":"stop"}}}}"#
                    ),
                    3 => format!(
                        r#""type":"conditionalFormat","object":{{"areas":["{cells}"],"priority":1,"condition":{{"formula":"=A1>1"}},"style":{{}}}}"#
                    ),
                    _ => {
                        r#""type":"protectedRange","id":"r1","object":{"areas":["A9"]}"#.to_owned()
                    }
                };
                format!(r#""sheetName":"Data",{object}"#)
            }
            "removeObject" => {
                let named = self.one_of(&[
                    r#""type":"note","id":"n1""#,
                    r#""type":"protectedRange","id":"r1""#,
                ]);
                format!(r#""sheetName":"Data",{named}"#)
            }
            "setQueryResult" => {
                let id = self.one_of(&["q1", "q2"]);
                format!(
                    r#""id":"{id}","definitions":[{{"id":"{id}","object":{{"name":"{id} rows",{QUERY_SOURCE}}}}}],"columnNames":["A"],"rows":[["x"],["y"]]"#
                )
            }
            "createTable" => {
                let cells = self.one_of(&["A8:B10", "A5:B8", "A1:B4"]);
                format!(r#""target":"Data!{cells}","hasHeaderRow":true,"name":"New""#)
            }
            "tableToCells" => r#""name":"Sales""#.to_owned(),
            "resizeTable" => {
                let columns = self.one_of(&["D2:E", "F8:G"]);
                let last = self.below(4) + 9;
                format!(r#""name":"Sales","target":"Data!{columns}{last}""#)
            }
            "setTableRows" => {
                let rows = self.one_of(&[r#""totals":true"#, r#""header":false"#]);
                format!(r#""name":"Sales",{rows}"#)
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
    for (column, header) in [(5, "Item"), (6, "Amount")] {
        store.set_string(0, 7, column, header, 0);
    }
    store.commit_sources();
    put(
        &mut store,
        &[
            ("note", r#"{"id":"n1","cell":"E9","text":"old"}"#),
            (
                "table",
                r#"{"id":"t1","name":"Sales","area":"F8:G9","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Amount"}]}"#,
            ),
        ],
    );
    for (id, first) in [("q1", "B2"), ("q2", "F2")] {
        let answer = store.change_objects(&format!(
            r#"[{{"type":"savedQuery","put":{{"id":"{id}","name":"{id} rows",{QUERY_SOURCE},"output":{{"tableId":"{id}t","tableName":"Rows_{id}","startCell":{{"sheetId":"s1","cell":"{first}"}}}}}}}}]"#
        ));
        assert!(!answer.contains("\"code\""), "{answer}");
    }
    lock(&mut store, kind);
    store
}

/// Protects A1:D6 in this way.
fn lock(store: &mut CellStore, kind: &str) {
    let range =
        |lock: &str| format!(r#"{{"id":"r1","permission":"boss","areas":["A1:D6"]{lock}}}"#);
    let of_status = r#"{"id":"r2","permission":"boss","areas":["H1:H12"]}"#;
    match kind {
        "sheet" => {
            let open = r#"[{"action":"setCellStyle","target":"Data!A2:D2,A5:H12","style":{"protection":{"locked":false}}}]"#;
            assert_eq!(apply(store, open).0.status, EditStatus::Changed);
            protect(
                store,
                r#"{"allowsFormattingCells":true,"allowsInsertingRows":true,"allowsDeletingRows":true,"allowsSorting":true}"#,
            );
        }
        "range" => put_ranges(store, &[&range("")]),
        "formula" => {
            let own = range(r#","lockedWhen":"=$H1=\"Done\"""#);
            put_ranges(store, &[&own, of_status]);
        }
        // Closed while none of the states is blank, so one that comes between them opens it.
        "states in three columns" | "states in three rows" => {
            let states = r#"[[1,2,3],[4,5,""],[6,7,8]]"#;
            let written = apply(store, &write("Data!F1:H3", states)).0;
            assert_eq!(written.status, EditStatus::Changed);
            let own = if kind == "states in three rows" {
                range(r#","lockedWhen":"=COUNTBLANK($F$1:$F$3)=0""#)
            } else {
                range(r#","lockedWhen":"=COUNTBLANK($F1:$H1)=0""#)
            };
            let of_states = r#"{"id":"r2","permission":"boss","areas":["F1:H12"]}"#;
            put_ranges(store, &[&own, of_states]);
        }
        // Each cell says itself whether it is closed. In column B, the other sheet does.
        "formula for each cell" => {
            lock_states(store);
            let own = range(r#","lockedWhen":"=OR(A1>1025,A1=\"Done\")""#);
            write_formulas(store, "Data!B1:B6", 6, |row| format!("=Status!$A{row}"));
            put_ranges(store, &[&own]);
        }
        // Rows may come and go above the locked cells of the other sheet.
        "formula with a place on a protected sheet" => {
            write_formulas(store, "Data!H1:H12", 12, |row| {
                format!("=INDEX(Status!$A:$A,{row})")
            });
            let own = range(r#","lockedWhen":"=$H1=\"Done\"""#);
            put_ranges(store, &[&own, of_status]);
            protect_as(
                store,
                "s2",
                r#"{"allowsInsertingRows":true,"allowsDeletingRows":true,"allowsSorting":true}"#,
            );
        }
        // Whoever may write a state can open its row, so the rows of the states are locked, too.
        _ => {
            lock_states(store);

            if kind == "formula on another sheet" {
                let own = range(r#","lockedWhen":"=Status!$A1=\"Done\"""#);
                put_ranges(store, &[&own]);
            } else {
                write_formulas(store, "Data!H1:H12", 12, |row| format!("=Status!$A{row}"));
                let own = range(r#","lockedWhen":"=$H1=\"Done\"""#);
                put_ranges(store, &[&own, of_status]);
            }
        }
    }
}

fn put_ranges(store: &mut CellStore, ranges: &[&str]) {
    let objects: Vec<_> = ranges
        .iter()
        .map(|range| ("protectedRange", *range))
        .collect();
    put(store, &objects);
}

/// Writes a formula for each row into a column of this many rows.
fn write_formulas(store: &mut CellStore, target: &str, rows: u32, formula: impl Fn(u32) -> String) {
    let cells = (1..=rows).map(|row| format!(r#"[{{"formula":"{}"}}]"#, formula(row)));
    let column = format!("[{}]", cells.collect::<Vec<_>>().join(","));
    let written = apply(store, &write(target, &column)).0;
    assert_eq!(written.status, EditStatus::Changed);
}

/// Closes the rows of the other sheet that are done.
fn lock_states(store: &mut CellStore) {
    let on_status = r#"[{"type":"protectedRange","sheetId":"s2","put":{"id":"r3","permission":"boss","areas":["A1:B12"],"lockedWhen":"=$A1=\"Done\""}}]"#;
    let answer = store.change_objects(on_status);
    assert!(!answer.contains("\"code\""), "{answer}");
}

/// Its kind, the bits of its number, its text or formula, and its style.
type Cell = (u32, u64, Option<String>, u32);

/// What each cell of A1:H12 holds and looks like, and whether it is closed. The result of a
/// formula isn't held, because it changes with the cells that it reads.
#[derive(Debug, PartialEq)]
struct State {
    cells: Vec<Cell>,
    is_closed: Vec<bool>,
}

impl State {
    fn of(workbook: &mut Workbook) -> Self {
        let (columns, rows) = size();
        let places = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
        let store = workbook.store();
        let held = places.map(|(row, column)| {
            let cell = store.get_cell(0, row, column);
            let kind = u32::from(cell.kind());
            match store.formula_source(0, row, column) {
                Some(formula) => (0, 0, Some(formula), cell.style()),
                None => (kind, cell.num().to_bits(), cell.string(), cell.style()),
            }
        });
        let cells = held.collect();

        let mut is_closed = vec![false; rows * columns];
        let options = EditOptions {
            on_refused_cell: OnRefusedCell::Skip,
            ..EditOptions::default()
        };
        let everywhere = edits_from_json(&write("Data!A1:H12", "-1")).unwrap();
        for problem in workbook.check(everywhere, &options).problems {
            let places = problem.places.as_ref().map_or_else(
                || problem.location.iter().cloned().collect(),
                |places| places.as_slice().to_vec(),
            );
            let areas = places.iter().flat_map(|place| place.areas());
            for (row, column) in areas.flat_map(|area| cells_of(*area)) {
                is_closed[usize_from_u32(row) * columns + usize_from_u32(column)] = true;
            }
        }
        Self { cells, is_closed }
    }

    fn closed_cells(&self) -> impl Iterator<Item = &Cell> {
        let cells = self.cells.iter().zip(&self.is_closed);
        cells.filter_map(|(cell, is_closed)| is_closed.then_some(cell))
    }

    /// The numbers from 1,000 on, which stand in only one cell each.
    fn closed_numbers(&self) -> BTreeSet<u64> {
        let numbers = self.closed_cells().map(|(_, bits, _, _)| *bits);
        numbers
            .filter(|bits| f64::from_bits(*bits) >= 1_000.0)
            .collect()
    }
}

/// These leave every cell in its place.
const IN_PLACE: [&str; 17] = [
    "writeCells",
    "enterText",
    "setCellStyle",
    "clearCells",
    "copyCells",
    "fillCells",
    "setRowLayout",
    "setColumnLayout",
    "addSheet",
    "updateSheetSettings",
    "updateWorkbookSettings",
    "mergeCells",
    "setObject",
    "removeObject",
    "createTable",
    "tableToCells",
    "resizeTable",
];

/// Somebody else, whom no lock stops, says that all rows are done.
fn lock_all_rows(workbook: &mut Workbook, kind: &str) {
    let on_other_sheet = kind == "formula on another sheet";
    let (sheet, column) = if on_other_sheet { ("s2", 0) } else { ("s1", 7) };
    let done = vec![Content::Text("Done"); 12];
    let states = CellChange::Block {
        sheet: SheetId::new(sheet).unwrap(),
        cells: BlockCells::at(at(0, column), block(12, 1, &done, None)).unwrap(),
    };
    workbook.make_confirmed(vec![states.into()]).unwrap();
}

/// What an edit did wrong, `None` if it changed nothing.
fn faults(kind: &str, action: &str, edit: &str) -> Option<Vec<String>> {
    let mut workbook = Workbook::new(locked_workbook(kind), NewIds::new(1));
    let before = State::of(&mut workbook);
    let edits = edits_from_json(&format!("[{edit}]")).unwrap();
    if workbook.edit(edits, &EditOptions::default()).status != EditStatus::Changed {
        return None;
    }

    let after = State::of(&mut workbook);
    let mut faults = Vec::new();
    let mut opened = before.closed_numbers();
    opened.retain(|number| !after.closed_numbers().contains(number));
    // As in Excel, a protected sheet can be removed whole.
    let removes_protected = kind == "sheet" && action == "removeSheet";
    if !opened.is_empty() && !removes_protected {
        let numbers: Vec<f64> = opened.into_iter().map(f64::from_bits).collect();
        faults.push(format!("loses or opens {numbers:?}"));
    }
    // Then no cell of Data moves, also none without a number.
    let mut states = before.is_closed.iter().zip(&after.is_closed);
    if edit.contains("Status!") && states.any(|(was_closed, is_closed)| *was_closed && !is_closed) {
        faults.push("opens a cell of the other sheet".to_owned());
    }
    if IN_PLACE.contains(&action) {
        let mut cells = before.cells.iter().zip(&after.cells).zip(&before.is_closed);
        // The protected sheet allows new formats, but none that opens a cell. A formula goes on
        // reading a sheet that gets another name.
        let is_same = |old: &Cell, new: &Cell| {
            let formula = new.2.as_ref().map(|own| own.replace("Done!", "Status!"));
            (old.0, old.1, &old.2) == (new.0, new.1, &formula)
                && (kind == "sheet" || old.3 == new.3)
        };
        if cells.any(|((old, new), is_closed)| *is_closed && !is_same(old, new)) {
            faults.push("changes a closed cell".to_owned());
        }
    }

    let undone = workbook.undo(&UndoOptions::default());
    if undone.status != EditStatus::Changed || State::of(&mut workbook) != before {
        faults.push(format!("isn't undone: {:?}", undone.problems));
    }
    let redone = workbook.redo(&UndoOptions::default());
    if redone.status != EditStatus::Changed || State::of(&mut workbook) != after {
        faults.push(format!("isn't made again: {:?}", redone.problems));
    }

    // Other columns take the states along, deleted rows take their cells along, and cells that
    // lock themselves have other places.
    let has_columns = COLUMNS.map(|column| edit.contains(&format!("!{column}:{column}\"")));
    if kind.starts_with("formula")
        && kind != "formula for each cell"
        && action != "deleteCells"
        && !has_columns.contains(&true)
    {
        lock_all_rows(&mut workbook, kind);
        let own = State::of(&mut workbook).is_closed;
        let closed = own.chunks(8).flat_map(|row| &row[..4]);
        let count = closed.filter(|is_closed| **is_closed).count();
        if count < 24 {
            faults.push(format!("leaves {count} of 24 cells in the range"));
        }
    }
    Some(faults)
}

/// How many random edits of a kind changed a locked workbook, and what they did wrong.
fn try_edits(action: &str, random: &mut Random, wrong: &mut Vec<String>) -> usize {
    let mut changed = 0;
    for kind in [
        "sheet",
        "range",
        "formula",
        "formula on another sheet",
        "formula through another sheet",
        "formula for each cell",
        "formula with a place on a protected sheet",
        "states in three columns",
        "states in three rows",
    ] {
        for _ in 0..ROUNDS {
            let mut edit = random.edit(action);
            if random.below(3) == 0 {
                edit = format!("{edit},{}", random.edit(action));
            }
            if random.below(4) == 0 {
                edit = edit.replace("Data!", "Status!");
            }
            let found = faults(kind, action, &edit);
            changed += usize::from(found.is_some());
            let each = found.into_iter().flatten();
            wrong.extend(each.map(|fault| format!("{kind}: {edit} {fault}")));
        }
    }
    changed
}

/// Nobody has a permission here. So each number in a closed cell is still there afterwards,
/// perhaps in another place, and its cell is still closed. The range has all its cells, also
/// when other rows are locked later. Undo and redo bring back exactly what was there.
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
