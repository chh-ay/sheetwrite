//! A long run, not a test for every day. Several people edit one after the other, and each
//! hears of the others' changes. `STORIES` and `SEED` in the environment.

use super::on_every_screen::{held_to_the_end, screen};
use super::*;
use crate::store::edits::confirmed_changes::changes_of;
use crate::store::edits::tests::any_edit::{all_actions, Random};

const STEPS: usize = 14;
const WRONG_SHOWN: usize = 12;

fn setting(name: &str, otherwise: u32) -> u32 {
    std::env::var(name).map_or(otherwise, |text| text.parse().unwrap())
}

/// Lines and cells at and near the end of the sheet, on one axis for each story.
fn near_the_end(random: &mut Random, axis: Axis) -> String {
    let number = random.below(90) + 1;
    let texts: &[&str] = match axis {
        Axis::Row => &[
            r#"{"action":"writeCells","target":"Data!B1048576","values":#}"#,
            r#"{"action":"writeCells","target":"Data!A1048574:C1048575","values":#}"#,
            r#"{"action":"clearCells","target":"Data!1048574:1048576"}"#,
            r#"{"action":"clearCells","target":"Data!A:C"}"#,
            r#"{"action":"insertCells","target":"Data!3:4"}"#,
            r#"{"action":"insertCells","target":"Data!9:9"}"#,
            r#"{"action":"insertCells","target":"Data!1048575:1048575"}"#,
            r#"{"action":"insertCells","target":"Data!B2:B3","shift":"down"}"#,
            r#"{"action":"deleteCells","target":"Data!2:3"}"#,
            r#"{"action":"deleteCells","target":"Data!1048576:1048576"}"#,
            r#"{"action":"copyCells","source":"Data!A1:C2","target":"Data!A1048574"}"#,
            r#"{"action":"writeCells","target":"Data!E6","values":[["=SUM(A5:A1048576)"]]}"#,
        ],
        Axis::Column => &[
            r#"{"action":"writeCells","target":"Data!XFD2","values":#}"#,
            r#"{"action":"writeCells","target":"Data!XFB1:XFC3","values":#}"#,
            r#"{"action":"clearCells","target":"Data!XFB:XFD"}"#,
            r#"{"action":"clearCells","target":"Data!2:4"}"#,
            r#"{"action":"insertCells","target":"Data!B:C"}"#,
            r#"{"action":"insertCells","target":"Data!XFC:XFC"}"#,
            r#"{"action":"insertCells","target":"Data!B2:C2","shift":"right"}"#,
            r#"{"action":"deleteCells","target":"Data!B:B"}"#,
            r#"{"action":"deleteCells","target":"Data!XFD:XFD"}"#,
            r#"{"action":"copyCells","source":"Data!A1:B3","target":"Data!XFB1"}"#,
        ],
    };
    random.one_of(texts).replace('#', &number.to_string())
}

fn next_edit(random: &mut Random, axis: Axis, actions: &[String]) -> String {
    match random.below(10) {
        0..=3 => near_the_end(random, axis),
        4..=5 => EDITS[random.below(EDITS.len())].to_owned(),
        _ => {
            let action = &actions[random.below(actions.len())];
            random.edit(action)
        }
    }
}

/// The edit is made here, and this is what everybody else gets. `None` when nothing changed,
/// or when it needs a style that the others don't have.
fn sent(sender: &mut CellStore, edit: &str) -> Option<[Vec<Change>; 2]> {
    let style_count = sender.styles.count();
    let undo = apply(sender, &format!("[{edit}]")).1?.changes.undo;
    let redo = sender.make_undo(&undo).unwrap().undo;
    if sender.styles.count() > style_count {
        sender.styles.truncate(style_count);
        return None;
    }
    sender.make_undo(&redo).unwrap();
    Some([changes_of(&redo), changes_of(&undo)])
}

enum Story {
    Good {
        sent_count: usize,
    },
    /// A screen can't store the last row and all columns at once.
    TooLarge,
    Wrong(String),
}

fn tell(seed: u32, actions: &[String]) -> Story {
    let mut random = Random(seed);
    random.below(2);
    let (axis, full) = [(Axis::Row, ALL_ROWS), (Axis::Column, ALL_COLUMNS)][random.below(2)];
    let objects: [Objects<'_>; 3] = [
        &[],
        &[
            ("note", NOTE),
            ("conditionalFormat", FORMAT),
            ("validationRule", RULE),
        ],
        &[
            ("note", NOTE_ON_LAST_ROW),
            ("note", NOTE_ON_LAST_COLUMN),
            ("merge", MERGE_ON_LAST_ROWS),
        ],
    ];
    let objects = objects[random.below(3)];
    let mut screens = [
        screen(SMALL, objects, random.below(2) == 0),
        screen(LARGE, objects, random.below(2) == 0),
        screen(full, objects, random.below(2) == 0),
    ];
    for store in &mut screens {
        for style in [
            r#"{"font":{"bold":true}}"#,
            r#"{"protection":{"locked":false}}"#,
            r#"{"font":{"bold":true},"protection":{"locked":false}}"#,
        ] {
            let set =
                format!(r#"[{{"action":"setCellStyle","target":"Data!D9","style":{style}}}]"#);
            apply(store, &set);
        }
        apply(
            store,
            r#"[{"action":"enterText","target":"Data!D8","text":"50%"}]"#,
        );
    }

    let mut told = Vec::new();
    let mut sent_count = 0;
    for _ in 0..STEPS {
        let is_from_server = random.below(8) == 0;
        let sender = random.below(3);
        let lists = if is_from_server {
            let first = u32::try_from(random.below(12)).unwrap();
            let count = u32::try_from(random.below(3) + 1).unwrap();
            told.push(format!("server inserts {count} at {first}"));
            vec![vec![insert_of(Lines::new(axis, first, count).unwrap())]]
        } else {
            let edit = next_edit(&mut random, axis, actions);
            told.push(format!("{sender}: {edit}"));
            let Some([made, undo]) = sent(&mut screens[sender], &edit) else {
                continue;
            };
            if random.below(4) == 0 {
                screens[sender].make_confirmed(&undo).unwrap();
                told.push(format!("{sender}: undo"));
                vec![made, undo]
            } else {
                vec![made]
            }
        };
        sent_count += 1;

        for (index, store) in screens.iter_mut().enumerate() {
            if !is_from_server && index == sender {
                continue;
            }
            for changes in &lists {
                match store.make_confirmed(changes) {
                    Ok(_) => {}
                    Err(ChangeRefusal::NoRoom(_)) => return Story::TooLarge,
                    Err(refusal) => {
                        return Story::Wrong(format!(
                            "seed {seed}, screen {index} refuses: {refusal:?}\n    {}",
                            told.join("\n    ")
                        ));
                    }
                }
            }
        }

        let held = screens.each_mut().map(|store| {
            store.recompute(0);
            held_to_the_end(store)
        });
        if held.iter().any(|other| *other != held[0]) {
            let at = held.each_ref().map(|other| {
                let differs = held[0].split(' ').zip(other.split(' '));
                let mut places = differs.enumerate().filter(|(_, (one, two))| one != two);
                places
                    .next()
                    .map(|(place, (one, two))| format!("{place}: {one} | {two}"))
            });
            return Story::Wrong(format!(
                "seed {seed}, differ at {at:?}\n    {}",
                told.join("\n    ")
            ));
        }
    }
    Story::Good { sent_count }
}

#[test]
fn random_edits_of_several_people_end_the_same_on_every_screen() {
    let (story_count, first_seed) = (setting("STORIES", 40), setting("SEED", 1));
    let actions = all_actions();
    let (mut sent_total, mut too_large_count, mut wrong) = (0, 0, Vec::new());
    for number in 0..story_count {
        let seed = (first_seed + number).wrapping_mul(0x9E37_79B9) | 1;
        let made = std::panic::catch_unwind(|| tell(seed, &actions));
        match made {
            Ok(Story::Good { sent_count }) => sent_total += sent_count,
            Ok(Story::TooLarge) => too_large_count += 1,
            Ok(Story::Wrong(what)) => wrong.push(what),
            Err(_) => wrong.push(format!("seed {seed}: PANICKED")),
        }
        if number % 500 == 499 {
            println!("{} stories, {} wrong", number + 1, wrong.len());
        }
    }
    println!(
        "RESULT {story_count} stories from {first_seed}, {sent_total} edits sent, \
         {too_large_count} too large, {} wrong",
        wrong.len()
    );
    for what in wrong.iter().take(WRONG_SHOWN) {
        println!("WRONG {what}");
    }
    assert!(wrong.is_empty());
}
