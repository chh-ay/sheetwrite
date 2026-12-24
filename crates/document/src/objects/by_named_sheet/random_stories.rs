//! Random changes and edits, made in a document whose indexes are kept up and in one
//! that was read a moment ago and has none. Both must do the same.
//!
//! `STORIES` and `SEED` in the environment make it longer than a test should be.
//! `SHOW` prints each step with the document before it, and `OUTCOMES` what became
//! of each step, to compare two versions of the checks.

use crate::document::recorded_edits::{edit, objects};
use crate::document::tests::Random;
use crate::json_answers::document_as_changes;
use crate::{ChangeError, Document};

const SHEETS: [&str; 3] = ["s1", "Other", "Third"];
const STEPS: usize = 25;
const OF_WORKBOOK: [&str; 4] = ["measure", "calculatedColumn", "hierarchy", "pivot"];

impl Random {
    fn pick<'p>(&mut self, from: &[&'p str]) -> &'p str {
        from[self.under(from.len())]
    }

    fn under(&mut self, end: usize) -> usize {
        usize::try_from(self.below(u32::try_from(end).unwrap())).unwrap()
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "a long run of this test is asked for from outside"
)]
fn setting(name: &str) -> Option<u64> {
    std::env::var(name).ok().map(|text| text.parse().unwrap())
}

fn area(random: &mut Random) -> String {
    let (column, row) = (random.under(6), random.under(12) + 1);
    let last_column = column + random.under(3);
    let letter = |index: usize| char::from(b'A' + u8::try_from(index).unwrap());

    let last_row = row + random.under(4);
    if (column, row) == (last_column, last_row) {
        format!("{}{row}", letter(column))
    } else {
        format!("{}{row}:{}{last_row}", letter(column), letter(last_column))
    }
}

fn formula(random: &mut Random) -> String {
    let sheet = random.pick(&["", "s1!", "Other!", "Third!"]);
    let other = random.pick(&["", "s1!", "Other!", "Third!"]);
    let cell = random.pick(&["B2", "$B$3", "C$4", "$A5", "$B$2:$B$6"]);

    format!("=SUM({sheet}{cell})+{other}$C$7")
}

/// An object that is put or removed; ids and names meet often.
fn change(random: &mut Random, id: usize) -> String {
    let own_sheet = random.pick(&SHEETS);
    let object_type = random.pick(&[
        "name",
        "validationRule",
        "conditionalFormat",
        "table",
        "table",
        "table",
        "note",
        "sparklineGroup",
        "namedView",
        "slicer",
        "pivot",
        "measure",
        "calculatedColumn",
        "hierarchy",
    ]);
    let is_of_workbook =
        OF_WORKBOOK.contains(&object_type) || object_type == "name" && random.under(2) == 0;
    let place = if is_of_workbook {
        String::new()
    } else {
        format!(r#""sheetId":"{own_sheet}","#)
    };
    if random.under(5) == 0 {
        return format!(r#"{{"type":"{object_type}",{place}"remove":"o{id}"}}"#);
    }

    let (on, reads) = (area(random), formula(random));
    let fields = match object_type {
        "name" => {
            let name = random.pick(&["Rate", "rate", "Net", "Tax", "Table_1"]);
            let target = if random.under(2) == 0 {
                format!(r#"{{"formula":"{reads}"}}"#)
            } else {
                let cells_sheet = random.pick(&SHEETS);
                format!(r#"{{"cells":{{"sheetId":"{cells_sheet}","area":"{on}"}}}}"#)
            };
            format!(r#""name":"{name}","target":{target}"#)
        }
        "validationRule" => format!(
            r#""areas":["{on}"],"condition":{{"formula":"{reads}"}},"alert":{{"style":"stop"}}"#
        ),
        "conditionalFormat" => {
            format!(r#""areas":["{on}"],"priority":1,"condition":{{"formula":"{reads}"}}"#)
        }
        "table" => {
            let (row, name) = (
                random.under(9) + 1,
                random.pick(&["Table_1", "Table_2", "Net"]),
            );
            format!(
                r#""name":"{name}","area":"B{row}:C{}","columns":[{{"id":"a","name":"H1"}},{{"id":"b","name":"H2"}}]"#,
                row + 1 + random.under(3)
            )
        }
        "note" => format!(r#""cell":"{}","text":"n""#, on.split(':').next().unwrap()),
        _ => on_demand_fields(random, object_type),
    };

    format!(r#"{{"type":"{object_type}",{place}"put":{{"id":"o{id}",{fields}}}}}"#)
}

/// The kinds whose rules ask for names and cells that others have.
fn on_demand_fields(random: &mut Random, object_type: &str) -> String {
    let name = random.pick(&["Net", "net", "Tax", "Rate"]);
    let table = random.pick(&["o1", "o2"]);

    match object_type {
        "sparklineGroup" => {
            let row = random.under(6) + 1;
            let sparklines: Vec<_> = ["A", "B", "C"][random.under(3)..]
                .iter()
                .map(|column| format!(r#"{{"cell":"{column}{row}","source":{{"name":"N"}}}}"#))
                .collect();
            format!(
                r#""sparklineType":"line","sparklines":[{}]"#,
                sparklines.join(",")
            )
        }
        "namedView" => format!(r#""name":"{name}","filters":[]"#),
        "slicer" => {
            let first = random.under(4);
            format!(
                r#""name":"{name}","anchor":{{"fixed":{{"fromLeftInEmu":0,"fromTopInEmu":0,"size":{{"widthInEmu":1,"heightInEmu":1}}}}}},"connections":[{{"pivotId":"o{first}","fieldId":0}},{{"pivotId":"o{}","fieldId":0}}]"#,
                first + 1
            )
        }
        "pivot" => format!(
            r#""name":"P","source":{{"tableId":"{table}"}},"startCell":{{"sheetId":"s1","cell":"A1"}},"fields":[],"rows":[],"columns":[],"values":[]"#
        ),
        "measure" => format!(r#""name":"{name}","tableId":"{table}","formula":"=1""#),
        "calculatedColumn" => {
            format!(r#""name":"{name}","tableId":"{table}","formula":"=1","position":0"#)
        }
        "hierarchy" => format!(r#""name":"{name}","tableId":"{table}","levels":["a"]"#),
        _ => panic!("no fields for {object_type}"),
    }
}

fn words(random: &mut Random) -> String {
    let own_sheet = random.pick(&SHEETS);
    let row = random.under(12) + 1;
    let last = row + random.under(2);
    let column = random.pick(&["A", "B", "C", "D"]);
    let what = match random.under(12) {
        0 | 1 => format!("insert rows {row}:{last}"),
        2 => format!("delete rows {row}:{last}"),
        3 => format!("insert columns {column}:{column}"),
        4 => format!("delete columns {column}:{column}"),
        5 => format!(
            "move rows {row}:{last} before {}",
            last + 2 + random.under(4)
        ),
        6 => {
            let before = random.pick(&["F", "G", "H"]);
            format!("move columns {column}:{column} before {before}")
        }
        7 => format!("sort {}", area(random)),
        8 | 9 => {
            let way = random.pick(&["insert down", "insert right", "delete up", "delete left"]);
            let (verb, towards) = way.split_once(' ').unwrap();
            format!("{verb} {} {towards}", area(random))
        }
        _ => {
            let target = random.pick(&SHEETS);
            format!("cut {} to {target}!{column}{row}", area(random))
        }
    };

    format!("{own_sheet}: {what}")
}

#[expect(
    clippy::disallowed_macros,
    clippy::print_stdout,
    reason = "who starts a long run reads what it did"
)]
fn show(text: &str) {
    println!("{text}");
}

/// Makes changes or an edit; the reason when it is refused.
fn make(document: &mut Document, step: &str) -> Result<(), String> {
    if step.starts_with('[') {
        let undo = document.change_from_json(step);
        undo.map(|_| ()).map_err(|why| {
            assert!(
                !matches!(why, ChangeError::Unreadable(_)),
                "{why:?}: {step}"
            );
            format!("{why:?}")
        })
    } else {
        edit(document, step).map_err(|why| format!("{why:?}"))
    }
}

#[test]
fn indexes_never_change_what_an_edit_does() {
    let first_seed = setting("SEED").unwrap_or(1);
    let mut counts = [[0_u64; 2]; 2];

    for seed in first_seed..first_seed + setting("STORIES").unwrap_or(60) {
        let mut random = Random(seed << 32);
        let mut document = Document::with_sheets(&SHEETS);
        let mut story = Vec::new();

        for _ in 0..STEPS {
            let is_change = random.under(2) == 0;
            let step = if is_change {
                // No list can have one object twice.
                let first_id = random.under(5);
                let ids = first_id..=first_id + random.under(3);
                let together = ids.map(|id| change(&mut random, id % 5));
                format!("[{}]", together.collect::<Vec<_>>().join(","))
            } else {
                words(&mut random)
            };
            story.push(step.clone());
            if setting("SHOW").is_some() {
                show(&format!("{} => {step}", document_as_changes(&document)));
            }

            let mut without_index = Document::with_sheets(&SHEETS);
            without_index
                .change_from_json(&document_as_changes(&document))
                .unwrap();
            let done = [&mut document, &mut without_index].map(|each| make(each, &step));
            if setting("OUTCOMES").is_some() {
                show(&format!("seed {seed}: {:?} <= {step}", done[0]));
            }

            counts[usize::from(is_change)][usize::from(done[0].is_ok())] += 1;
            assert_eq!(done[0], done[1], "seed {seed}: {story:#?}");
            assert_eq!(
                objects(&document),
                objects(&without_index),
                "seed {seed}: {story:#?}"
            );
        }
    }

    let [[edits_refused, edits_made], [changes_refused, changes_made]] = counts;
    show(&format!(
        "edits: {edits_made} made, {edits_refused} refused; \
         changes: {changes_made} made, {changes_refused} refused"
    ));
    assert!(edits_made > 0 && edits_refused > 0 && changes_made > 0 && changes_refused > 0);
}
