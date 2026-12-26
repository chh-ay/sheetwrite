use sheetwrite_base::number_conversion::usize_from_u32;

use super::*;

const fn run(first: u32, count: u32, earlier_first: Option<u32>) -> KeptLines {
    KeptLines {
        first,
        count,
        earlier_first,
    }
}

/// Each line by its number in the later version, `None` for an empty new one.
fn after(edits: &[LineShift], later_count: u32) -> Vec<Option<u32>> {
    let mut lines: Vec<_> = (0..later_count).map(Some).collect();
    for edit in edits {
        match edit {
            LineShift::Insert(new) => {
                let first = usize_from_u32(new.first());
                let empty = (0..new.count()).map(|_| None);
                lines.splice(first..first, empty);
            }
            LineShift::Remove(gone) => {
                lines.drain(usize_from_u32(gone.first())..=usize_from_u32(gone.last()));
            }
            LineShift::Move(_) => panic!("lines are not moved back"),
        }
    }
    lines
}

fn rows_back(kept: &[KeptLines], later_count: u32, earlier_count: u32) -> Vec<LineShift> {
    KeptLines::way_back(kept, Axis::Row, later_count, earlier_count).unwrap()
}

#[test]
fn kept_lines_stand_where_they_were() {
    // Row 1 is new, and two rows went from between the others.
    let kept = [run(0, 1, None), run(1, 2, Some(0)), run(3, 2, Some(4))];

    let lines = after(&rows_back(&kept, 5, 6), 5);

    assert_eq!(lines, [Some(1), Some(2), None, None, Some(3), Some(4)]);
}

#[test]
fn lines_that_others_replaced_stay_in_their_place() {
    let kept = [run(0, 1, Some(0)), run(1, 2, None), run(3, 1, Some(3))];

    assert_eq!(rows_back(&kept, 4, 4), []);
}

/// The last row was moved to the top: the others stay.
#[test]
fn one_moved_row_leaves_the_others_alone() {
    let kept = [run(0, 1, Some(4)), run(1, 4, Some(0))];

    let lines = after(&rows_back(&kept, 5, 5), 5);

    assert_eq!(lines, [Some(1), Some(2), Some(3), Some(4)]);
}

fn line_count(runs: &[Run]) -> u32 {
    runs.iter().map(|run| run.count).sum()
}

fn follow_each_other(runs: &[Run]) -> bool {
    runs.windows(2).all(|pair| {
        let [one, next] = pair else { return true };
        one.first + one.count <= next.first && one.earlier_first + one.count <= next.earlier_first
    })
}

/// Compared with every choice there is, for each order of five blocks of rows.
#[test]
fn the_most_lines_stay() {
    let counts = [1, 4, 2, 1, 3];
    let starts = [0, 1, 5, 7, 8];
    let mut order_count = 0;
    for code in 0..5_usize.pow(5) {
        let order = [1, 5, 25, 125, 625].map(|unit| code.div_euclid(unit) % 5);
        if (0..5).any(|block| !order.contains(&block)) {
            continue;
        }
        order_count += 1;
        let mut first = 0;
        let kept = order.map(|block| {
            let moved = run(first, counts[block], Some(starts[block]));
            first += counts[block];
            moved
        });

        let chosen = in_both_orders(&kept, 11, 11);

        let all = kept.map(|one| Run {
            first: one.first,
            earlier_first: one.earlier_first.unwrap(),
            count: one.count,
        });
        let choices = (0..32_u32).map(|choice| -> Vec<Run> {
            let taken = (0..5).filter(|block| choice >> block & 1 == 1);
            taken.map(|block| all[block]).collect()
        });
        let possible = choices.filter(|runs| follow_each_other(runs));
        let most = possible.map(|runs| line_count(&runs)).max().unwrap();
        assert!(follow_each_other(&chosen), "{order:?}: {chosen:?}");
        assert_eq!(line_count(&chosen), most, "{order:?}: {chosen:?}");
    }
    assert_eq!(order_count, 120);
}

/// Every row is a run of its own then. A search that asks every pair would not end here.
#[test]
fn a_sorted_sheet_is_chosen_from_quickly() {
    let row_count = 100_000;
    let sorted: Vec<_> = (0..row_count)
        .map(|row| run(row, 1, Some((row * 7_919) % row_count)))
        .collect();

    let chosen = in_both_orders(&sorted, row_count, row_count);
    assert!(follow_each_other(&chosen));

    let lines = after(&rows_back(&sorted, row_count, row_count), row_count);
    check_kept_lines(&chosen, &lines);
}

fn check_kept_lines(chosen: &[Run], lines: &[Option<u32>]) {
    for run in chosen {
        for offset in 0..run.count {
            let place = usize_from_u32(run.earlier_first + offset);
            assert_eq!(lines.get(place), Some(&Some(run.first + offset)), "{run:?}");
        }
    }
}

/// Runs that lie outside, overlap or go backwards, too.
#[test]
fn with_any_hint_the_chosen_lines_stand_where_they_were() {
    let numbers = [0, 1, 3, u32::MAX];
    let mut runs = Vec::new();
    for first in numbers {
        for count in numbers {
            runs.push(run(first, count, None));
            runs.extend(numbers.map(|earlier| run(first, count, Some(earlier))));
        }
    }

    for &one in &runs {
        for &next in &runs {
            for (later_count, earlier_count) in [(4, 4), (4, 1), (1, 4), (0, 3), (3, 0)] {
                let edits = rows_back(&[one, next], later_count, earlier_count);

                let lines = after(&edits, later_count);
                let chosen = in_both_orders(&[one, next], later_count, earlier_count);
                check_kept_lines(&chosen, &lines);
                assert!(!chosen.is_empty() || edits.is_empty(), "{one:?}, {next:?}");
            }
        }
    }
}
