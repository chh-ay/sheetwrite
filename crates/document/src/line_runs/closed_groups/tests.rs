use sheetwrite_base::{Axis, LineMove, LineShift, Lines};

use super::{LineRuns, SummaryPlace};
use crate::line_settings::{GroupDepth, RowPatch, RowSettings};

const PLACES: [SummaryPlace; 2] = [SummaryPlace::After, SummaryPlace::Before];

fn rows(first: u32, last: u32) -> Lines {
    Lines::between(Axis::Row, first, last).unwrap()
}

fn row(depth: u8, is_hidden: bool) -> RowSettings {
    RowSettings {
        is_hidden,
        group_depth: GroupDepth::new(depth),
        ..RowSettings::default()
    }
}

fn hide(first: u32, last: u32, is_hidden: bool) -> LineRuns<RowPatch> {
    let patch = RowPatch {
        is_hidden: Some(is_hidden),
        ..RowPatch::default()
    };
    LineRuns::alike([rows(first, last)], patch)
}

/// Rows 2 to 9 are a group, and in it rows 4 and 5 are another.
fn nested() -> LineRuns<RowSettings> {
    LineRuns::new([
        (rows(2, 3), row(1, false)),
        (rows(4, 5), row(2, false)),
        (rows(6, 9), row(1, false)),
    ])
    .unwrap()
}

fn marks(runs: &LineRuns<RowSettings>) -> Vec<u32> {
    let marked = runs.iter().filter(|(_, own)| own.has_collapsed_group);
    marked
        .flat_map(|(lines, _)| lines.first()..=lines.last())
        .collect()
}

#[test]
fn a_group_is_closed_when_all_its_rows_are_hidden() {
    for (place, inner, outer) in [(PLACES[0], 6, 10), (PLACES[1], 3, 1)] {
        let mut runs = nested();
        let undo = runs.change_with_groups(&hide(4, 4, true), place);
        assert_eq!(marks(&runs), [], "one row is still there");
        runs.change_with_groups(&hide(5, 5, true), place);
        assert_eq!(marks(&runs), [inner]);

        // The larger group closes, and knows what was closed in it when it opens.
        runs.change_with_groups(&hide(2, 9, true), place);
        let mut both = [inner, outer];
        both.sort_unstable();
        assert_eq!(marks(&runs), both);
        for shown in [rows(2, 3), rows(6, 9)] {
            runs.change_with_groups(&hide(shown.first(), shown.last(), false), place);
        }
        assert_eq!(marks(&runs), [inner]);

        runs.change_with_groups(&hide(5, 5, false), place);
        assert_eq!(marks(&runs), []);
        runs.change_with_groups(&undo, place);
        assert_eq!(runs, nested());

        // An inner group that was open isn't closed by the larger one.
        runs.change_with_groups(&hide(2, 9, true), place);
        assert_eq!(marks(&runs), [outer]);
    }
}

#[test]
fn a_group_without_its_rows_has_no_mark() {
    let mut runs = nested();
    runs.change_with_groups(&hide(4, 5, true), SummaryPlace::After);
    let ungrouped = RowPatch {
        group_depth: Some(GroupDepth::new(1)),
        ..RowPatch::default()
    };
    runs.change_with_groups(
        &LineRuns::alike([rows(4, 5)], ungrouped),
        SummaryPlace::After,
    );

    assert_eq!(marks(&runs), []);
    assert!(runs.get(4).unwrap().is_hidden, "as in Excel");
}

#[test]
fn the_mark_follows_when_rows_beside_a_closed_group_go_or_come() {
    let mut closed = nested();
    closed.change_with_groups(&hide(2, 9, true), SummaryPlace::After);
    assert_eq!(marks(&closed), [10]);

    let one = |at| rows(at, at);
    let away = LineMove::new(one(10), 14).unwrap();
    for (shift, expected) in [
        (LineShift::Remove(one(10)), vec![10]),
        (LineShift::Remove(one(9)), vec![9]),
        (LineShift::Remove(rows(2, 9)), vec![]),
        (LineShift::Insert(one(0)), vec![11]),
        (LineShift::Move(away), vec![10]),
    ] {
        let mut runs = closed.clone();
        let undo = runs.shift_with_groups(shift, SummaryPlace::After);
        assert_eq!(marks(&runs), expected, "{shift:?}");

        runs.shift_with_groups(shift.reversed(), SummaryPlace::After);
        runs.change_with_groups(&undo, SummaryPlace::After);
        assert_eq!(runs, closed, "{shift:?}");
    }
}

struct Random(u32);

impl Random {
    fn below(&mut self, count: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (self.0 >> 16) % count
    }

    fn rows(&mut self) -> Lines {
        let first = self.below(16);
        rows(first, first + self.below(5))
    }

    fn patch(&mut self) -> LineRuns<RowPatch> {
        let mut patch = RowPatch::default();
        if self.below(3) > 0 {
            patch.is_hidden = Some(self.below(3) > 0);
        } else {
            let depth = u8::try_from(self.below(4)).unwrap();
            patch.group_depth = Some(GroupDepth::new(depth));
        }

        LineRuns::alike([self.rows()], patch)
    }

    fn shift(&mut self) -> LineShift {
        let lines = self.rows();
        match self.below(3) {
            0 => LineShift::Insert(lines),
            1 => LineShift::Remove(lines),
            _ => LineShift::Move(LineMove::new(lines, self.below(16)).unwrap()),
        }
    }
}

/// Row by row. `None` where the mark may be either.
fn slow_rule(runs: &LineRuns<RowSettings>, line: u32, place: SummaryPlace) -> Option<bool> {
    let own = |at: u32| runs.get(at).cloned().unwrap_or_default();
    let depth = |at: u32| own(at).group_depth.map_or(0, GroupDepth::get);
    let outwards: Vec<u32> = match place {
        SummaryPlace::After => (0..line).rev().collect(),
        SummaryPlace::Before => (line + 1..80).collect(),
    };
    let group: Vec<u32> = outwards
        .into_iter()
        .take_while(|&at| depth(at) > depth(line))
        .collect();

    let is_closed = !group.is_empty() && group.iter().all(|&at| own(at).is_hidden);
    (!is_closed || !own(line).is_hidden).then_some(is_closed)
}

#[test]
fn random_changes_and_moves_keep_the_rule_and_undo_restores_every_mark() {
    let mut random = Random(5);
    let mut mark_count = 0;
    for story in 0..400 {
        let place = PLACES[usize::from(story % 2 == 0)];
        let mut runs = LineRuns::<RowSettings>::default();
        for _ in 0..14 {
            let before = runs.clone();
            let mut undone;
            if random.below(3) > 0 {
                let undo = runs.change_with_groups(&random.patch(), place);
                undone = runs.clone();
                undone.change_with_groups(&undo, place);
            } else {
                let shift = random.shift();
                let undo = runs.shift_with_groups(shift, place);
                undone = runs.clone();
                undone.shift_with_groups(shift.reversed(), place);
                undone.change_with_groups(&undo, place);
            }

            assert_eq!(undone, before);
            for line in 0..60 {
                let is_set = runs.get(line).is_some_and(|own| own.has_collapsed_group);
                let expected = slow_rule(&runs, line, place).unwrap_or(is_set);
                assert_eq!(is_set, expected, "row {line} of {runs:?}");
                mark_count += u32::from(is_set);
            }
        }
    }

    assert!(mark_count > 200, "{mark_count}");
}
