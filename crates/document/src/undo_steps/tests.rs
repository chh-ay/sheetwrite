use std::collections::BTreeSet;
use std::rc::Rc;

use rustc_hash::FxHashSet;
use sheetwrite_base::{Area, Axis, CellPos, Col, LineMove, LineShift, Lines, Row};

use super::kept_cells::KeptCells;
use super::{
    ActionId, AfterRefusal, Direction, NewStep, NextTry, OthersLines, Outcome, PartPlace, Refusal,
    StepId, StepLimits, StepPart, TakenStep, UndoSteps,
};
use crate::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource, NewFormula};
use crate::cell_block::{BlockSize, CellOffset};
use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use crate::style_runs::StyleRuns;

const APPLIED: Outcome = Outcome::Applied {
    done: None,
    way_back: None,
};

fn part(number: u32) -> StepPart {
    StepPart::Elsewhere {
        action: ActionId(number),
        byte_length: 10,
    }
}

/// Undoing it is `number`, and redoing it is `number + 1`.
fn step(number: u32) -> NewStep {
    NewStep {
        name: Rc::from("Typing"),
        undo: vec![part(number)],
        redo: vec![part(number + 1)],
        moves_cells: false,
    }
}

fn numbers(parts: &[StepPart]) -> Vec<u32> {
    let numbers = parts.iter().map(|one| match one {
        StepPart::Elsewhere { action, .. } => action.0,
        StepPart::Cells(_) => u32::MAX,
    });
    numbers.collect()
}

/// `None` when there is nothing to take, or only a step that is given up.
fn take(steps: &mut UndoSteps, direction: Direction) -> Option<Vec<u32>> {
    match steps.take(direction)? {
        TakenStep::Parts { parts, .. } => Some(numbers(parts)),
        TakenStep::GivenUp { .. } => None,
    }
}

fn apply(steps: &mut UndoSteps, direction: Direction) -> Option<Vec<u32>> {
    let taken = take(steps, direction);
    steps.finish(APPLIED);
    taken
}

fn dropped(steps: &mut UndoSteps) -> Vec<u32> {
    let mut dropped: Vec<_> = steps.take_dropped().iter().map(|id| id.0).collect();
    dropped.sort_unstable();
    dropped
}

fn refused(reason: &str, next_try: NextTry) -> Refusal {
    Refusal {
        reason: reason.to_owned(),
        next_try,
    }
}

fn with_steps(first_numbers: &[u32]) -> UndoSteps {
    let mut steps = UndoSteps::new(StepLimits::default());
    for &number in first_numbers {
        steps.push(step(number), None);
    }
    steps
}

#[test]
fn a_new_edit_ends_what_can_be_redone() {
    let mut steps = with_steps(&[10, 20]);

    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![20]));
    assert_eq!(apply(&mut steps, Direction::Redo), Some(vec![21]));
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![20]));

    steps.push(step(30), None);

    assert_eq!(apply(&mut steps, Direction::Redo), None);
    assert_eq!(dropped(&mut steps), [20, 21]);
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![30]));
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![10]));
}

#[test]
fn an_edit_joins_only_the_step_right_before_it() {
    let mut steps = with_steps(&[10]);
    let open = steps.open_step();

    steps.push(step(20), open);
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![20, 10]));
    assert_eq!(apply(&mut steps, Direction::Redo), Some(vec![11, 21]));

    // The undo ended it.
    steps.push(step(30), open);
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![30]));

    steps.push(step(40), None);
    let before_others_wrote = steps.open_step();
    steps.close_step();
    steps.push(step(50), before_others_wrote);
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![50]));
}

#[test]
fn an_edit_that_changes_nothing_leaves_the_redo() {
    let mut steps = with_steps(&[10]);
    apply(&mut steps, Direction::Undo);

    steps.push(
        NewStep {
            undo: Vec::new(),
            ..step(20)
        },
        None,
    );

    assert_eq!(dropped(&mut steps), [21]);
    assert_eq!(apply(&mut steps, Direction::Redo), Some(vec![11]));
}

#[test]
fn the_oldest_steps_go_but_never_the_newest() {
    let mut steps = UndoSteps::new(StepLimits {
        steps_max: 2,
        bytes_max: 50,
    });
    for number in [10, 20, 30] {
        steps.push(step(number), None);
    }
    assert_eq!(dropped(&mut steps), [10, 11]);

    let mut large = step(40);
    large.undo = (40..50).map(part).collect();
    steps.push(large, None);

    assert_eq!(dropped(&mut steps), [20, 21, 30, 31]);
    assert_eq!(
        apply(&mut steps, Direction::Undo).map(|parts| parts.len()),
        Some(10)
    );
}

#[test]
fn a_step_refused_twice_for_one_reason_is_given_up() {
    let mut steps = with_steps(&[10, 20]);
    let no_room = refused("no room", NextTry::MayWork);
    let locked = refused("locked", NextTry::MayWork);

    for refusal in [&no_room, &locked, &no_room] {
        assert_eq!(take(&mut steps, Direction::Undo), Some(vec![20]));
        assert_eq!(steps.after_refusal(refusal), AfterRefusal::Kept);
        steps.finish(Outcome::Refused(refusal.clone()));
    }

    assert_eq!(take(&mut steps, Direction::Undo), Some(vec![20]));
    let given_up = AfterRefusal::GivenUp {
        with_steps_before: false,
    };
    assert_eq!(steps.after_refusal(&no_room), given_up);
    steps.finish(Outcome::Refused(no_room));

    assert_eq!(dropped(&mut steps), [20, 21]);
    assert_eq!(apply(&mut steps, Direction::Redo), None);
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![10]));
}

#[test]
fn a_step_waits_for_rows_that_must_load_however_often_it_is_refused() {
    let mut steps = with_steps(&[10]);

    for _ in 0..3 {
        assert_eq!(take(&mut steps, Direction::Undo), Some(vec![10]));
        steps.finish(Outcome::Refused(refused("not loaded", NextTry::CanWork)));
    }

    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![10]));
}

#[test]
fn a_refusal_counts_until_the_step_is_undone() {
    let mut steps = with_steps(&[10]);
    let locked = refused("locked", NextTry::MayWork);

    take(&mut steps, Direction::Undo);
    steps.finish(Outcome::Refused(locked.clone()));
    apply(&mut steps, Direction::Undo);
    apply(&mut steps, Direction::Redo);

    take(&mut steps, Direction::Undo);
    assert_eq!(steps.after_refusal(&locked), AfterRefusal::Kept);
}

#[test]
fn a_step_that_moved_cells_takes_the_ones_before_it_along() {
    let mut steps = with_steps(&[10]);
    steps.push(
        NewStep {
            moves_cells: true,
            ..step(20)
        },
        None,
    );

    take(&mut steps, Direction::Undo);
    steps.finish(Outcome::Refused(refused("too large", NextTry::NeverWorks)));

    assert_eq!(dropped(&mut steps), [10, 11, 20, 21]);
    assert_eq!(steps.next(Direction::Undo), None);
}

#[test]
fn a_refused_redo_stays() {
    let mut steps = with_steps(&[10]);
    apply(&mut steps, Direction::Undo);

    for _ in 0..3 {
        assert_eq!(take(&mut steps, Direction::Redo), Some(vec![11]));
        steps.finish(Outcome::Refused(refused("too large", NextTry::NeverWorks)));
    }

    assert_eq!(apply(&mut steps, Direction::Redo), Some(vec![11]));
}

#[test]
fn a_step_that_others_moved_apart_says_so_once() {
    let mut steps = with_steps(&[10, 20, 30]);
    apply(&mut steps, Direction::Undo);
    let newest = steps.next(Direction::Undo).unwrap();

    steps.give_up_from(newest);

    assert_eq!(dropped(&mut steps), [10, 11, 20, 21]);
    assert!(matches!(
        steps.take(Direction::Undo),
        Some(TakenStep::GivenUp { .. })
    ));
    assert!(steps.take(Direction::Undo).is_none());
    assert_eq!(apply(&mut steps, Direction::Redo), Some(vec![31]));
}

#[test]
fn what_others_wrote_replaces_the_way_back() {
    let mut steps = with_steps(&[10]);

    take(&mut steps, Direction::Undo);
    steps.finish(Outcome::Applied {
        done: Some(vec![part(12)]),
        way_back: Some(vec![part(13)]),
    });
    assert_eq!(dropped(&mut steps), [10, 11]);
    assert_eq!(apply(&mut steps, Direction::Redo), Some(vec![13]));
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![12]));

    // Nothing of it is left to do, so nothing leads back either.
    take(&mut steps, Direction::Redo);
    steps.finish(Outcome::Applied {
        done: Some(Vec::new()),
        way_back: None,
    });
    assert_eq!(apply(&mut steps, Direction::Undo), Some(Vec::new()));
}

#[test]
fn an_action_that_goes_on_with_less_is_not_dropped() {
    let mut steps = with_steps(&[]);
    steps.push(
        NewStep {
            undo: vec![part(10), part(12)],
            ..step(10)
        },
        None,
    );

    take(&mut steps, Direction::Undo);
    steps.finish(Outcome::Applied {
        done: Some(vec![part(12)]),
        way_back: None,
    });

    assert_eq!(dropped(&mut steps), [10]);
    steps.clear();
    assert_eq!(dropped(&mut steps), [11, 12]);
}

#[test]
fn a_taken_step_counts_as_undone_already() {
    let mut steps = with_steps(&[10]);

    take(&mut steps, Direction::Undo);
    assert_eq!(steps.next(Direction::Undo), None);
    assert!(steps.next(Direction::Redo).is_some());
    assert!(steps.take(Direction::Redo).is_none());

    steps.finish(Outcome::Failed);
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![10]));
}

fn rows_of(steps: &UndoSteps, id: StepId, direction: Direction) -> Vec<(u32, u32)> {
    let parts = [direction, direction.reversed()]
        .into_iter()
        .flat_map(|list| {
            let listed = steps.from_newest(list).filter(|step| step.id == id);
            listed.flat_map(move |step| {
                if list == direction {
                    step.next
                } else {
                    step.back
                }
            })
        });
    let kept = parts.filter_map(|one| match one {
        StepPart::Cells(cells) => Some(cells.pieces()),
        StepPart::Elsewhere { .. } => None,
    });
    kept.flatten()
        .map(|piece| {
            let rows = piece.area.lines(Axis::Row);
            (rows.first(), rows.last())
        })
        .collect()
}

fn rows(first: u32, last: u32) -> Area {
    let at = |row| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(0).unwrap(),
    };
    Area::new(at(first), at(last))
}

fn blank_cells(sheet: &SheetId, first: u32, last: u32) -> StepPart {
    let size = BlockSize::new(last - first + 1, 1).unwrap();
    let block = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let cells = KeptCells::of_range(sheet.clone(), rows(first, last), block.finish());
    StepPart::Cells(cells.unwrap())
}

fn deleted_rows(sheet: &SheetId, first: u32, count: u32) -> OthersLines {
    OthersLines {
        sheet: sheet.clone(),
        sheet_name: Rc::from("Data"),
        edits: vec![LineShift::Remove(
            Lines::new(Axis::Row, first, count).unwrap(),
        )],
    }
}

#[test]
fn a_step_whose_cells_others_deleted_stays_and_does_nothing() {
    let sheet = SheetId::new("data").unwrap();
    let mut steps = with_steps(&[10]);
    steps.push(
        NewStep {
            undo: vec![blank_cells(&sheet, 5, 6)],
            ..step(20)
        },
        None,
    );
    let id = steps.next(Direction::Undo).unwrap();
    let place = PartPlace {
        step: id,
        direction: Direction::Undo,
        index: 0,
    };

    steps.follow_lines(place, &deleted_rows(&sheet, 0, 3));
    steps.remove_emptied(id, &[]);
    assert_eq!(rows_of(&steps, id, Direction::Undo), [(2, 3)]);

    steps.follow_lines(place, &deleted_rows(&sheet, 2, 4));
    steps.remove_emptied(id, &[]);

    // Its redo goes too: without an undo it would do something else.
    assert_eq!(dropped(&mut steps), [21]);
    assert_eq!(apply(&mut steps, Direction::Undo), Some(Vec::new()));
    assert_eq!(apply(&mut steps, Direction::Undo), Some(vec![10]));
}

#[test]
fn cells_that_others_wrote_move_with_their_rows_until_the_way_back_is_new() {
    let sheet = SheetId::new("data").unwrap();
    let mut steps = with_steps(&[10]);
    let id = steps.next(Direction::Undo).unwrap();
    let area = SheetArea {
        sheet_id: sheet.clone(),
        area: rows(5, 8),
    };

    steps.others_wrote(id, [area.clone(), area]);
    steps.others_edited();
    steps.move_others_cells(id, &deleted_rows(&sheet, 6, 2));

    let Some(TakenStep::Parts {
        others_cells,
        is_others_after,
        ..
    }) = steps.take(Direction::Undo)
    else {
        panic!("the step can be undone");
    };
    assert_eq!(
        others_cells[&sheet],
        FxHashSet::from_iter([rows(5, 5), rows(6, 6)])
    );
    assert!(is_others_after);

    steps.finish(Outcome::Applied {
        done: None,
        way_back: Some(vec![part(12)]),
    });
    let Some(TakenStep::Parts {
        others_cells,
        is_others_after,
        ..
    }) = steps.take(Direction::Redo)
    else {
        panic!("the step can be redone");
    };
    assert!(others_cells.is_empty());
    assert!(!is_others_after);
}

#[test]
fn steps_that_move_to_another_engine_are_the_same_there() {
    let (sheet, other) = (
        SheetId::new("data").unwrap(),
        SheetId::new("other").unwrap(),
    );
    let mut steps = with_steps(&[10, 20]);
    steps.push(
        NewStep {
            undo: vec![blank_cells(&sheet, 5, 9), part(30)],
            moves_cells: true,
            ..step(30)
        },
        None,
    );
    apply(&mut steps, Direction::Undo);
    let styled = StyleRuns::new(rows(0, 3), [Some(1), Some(1), None, Some(2)]).unwrap();
    let mut coloured = KeptCells::of_styles(sheet.clone(), styled);
    for edit in [
        LineShift::Insert(Lines::new(Axis::Row, 1, 2).unwrap()),
        LineShift::Move(LineMove::new(Lines::new(Axis::Row, 0, 1).unwrap(), 4).unwrap()),
    ] {
        coloured.follow_lines(&sheet, &Rc::from("Data"), edit);
    }
    steps.push(
        NewStep {
            undo: vec![StepPart::Cells(coloured), formula_cells(&sheet, &other)],
            ..step(40)
        },
        None,
    );
    let newest = steps.next(Direction::Undo).unwrap();
    steps.others_wrote(
        newest,
        [SheetArea {
            sheet_id: other,
            area: rows(1, 2),
        }],
    );
    steps.others_edited();
    take(&mut steps, Direction::Undo);
    steps.finish(Outcome::Refused(refused("locked", NextTry::MayWork)));
    let older = steps.from_newest(Direction::Undo).nth(1).unwrap().id;
    steps.give_up_from(older);

    let bytes = steps.to_bytes();
    let moved = UndoSteps::from_bytes(&bytes, StepLimits::default()).unwrap();

    assert_eq!(format!("{moved:?}"), format!("{steps:?}"));
    for length in 0..bytes.len() {
        assert!(UndoSteps::from_bytes(&bytes[..length], StepLimits::default()).is_none());
    }
}

#[test]
fn a_step_being_applied_can_be_finished_in_another_engine() {
    for direction in [Direction::Undo, Direction::Redo] {
        let mut steps = with_steps(&[10, 20]);
        if direction == Direction::Redo {
            apply(&mut steps, Direction::Undo);
        }
        take(&mut steps, direction);

        let moved = UndoSteps::from_bytes(&steps.to_bytes(), StepLimits::default());

        assert_eq!(format!("{:?}", moved.unwrap()), format!("{steps:?}"));
    }
}

/// A formula that has followed other people's edits.
fn formula_cells(sheet: &SheetId, other: &SheetId) -> StepPart {
    let mut block =
        CellBlockBuilder::new(BlockSize::new(1, 1).unwrap(), BlockParts::Content).unwrap();
    let text = block.add_text("=Other!A1").unwrap();
    let formula = block.add_formula(NewFormula {
        text,
        held_spill: None,
        saved: None,
    });
    let source = CellSource::Formula(formula.unwrap());
    block
        .set_content(CellOffset { row: 0, column: 0 }, source)
        .unwrap();

    let place = rows(3, 3).first();
    let cells = KeptCells::of_single_cells(sheet.clone(), &[place], block.finish());
    let mut kept = cells.unwrap();
    let (old_name, new_name) = (Rc::from("Other"), Rc::from("Sales"));
    let remove = LineShift::Remove(Lines::new(Axis::Row, 0, 1).unwrap());
    kept.follow_lines(other, &old_name, remove);
    kept.follow_new_name(&old_name, &new_name);
    StepPart::Cells(kept)
}

/// The edits of each step, and how many of the steps are done now.
struct Model {
    steps: Vec<Vec<u32>>,
    done_count: usize,
}

impl Model {
    /// The parts that must come out. `None` when there is nothing to take.
    fn expected(&self, direction: Direction) -> Option<Vec<u32>> {
        match direction {
            Direction::Undo => {
                let edits = &self.steps[self.done_count.checked_sub(1)?];
                Some(edits.iter().rev().map(|edit| edit * 2).collect())
            }
            Direction::Redo => {
                let edits = self.steps.get(self.done_count)?;
                Some(edits.iter().map(|edit| edit * 2 + 1).collect())
            }
        }
    }
}

#[test]
fn random_edits_undos_and_redos_give_the_right_parts() {
    let mut random = 0x9E37_79B9_u32;
    let mut next = |below: u32| {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random % below
    };

    for _ in 0..400 {
        let mut steps = UndoSteps::new(StepLimits::default());
        let mut model = Model {
            steps: Vec::new(),
            done_count: 0,
        };
        let mut newest = 0;
        let mut held = BTreeSet::new();

        for _ in 0..60 {
            let direction = match next(4) {
                0 | 1 => {
                    newest += 1;
                    held.extend([newest * 2, newest * 2 + 1]);
                    push_edit(&mut steps, &mut model, newest, next(3) == 0);
                    continue;
                }
                2 => Direction::Undo,
                _ => Direction::Redo,
            };

            let taken = take(&mut steps, direction);
            assert_eq!(taken, model.expected(direction));

            let has_failed = next(5) == 0;
            steps.finish(if has_failed { Outcome::Failed } else { APPLIED });
            if taken.is_none() || has_failed {
                continue;
            }
            match direction {
                Direction::Undo => model.done_count -= 1,
                Direction::Redo => model.done_count += 1,
            }
        }

        // Every action is given back once, and none is lost.
        steps.clear();
        let given_back = dropped(&mut steps);
        assert_eq!(given_back, held.into_iter().collect::<Vec<_>>());
    }
}

fn push_edit(steps: &mut UndoSteps, model: &mut Model, edit: u32, joins: bool) {
    let open: Option<StepId> = if joins { steps.open_step() } else { None };
    steps.push(step(edit * 2), open);

    if open.is_some() {
        model.steps[model.done_count - 1].push(edit);
        return;
    }
    model.steps.truncate(model.done_count);
    model.steps.push(vec![edit]);
    model.done_count += 1;
}
