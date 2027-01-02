use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, LineMove, LineShift, Lines};

use super::{LineRuns, LineSettings, LineValue};
use crate::line_settings::{
    ColumnSettings, GroupDepth, HeightInPoints, HeightSource, RowHeight, RowPatch, RowSettings,
    WidthInDigits,
};
use crate::record::{from_json, to_json};

const LAST_COLUMN: u32 = Axis::Column.length() - 1;

fn rows(first: u32, last: u32) -> Lines {
    Lines::between(Axis::Row, first, last).unwrap()
}

fn columns(first: u32, last: u32) -> Lines {
    Lines::between(Axis::Column, first, last).unwrap()
}

fn tall() -> RowSettings {
    RowSettings {
        height: Some(RowHeight {
            points: HeightInPoints::new(40.05).unwrap(),
            source: HeightSource::Set,
        }),
        ..RowSettings::default()
    }
}

fn hidden() -> RowSettings {
    RowSettings {
        is_hidden: true,
        ..RowSettings::default()
    }
}

fn grouped() -> RowSettings {
    RowSettings {
        group_depth: GroupDepth::new(1),
        ..RowSettings::default()
    }
}

/// One patch for all of `lines`.
fn patch<P: LineValue>(lines: Lines, patch: P) -> LineRuns<P> {
    LineRuns::new([(lines, patch)]).unwrap()
}

fn wide(width: f64) -> ColumnSettings {
    ColumnSettings {
        width: WidthInDigits::new(width),
        ..ColumnSettings::default()
    }
}

/// Row 4 is tall, row 5 hidden and rows 7 to 9 are a group, as in Excel's
/// recorded cases. Tests write rows as Excel numbers them.
fn recorded_rows() -> LineRuns<RowSettings> {
    let runs = [
        (rows(3, 3), tall()),
        (rows(4, 4), hidden()),
        (rows(6, 8), grouped()),
    ];
    LineRuns::new(runs).unwrap()
}

fn shown(runs: &LineRuns<RowSettings>) -> String {
    let show = |(lines, settings): (Lines, &RowSettings)| {
        let all_words = [
            settings.height.as_ref().map(|_| "tall"),
            settings.is_hidden.then_some("hidden"),
            settings.group_depth.map(|_| "grouped"),
        ];
        let words: Vec<&str> = all_words.into_iter().flatten().collect();
        format!(
            "{}-{} {}",
            lines.first() + 1,
            lines.last() + 1,
            words.join("+")
        )
    };

    runs.iter().map(show).collect::<Vec<_>>().join(", ")
}

/// Recorded in Excel 16.0 build 20625.
#[test]
fn rows_keep_their_settings_as_in_excel() {
    let insert =
        |first: u32, count| LineShift::Insert(Lines::new(Axis::Row, first - 1, count).unwrap());
    let remove = |first: u32, last: u32| LineShift::Remove(rows(first - 1, last - 1));
    let put_before = |first: u32, last: u32, before: u32| {
        let from = rows(first - 1, last - 1);
        let to = if before > last {
            before - 1 - from.count()
        } else {
            before - 1
        };
        LineShift::Move(LineMove::new(from, to).unwrap())
    };

    for (shift, expected) in [
        (insert(5, 1), "4-5 tall, 6-6 hidden, 8-10 grouped"),
        (insert(4, 1), "5-5 tall, 6-6 hidden, 8-10 grouped"),
        (insert(6, 1), "4-4 tall, 5-5 hidden, 8-10 grouped"),
        (insert(5, 2), "4-6 tall, 7-7 hidden, 9-11 grouped"),
        (insert(8, 1), "4-4 tall, 5-5 hidden, 7-10 grouped"),
        (insert(7, 1), "4-4 tall, 5-5 hidden, 8-10 grouped"),
        (insert(10, 1), "4-4 tall, 5-5 hidden, 7-10 grouped"),
        (insert(1, 1), "5-5 tall, 6-6 hidden, 8-10 grouped"),
        (remove(4, 4), "4-4 hidden, 6-8 grouped"),
        (remove(5, 7), "4-4 tall, 5-6 grouped"),
        (put_before(4, 4, 12), "4-4 hidden, 6-8 grouped, 11-11 tall"),
        (put_before(4, 6, 12), "4-6 grouped, 9-9 tall, 10-10 hidden"),
        (
            put_before(8, 8, 13),
            "4-4 tall, 5-5 hidden, 7-8 grouped, 12-12 grouped",
        ),
        (
            put_before(2, 2, 9),
            "3-3 tall, 4-4 hidden, 6-7 grouped, 9-9 grouped",
        ),
    ] {
        let mut runs = recorded_rows();
        let first_inserted = match shift {
            LineShift::Insert(lines) => lines.first(),
            LineShift::Remove(_) | LineShift::Move(_) => 0,
        };
        runs.shift(shift);

        if let (LineShift::Insert(lines), Some(before)) = (shift, first_inserted.checked_sub(1)) {
            runs.change(&runs.like_line(before, lines));
        }

        assert_eq!(shown(&runs), expected, "{shift:?}");
    }
}

#[test]
fn a_line_inserted_after_a_hidden_one_has_its_height_and_is_visible() {
    let hidden_and_tall = RowSettings {
        is_hidden: true,
        has_collapsed_group: true,
        ..tall()
    };
    assert_eq!(hidden_and_tall.for_inserted_line(), tall());
}

/// Recorded in Excel 16.0 build 20625, as `rows_keep_their_settings_as_in_excel`.
#[test]
fn columns_that_appear_at_the_end_are_like_the_last_one() {
    let wide_from = |first| LineRuns::new([(columns(first, LAST_COLUMN), wide(12.0))]).unwrap();
    let second = columns(1, 1);

    for (first, after_remove) in [(4, 3), (0, 0), (LAST_COLUMN, LAST_COLUMN - 1)] {
        let before = wide_from(first);
        let mut runs = before.clone();
        let lost = runs.shift(LineShift::Remove(second));
        assert_eq!(runs, wide_from(after_remove));

        runs.shift(LineShift::Insert(second));
        runs.change(&lost);
        assert_eq!(runs, before);
    }

    let mut last_only = wide_from(LAST_COLUMN);
    last_only.shift(LineShift::Insert(second));
    assert_eq!(last_only, LineRuns::default());
}

#[test]
fn a_patch_leaves_the_other_settings_and_lines_alone() {
    let hide = RowPatch {
        is_hidden: Some(true),
        ..RowPatch::default()
    };

    let mut runs = recorded_rows();
    let before = runs.clone();
    let undo = runs.change(&patch(rows(3, 7), hide));
    assert_eq!(
        shown(&runs),
        "4-4 tall+hidden, 5-6 hidden, 7-8 hidden+grouped, 9-9 grouped"
    );

    // Row 5 was hidden before, so the undo leaves it alone.
    let undone_lines: Vec<Lines> = undo.iter().map(|(lines, _)| lines).collect();
    assert_eq!(undone_lines, [rows(3, 3), rows(5, 7)]);

    // Somebody else's new height stays when the hiding is undone.
    let flat = RowPatch {
        height: Some(None),
        ..RowPatch::default()
    };
    runs.change(&patch(rows(3, 3), flat));
    runs.change(&undo);
    assert_eq!(shown(&runs), "5-5 hidden, 7-9 grouped");

    runs.change(&patch(rows(3, 3), tall().to_patch()));
    assert_eq!(runs, before);
}

#[test]
fn a_patch_in_json_has_only_what_it_changes() {
    let patches = LineRuns::new([
        (rows(3, 3), {
            RowPatch {
                height: Some(tall().height),
                ..RowPatch::default()
            }
        }),
        (rows(4, 9), {
            RowPatch {
                height: Some(None),
                is_hidden: Some(false),
                ..RowPatch::default()
            }
        }),
    ])
    .unwrap();

    let json = concat!(
        r#"[{"firstIndex":3,"lastIndex":3,"settings":{"height":{"points":40.05,"source":"set"}}},"#,
        r#"{"firstIndex":4,"lastIndex":9,"settings":{"height":null,"isHidden":false}}]"#,
    );
    assert_eq!(to_json(&patches), json);
    assert_eq!(from_json(json), Ok(patches));
}

#[test]
fn runs_out_of_order_or_off_the_sheet_are_refused() {
    let run = |first, last| {
        format!(r#"{{"firstIndex":{first},"lastIndex":{last},"settings":{{"isHidden":true}}}}"#)
    };
    let read =
        |runs: &[String]| from_json::<LineRuns<RowSettings>>(&format!("[{}]", runs.join(",")));

    let last_row = Axis::Row.length() - 1;
    assert_eq!(
        read(&[run(3, 4), run(5, last_row)]),
        Ok(LineRuns::new([(rows(3, last_row), hidden())]).unwrap())
    );

    for runs in [
        vec![run(5, 4)],
        vec![run(4, 5), run(3, 3)],
        vec![run(3, 4), run(4, 5)],
        vec![run(3, last_row + 1)],
    ] {
        assert!(read(&runs).is_err(), "{runs:?}");
    }
}

#[test]
fn all_columns_with_three_widths_are_three_entries() {
    let width_of = |column: u32| wide(f64::from(10 + 5 * column.div_euclid(6000)));
    let each_column = (0..=LAST_COLUMN).map(|column| (columns(column, column), width_of(column)));
    let runs = LineRuns::new(each_column).unwrap();

    let three = concat!(
        r#"[{"firstIndex":0,"lastIndex":5999,"settings":{"width":10}},"#,
        r#"{"firstIndex":6000,"lastIndex":11999,"settings":{"width":15}},"#,
        r#"{"firstIndex":12000,"lastIndex":16383,"settings":{"width":20}}]"#,
    );
    assert_eq!(to_json(&runs), three);
}

#[test]
fn widths_that_no_column_has_any_more_take_no_memory() {
    let kept = columns(9, 9);
    let mut runs = LineRuns::new([(kept, wide(7.0))]).unwrap();
    for step in 1..=1000 {
        let dragged = wide(f64::from(step) / 8.0);
        let undo = runs.change(&patch(columns(2, 2), dragged.to_patch()));
        assert!(!undo.is_empty(), "{step}");
    }

    assert!(runs.values.listed.count() <= super::SWEEP_AT_LEAST);
    assert_eq!(runs.get(2), Some(&wide(125.0)));
    assert_eq!(runs.get(9), Some(&wide(7.0)));
}

#[test]
fn a_patch_of_two_distant_rows_leaves_those_between_alone() {
    let last = Axis::Row.length() - 1;
    let hide = LineRuns::new([
        (rows(0, 0), hidden().to_patch()),
        (rows(last, last), hidden().to_patch()),
    ]);
    let mut runs = recorded_rows();
    let undo = runs.change(&hide.unwrap());
    assert_eq!(
        shown(&runs),
        "1-1 hidden, 4-4 tall, 5-5 hidden, 7-9 grouped, 1048576-1048576 hidden"
    );

    runs.change(&undo);
    assert_eq!(runs, recorded_rows());
}

/// Another sheet numbers its settings itself.
#[test]
fn cut_rows_keep_their_settings_on_another_sheet() {
    let mut from = recorded_rows();
    let mut to = LineRuns::new([(rows(0, 0), grouped()), (rows(20, 21), hidden())]).unwrap();
    let before = to.clone();

    let cut = from.cut(rows(3, 4));
    let undo = to.paste(&cut, rows(20, 21));
    assert_eq!(shown(&from), "7-9 grouped");
    assert_eq!(shown(&to), "1-1 grouped, 21-21 tall, 22-22 hidden");

    from.paste(&to.cut(rows(20, 21)), rows(3, 4));
    to.change(&undo);
    assert_eq!(from, recorded_rows());
    assert_eq!(to, before);
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from((self.0 >> 33) % u64::from(limit)).unwrap()
    }
}

/// A list with one entry for each column, which is slow and simple.
fn naive_shift(all: &mut Vec<ColumnSettings>, shift: LineShift) {
    let range = |lines: Lines| usize_from_u32(lines.first())..usize_from_u32(lines.last()) + 1;
    let length = all.len();
    match shift {
        LineShift::Insert(lines) => {
            let plain = vec![ColumnSettings::default(); range(lines).len()];
            let at = range(lines).start;
            all.splice(at..at, plain);
            all.truncate(length);
        }
        LineShift::Remove(lines) => {
            all.drain(range(lines));
            let last = all.last().cloned().unwrap_or_default();
            all.resize(length, last);
        }
        LineShift::Move(moved) => {
            let taken: Vec<_> = all.drain(range(moved.from())).collect();
            let to = range(moved.landing()).start;
            all.splice(to..to, taken);
        }
    }
}

fn listed(runs: &LineRuns<ColumnSettings>) -> Vec<ColumnSettings> {
    let mut all = Vec::new();
    for (lines, settings) in runs.iter() {
        all.resize(usize_from_u32(lines.first()), ColumnSettings::default());
        all.resize(usize_from_u32(lines.last()) + 1, settings.clone());
    }

    all.resize(usize_from_u32(LAST_COLUMN) + 1, ColumnSettings::default());
    all
}

impl Random {
    /// Some columns near an end of the sheet.
    fn columns(&mut self) -> Lines {
        let start = [0, LAST_COLUMN - 11][usize_from_u32(self.below(2))];
        let first = start + self.below(12);
        columns(first, (first + self.below(4)).min(LAST_COLUMN))
    }

    fn settings(&mut self) -> ColumnSettings {
        match self.below(3) {
            0 => ColumnSettings::default(),
            kind => wide(f64::from(kind * 10)),
        }
    }

    fn shift(&mut self) -> LineShift {
        let lines = self.columns();
        match self.below(3) {
            0 => LineShift::Insert(lines),
            1 => LineShift::Remove(lines),
            _ => {
                let to = self.columns().first().min(LAST_COLUMN + 1 - lines.count());
                LineShift::Move(LineMove::new(lines, to).unwrap())
            }
        }
    }
}

/// Runs after changes that a naive list goes through too, each undone on the way.
fn changed_columns(random: &mut Random) -> LineRuns<ColumnSettings> {
    let mut runs = LineRuns::default();
    let mut naive = listed(&runs);
    for _ in 0..12 {
        let (lines, settings) = (random.columns(), random.settings());
        let before = runs.clone();
        let undo = runs.change(&patch(lines, settings.to_patch()));

        let changed = usize_from_u32(lines.first())..=usize_from_u32(lines.last());
        naive[changed].fill(settings);
        assert_eq!(listed(&runs), naive);

        let mut undone = runs.clone();
        undone.change(&undo);
        assert_eq!(undone, before);
    }

    runs
}

#[test]
fn moved_runs_are_what_a_list_of_all_columns_is() {
    let mut random = Random(3);
    let mut kept_count = 0;
    for _ in 0..60 {
        let mut runs = changed_columns(&mut random);
        let mut naive = listed(&runs);
        for _ in 0..12 {
            let shift = random.shift();
            let before = runs.clone();
            let lost = runs.shift(shift);
            naive_shift(&mut naive, shift);
            assert_eq!(listed(&runs), naive, "{shift:?}");

            let mut undone = runs.clone();
            undone.shift(shift.reversed());
            undone.change(&lost);
            assert_eq!(undone, before, "{shift:?}");
            kept_count += u32::from(!lost.is_empty());
        }
    }

    assert!(kept_count > 50, "{kept_count}");
}

#[test]
fn a_row_inserted_in_a_group_is_in_it_and_an_undo_restores_the_groups_exactly() {
    let level = |depth| RowSettings {
        group_depth: GroupDepth::new(depth),
        ..RowSettings::default()
    };
    let depths = |runs: &LineRuns<RowSettings>| {
        (0..12)
            .map(|row| {
                let own = runs.get(row).and_then(|its| its.group_depth);
                own.map_or(0, GroupDepth::get)
            })
            .collect::<Vec<_>>()
    };
    let one = |row| Lines::new(Axis::Row, row, 1).unwrap();
    let before = LineRuns::new([
        (rows(2, 3), level(1)),
        (rows(4, 5), level(2)),
        (rows(7, 8), level(1)),
    ])
    .unwrap();

    for (at, expected) in [
        (2, [0, 0, 0, 1, 1, 2, 2, 0, 1, 1, 0, 0]),
        (3, [0, 0, 1, 1, 1, 2, 2, 0, 1, 1, 0, 0]),
        (4, [0, 0, 1, 1, 1, 2, 2, 0, 1, 1, 0, 0]),
        (5, [0, 0, 1, 1, 2, 2, 2, 0, 1, 1, 0, 0]),
        (6, [0, 0, 1, 1, 2, 2, 0, 0, 1, 1, 0, 0]),
    ] {
        let mut runs = before.clone();
        runs.shift(LineShift::Insert(one(at)));
        assert_eq!(depths(&runs), expected, "{at}");
        runs.shift(LineShift::Remove(one(at)));
        assert_eq!(runs, before, "{at}");
    }

    // Without row 7 the two groups touch, and the undo has to part them again.
    for removed in [one(6), one(3), rows(3, 7)] {
        let mut runs = before.clone();
        let lost = runs.shift(LineShift::Remove(removed));
        runs.shift(LineShift::Insert(removed));
        runs.change(&lost);
        assert_eq!(runs, before, "{removed:?}");
    }
}
