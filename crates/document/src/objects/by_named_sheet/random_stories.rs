//! Random changes and edits, made in a document whose indexes are kept up and in one
//! that was read a moment ago and has none. Both must do the same.
//!
//! `STORIES` and `SEED` in the environment make it longer than a test should be.

use crate::document::recorded_edits::{edit, objects};
use crate::document::tests::Random;
use crate::json_answers::document_as_changes;
use crate::Document;

const SHEETS: [&str; 3] = ["s1", "Other", "Third"];
const STEPS: usize = 25;

impl Random {
    fn pick<'p>(&mut self, from: &[&'p str]) -> &'p str {
        from[self.under(from.len())]
    }

    fn under(&mut self, end: usize) -> usize {
        usize::try_from(self.below(u32::try_from(end).unwrap())).unwrap()
    }
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |text| text.parse().unwrap())
}

fn area(random: &mut Random) -> String {
    let (column, row) = (random.under(6), random.under(12) + 1);
    let last_column = column + random.under(3);
    let letter = |index: usize| char::from(b'A' + u8::try_from(index).unwrap());

    format!(
        "{}{row}:{}{}",
        letter(column),
        letter(last_column),
        row + random.under(4)
    )
}

fn formula(random: &mut Random) -> String {
    let sheet = random.pick(&["", "s1!", "Other!", "Third!"]);
    let other = random.pick(&["", "s1!", "Other!", "Third!"]);
    let cell = random.pick(&["B2", "$B$3", "C$4", "$A5", "$B$2:$B$6"]);

    format!("=SUM({sheet}{cell})+{other}$C$7")
}

/// An object that is put or removed; ids and names meet often.
fn change(random: &mut Random) -> String {
    let own_sheet = random.pick(&SHEETS);
    let id = format!("o{}", random.under(5));
    let object_type = random.pick(&[
        "name",
        "validationRule",
        "conditionalFormat",
        "table",
        "note",
    ]);
    let is_of_workbook = object_type == "name" && random.under(2) == 0;
    let place = if is_of_workbook {
        String::new()
    } else {
        format!(r#""sheetId":"{own_sheet}","#)
    };
    if random.under(5) == 0 {
        return format!(r#"{{"type":"{object_type}",{place}"remove":"{id}"}}"#);
    }

    let (on, reads) = (area(random), formula(random));
    let fields = match object_type {
        "name" => {
            let name = random.pick(&["Rate", "rate", "Net", "Tax", "T1"]);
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
            let (row, name) = (random.under(9) + 1, random.pick(&["T1", "T2", "Net"]));
            format!(
                r#""name":"{name}","area":"B{row}:C{}","columns":[{{"id":"a","name":"H1"}},{{"id":"b","name":"H2"}}]"#,
                row + 1 + random.under(3)
            )
        }
        _ => format!(r#""cell":"{}","text":"n""#, on.split_once(':').unwrap().0),
    };

    format!(r#"{{"type":"{object_type}",{place}"put":{{"id":"{id}",{fields}}}}}"#)
}

fn words(random: &mut Random) -> String {
    let own_sheet = random.pick(&SHEETS);
    let row = random.under(12) + 1;
    let last = row + random.under(2);
    let column = random.pick(&["A", "B", "C", "D"]);
    let what = match random.under(7) {
        0 | 1 => format!("insert rows {row}:{last}"),
        2 => format!("delete rows {row}:{last}"),
        3 => format!("insert columns {column}:{column}"),
        4 => format!("delete columns {column}:{column}"),
        5 => format!("move rows {row}:{row} before {}", row + 2 + random.under(4)),
        _ => {
            let target = random.pick(&SHEETS);
            format!("cut {} to {target}!{column}{row}", area(random))
        }
    };

    format!("{own_sheet}: {what}")
}

#[test]
fn indexes_never_change_what_an_edit_does() {
    let first_seed = number("SEED", 1);
    let mut counts = [[0_u64; 2]; 2];

    for seed in first_seed..first_seed + number("STORIES", 60) {
        let mut random = Random(seed << 32);
        let mut document = Document::with_sheets(&SHEETS);
        let mut story = Vec::new();

        for _ in 0..STEPS {
            let is_change = random.under(2) == 0;
            let step = if is_change {
                let together = (0..=random.under(3)).map(|_| change(&mut random));
                format!("[{}]", together.collect::<Vec<_>>().join(","))
            } else {
                words(&mut random)
            };
            story.push(step.clone());
            if std::env::var("SHOW").is_ok() {
                println!("{} => {step}", document_as_changes(&document));
            }

            let mut without_index = Document::with_sheets(&SHEETS);
            without_index
                .change_from_json(&document_as_changes(&document))
                .unwrap();
            let done = [&mut document, &mut without_index].map(|each| {
                if is_change {
                    each.change_from_json(&step)
                        .map(drop)
                        .map_err(|why| format!("{why:?}"))
                } else {
                    edit(each, &step).map_err(|why| format!("{why:?}"))
                }
            });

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
    println!("edits: {edits_made} made, {edits_refused} refused; changes: {changes_made} made, {changes_refused} refused");
    assert!(edits_made > 0 && edits_refused > 0 && changes_made > 0 && changes_refused > 0);
}
