//! Long random stories, only on this branch: my edits of an object among other people's
//! inserted and deleted rows and columns, all of mine undone and done again.
//!
//! `STORIES` is their number, `FIRST_SEED` the first seed and `STORIES_FILE` the report.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};

use sheetwrite_document::EditOptions;

use super::undone_objects::{kinds, Kind};
use super::*;

struct Random(u64);

impl Random {
    /// xorshift64*, so that a seed gives the same story everywhere.
    fn below(&mut self, limit: u32) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let mixed = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33;
        u32::try_from(mixed % u64::from(limit)).unwrap()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Ending {
    Right,
    /// An undo or a redo said that somebody else's change stands in its way.
    Told,
    Wrong(String),
}

fn shift_by_other(random: &mut Random) -> (Change, String) {
    let axis = if random.below(3) == 0 {
        Axis::Column
    } else {
        Axis::Row
    };
    let first = random.below(if axis == Axis::Row { 7 } else { 4 });
    let count = 1 + random.below(2);
    let lines = Lines::new(axis, first, count).unwrap();
    let is_insert = random.below(2) == 0;
    let edit = if is_insert {
        LineShift::Insert(lines)
    } else {
        LineShift::Remove(lines)
    };
    let word = if is_insert { "insert" } else { "delete" };
    let change = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(edit),
    });
    (change, format!("they {word} {axis:?} {first}+{count}"))
}

fn tell(kind: &Kind, seed: u64) -> Ending {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut workbook = kind.workbook();
    let mut only_theirs = kind.workbook();
    let mut story = String::new();
    let mut own_count = 0;

    for _ in 0..2 + random.below(6) {
        if random.below(2) == 0 {
            let edits = [&kind.mine, &kind.mine_again, &kind.remove()].map(String::clone);
            let edit = &edits[usize::try_from(random.below(3)).unwrap()];
            let list = edits_from_json(&format!("[{edit}]")).unwrap();
            let made = workbook.edit(list, &EditOptions::default());
            if made.status == EditStatus::Changed {
                own_count += 1;
                write!(story, "; mine {edit}").unwrap();
            }
        } else {
            let (change, said) = shift_by_other(&mut random);
            write!(story, "; {said}").unwrap();
            only_theirs.make_confirmed(vec![change.clone()]).unwrap();
            workbook.make_confirmed(vec![change]).unwrap();
        }
    }

    let options = UndoOptions::default();
    let with_mine = kind.objects(&workbook);
    let mut was_told = false;
    for _ in 0..own_count {
        was_told |= !workbook.undo(&options).problems.is_empty();
    }
    let undone = kind.objects(&workbook);
    let expected = kind.objects(&only_theirs);
    for _ in 0..own_count {
        was_told |= !workbook.redo(&options).problems.is_empty();
    }
    let redone = kind.objects(&workbook);

    if was_told {
        Ending::Told
    } else if undone != expected {
        Ending::Wrong(format!(
            "undone\n  is  {undone}\n  not {expected}\n  after{story}"
        ))
    } else if redone != with_mine {
        Ending::Wrong(format!(
            "redone\n  is  {redone}\n  not {with_mine}\n  after{story}"
        ))
    } else {
        Ending::Right
    }
}

fn number_from(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).map_or(otherwise, |text| text.parse().unwrap())
}

#[test]
fn objects_come_back_in_long_stories() {
    let first = number_from("FIRST_SEED", 1);
    let count = number_from("STORIES", 700);
    let kinds = kinds();
    let mut endings: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    let mut report = String::new();
    let mut wrong_count = 0;

    for seed in first..first + count {
        let kind = &kinds[usize::try_from(seed).unwrap() % kinds.len()];
        let ending = catch_unwind(AssertUnwindSafe(|| tell(kind, seed)))
            .unwrap_or_else(|_| Ending::Wrong("the engine stopped".to_owned()));
        let word = match &ending {
            Ending::Right => "right",
            Ending::Told => "told",
            Ending::Wrong(_) => "wrong",
        };
        *endings.entry((kind.object_type, word)).or_default() += 1;
        if let Ending::Wrong(what) = ending {
            wrong_count += 1;
            if wrong_count <= 200 {
                writeln!(report, "seed {seed} {}: {what}", kind.object_type).unwrap();
            }
        }
    }

    let summary = format!("seeds {first}+{count}, {wrong_count} wrong\n{endings:#?}\n{report}");
    if let Ok(file) = std::env::var("STORIES_FILE") {
        std::fs::write(file, &summary).unwrap();
    }
    assert_eq!(wrong_count, 0, "{summary}");
}
