//! Random stories with edits of objects. After every step the whole sheet is compared: cells
//! with their formulas and formats, and every kind of object that an edit can change.

use std::collections::BTreeMap;

use super::*;
use crate::tests::support::xorshift;

const KINDS: [&str; 9] = [
    "note",
    "link",
    "merge",
    "protectedRange",
    "validationRule",
    "conditionalFormat",
    "table",
    "name",
    "spillHolder",
];

struct Sheet {
    cells: Vec<String>,
    objects: Vec<String>,
}

fn sheet_of(workbook: &Workbook) -> Sheet {
    let store = workbook.store();
    let places = (0..14).flat_map(|row| (0..10).map(move |column| (row, column)));
    Sheet {
        cells: places
            .map(|(row, column)| {
                let cell = store.get_cell(0, row, column);
                format!(
                    "{:?}/{:?}/{}/{}",
                    cell.string(),
                    cell.num(),
                    formula_text(store, 0, row, column),
                    cell.style()
                )
            })
            .collect(),
        objects: KINDS
            .map(|kind| store.sheet_objects(0, kind).unwrap_or_default())
            .to_vec(),
    }
}

/// What is different, the first place of each sort.
fn difference(one: &Sheet, other: &Sheet) -> Option<String> {
    let objects = KINDS.iter().zip(one.objects.iter().zip(&other.objects));
    let mut found: Vec<String> = objects
        .filter(|(_, (left, right))| left != right)
        .map(|(kind, (left, right))| format!("{kind}: {left} != {right}"))
        .collect();
    let cells = one.cells.iter().zip(&other.cells).enumerate();
    let first = cells.filter(|(_, (left, right))| left != right).next();
    found.extend(first.map(|(at, (left, right))| {
        format!("cell {}{}: {left} != {right}", ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"][at % 10], at / 10 + 1)
    }));
    (!found.is_empty()).then(|| found.join(" ; "))
}

struct Chance(u32);

impl Chance {
    fn below(&mut self, bound: usize) -> usize {
        xorshift(&mut self.0, bound)
    }

    fn of<'t>(&mut self, texts: &[&'t str]) -> &'t str {
        texts[self.below(texts.len())]
    }

    fn area(&mut self) -> String {
        const COLUMNS: [&str; 7] = ["A", "B", "C", "D", "E", "F", "G"];
        if self.below(12) == 0 {
            return self.of(&["B:B", "2:3", "C:D", "4:4"]).to_owned();
        }
        let (column, row) = (self.below(5), self.below(7) + 1);
        let (wide, high) = (self.below(3), self.below(3));
        format!(
            "{}{row}:{}{}",
            COLUMNS[column],
            COLUMNS[column + wide],
            row + high
        )
    }

    fn cell(&mut self) -> String {
        format!("{}{}", self.of(&["A", "B", "C", "D", "E"]), self.below(8) + 1)
    }

    /// The id of an object of this kind, if there is one.
    fn id(&mut self, workbook: &Workbook, kind: &str) -> String {
        let all = workbook.store.sheet_objects(0, kind).unwrap_or_default();
        let ids: Vec<&str> = all
            .split(r#"{"id":""#)
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        if ids.is_empty() {
            "none".to_owned()
        } else {
            ids[self.below(ids.len())].to_owned()
        }
    }

    fn table_name(&mut self, workbook: &Workbook) -> String {
        let all = workbook.store.sheet_objects(0, "table").unwrap_or_default();
        let mut names = all.split(r#","name":""#).skip(1);
        let first = names.next().and_then(|rest| rest.split('"').next());
        first.unwrap_or("Table1").to_owned()
    }

    fn object(&mut self, kind: &str) -> String {
        let (area, cell) = (self.area(), self.cell());
        let limit = self.below(9);
        match kind {
            "note" => format!(r#"{{"cell":"{cell}","text":"T{limit}"}}"#),
            "link" => {
                format!(r#"{{"areas":["{area}"],"target":{{"web":"https://example.com/{limit}"}}}}"#)
            }
            "validationRule" => format!(
                r#"{{"areas":["{area}"],"condition":{{"formula":"=$A2>{limit}"}},"alert":{{"style":"stop"}}}}"#
            ),
            "conditionalFormat" => format!(
                r#"{{"areas":["{area}"],"priority":{},"condition":{{"formula":"=$A2>{limit}"}},"style":{{}}}}"#,
                limit + 1
            ),
            _ => format!(r#"{{"areas":["{area}"],"label":"L{limit}"}}"#),
        }
    }

    fn edit(&mut self, workbook: &Workbook) -> (&'static str, String) {
        let (area, cell, number) = (self.area(), self.cell(), self.below(20));
        let kind = self.of(&[
            "note",
            "link",
            "validationRule",
            "conditionalFormat",
            "protectedRange",
        ]);
        match self.below(17) {
            0 | 1 => (
                "write",
                format!(
                    r#"{{"action":"writeCells","target":"Data!{cell}","values":[[{number},"t{number}"],[null,{{"formula":"=SUM(A1:C4)+{number}"}}]]}}"#
                ),
            ),
            2 => (
                "clear",
                format!(r#"{{"action":"clearCells","target":"Data!{area}"}}"#),
            ),
            3 => {
                let part = self.of(&["content", "styles", "notes", "links", "validationRules"]);
                (
                    "clear parts",
                    format!(
                        r#"{{"action":"clearCells","target":"Data!{area}","parts":["{part}"]}}"#
                    ),
                )
            }
            4 | 5 => (
                "merge",
                format!(r#"{{"action":"mergeCells","target":"Data!{area}"}}"#),
            ),
            6 | 7 => {
                let object = self.object(kind);
                (
                    "add object",
                    format!(
                        r#"{{"action":"setObject","sheetName":"Data","type":"{kind}","object":{object}}}"#
                    ),
                )
            }
            8 => {
                let (id, object) = (self.id(workbook, kind), self.object(kind));
                (
                    "change object",
                    format!(
                        r#"{{"action":"setObject","sheetName":"Data","type":"{kind}","id":"{id}","object":{object}}}"#
                    ),
                )
            }
            9 => {
                let gone = self.of(&["merge", kind]);
                let id = self.id(workbook, gone);
                (
                    "remove object",
                    format!(
                        r#"{{"action":"removeObject","sheetName":"Data","type":"{gone}","id":"{id}"}}"#
                    ),
                )
            }
            10 => {
                let lines = self.of(&["1:1", "2:3", "4:4", "B:B", "C:D", "6:6"]);
                let action = self.of(&["insertCells", "deleteCells"]);
                (
                    "lines",
                    format!(r#"{{"action":"{action}","target":"Data!{lines}"}}"#),
                )
            }
            11 => (
                "move",
                format!(
                    r#"{{"action":"moveCells","source":"Data!{area}","startCell":"Data!{cell}"}}"#
                ),
            ),
            12 => (
                "format",
                format!(
                    r#"{{"action":"setCellStyle","target":"Data!{area}","style":{{"protection":{{"locked":false}}}}}}"#
                ),
            ),
            13 => {
                let has_header = self.of(&["true", "false"]);
                (
                    "create table",
                    format!(
                        r#"{{"action":"createTable","target":"Data!{area}","hasHeaderRow":{has_header}}}"#
                    ),
                )
            }
            14 => {
                let name = self.table_name(workbook);
                (
                    "resize table",
                    format!(
                        r#"{{"action":"resizeTable","name":"{name}","target":"Data!{area}"}}"#
                    ),
                )
            }
            15 => {
                let (name, row) = (self.table_name(workbook), self.of(&["header", "totals"]));
                let is_shown = self.of(&["true", "false"]);
                (
                    "table rows",
                    format!(
                        r#"{{"action":"setTableRows","name":"{name}","{row}":{is_shown}}}"#
                    ),
                )
            }
            _ => {
                let name = self.table_name(workbook);
                (
                    "table to cells",
                    format!(r#"{{"action":"tableToCells","name":"{name}"}}"#),
                )
            }
        }
    }
}

/// These are made whole or not at all.
const WHOLE: [&str; 5] = [
    "merge",
    "create table",
    "resize table",
    "table rows",
    "table to cells",
];

/// Whether two rules are on one cell. The areas are read from the JSON of the rules.
fn rules_overlap(workbook: &Workbook) -> bool {
    let sheet_id = SheetId::new("s1").unwrap();
    (0..14).any(|row| {
        (0..10).any(|column| {
            let cell = sheetwrite_base::CellPos {
                row: sheetwrite_base::Row::new(row).unwrap(),
                col: sheetwrite_base::Col::new(column).unwrap(),
            };
            let at = [sheetwrite_base::Area::new(cell, cell)];
            let store = workbook.store();
            store
                .objects_on(&sheet_id, ObjectType::ValidationRule, &at)
                .len()
                > 1
        })
    })
}

fn number_from(name: &str, otherwise: u32) -> u32 {
    let given = std::env::var(name).ok();
    given.and_then(|text| text.parse().ok()).unwrap_or(otherwise)
}

#[test]
fn object_stories() {
    let (first, count) = (number_from("STORY_FIRST", 1), number_from("STORY_COUNT", 200));
    let mut faults: BTreeMap<String, (u32, String)> = BTreeMap::new();
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();

    for story in first..first + count {
        let mut chance = Chance(story.wrapping_mul(2_654_435_761) | 1);
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:C3", "[[1,2,3],[4,5,6],[7,8,9]]");
        let mut told = Vec::new();

        for _ in 0..10 {
            if chance.below(9) == 0 {
                let closed = chance.cell();
                protect(
                    &mut workbook,
                    &format!(
                        r#"{{"id":"p{}","areas":["{closed}"],"permission":"finance"}}"#,
                        told.len()
                    ),
                );
                told.push(format!("closed {closed}"));
            }
            let skips = chance.below(3) == 0;
            let (name, edit) = chance.edit(&workbook);
            told.push(format!("{edit}{}", if skips { " (skip)" } else { "" }));

            let before = sheet_of(&workbook);
            let had_overlap = rules_overlap(&workbook);
            let options = EditOptions {
                on_refused_cell: if skips {
                    OnRefusedCell::Skip
                } else {
                    OnRefusedCell::RejectBatch
                },
                ..EditOptions::default()
            };
            let edits = edits_from_json(&format!("[{edit}]")).unwrap();
            let result = workbook.edit(edits, &options);
            let after = sheet_of(&workbook);
            let made = difference(&before, &after);
            *seen.entry(format!("{name} {:?}", result.status)).or_default() += 1;

            let mut fault = |kind: String, what: String| {
                let entry = faults.entry(kind);
                let story = format!("story {story}: {what}\n      {}", told.join("\n      "));
                entry.or_insert((0, story)).0 += 1;
            };
            if result.status != EditStatus::Changed {
                if let Some(what) = made {
                    fault(format!("{name}: says {:?}, and changed", result.status), what);
                }
                continue;
            }
            let stops = [
                ProblemCode::Protected,
                ProblemCode::ProtectedSheet,
                ProblemCode::Locked,
            ];
            let is_stopped = codes(&result).iter().any(|code| stops.contains(code));
            if WHOLE.contains(&name) && is_stopped {
                fault(format!("{name}: made in part"), made.unwrap_or_default());
            }
            if !had_overlap && rules_overlap(&workbook) {
                fault(format!("{name}: two rules on one cell"), after.objects[4].clone());
            }

            let undone = workbook.undo(&UndoOptions::default());
            let back = sheet_of(&workbook);
            if let Some(what) = difference(&before, &back) {
                let status = undone.status;
                fault(format!("{name}: undo {status:?} differs"), what);
                break;
            }
            let redone = workbook.redo(&UndoOptions::default());
            let again = sheet_of(&workbook);
            if let Some(what) = difference(&after, &again) {
                let status = redone.status;
                fault(format!("{name}: redo {status:?} differs"), what);
                break;
            }
        }
    }

    println!("STORIES {first} to {}", first + count - 1);
    for (what, times) in seen {
        println!("STORIES made: {times:7} {what}");
    }
    for (kind, (times, story)) in &faults {
        println!("STORIES FAULT {times} times: {kind}\n   {story}");
    }
    println!("STORIES {} kinds of faults", faults.len());
}
