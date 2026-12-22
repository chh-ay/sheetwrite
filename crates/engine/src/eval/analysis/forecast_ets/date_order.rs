//! Sorts a timeline as Excel does. Excel's sort is not stable, and where it
//! leaves the points of one date decides the last digits of their sum.

use super::super::sorted_positions;
use crate::convert::{div_floor, usize_from_u32};

#[derive(Clone, Copy, Debug)]
pub(super) struct Point {
    pub(super) time: f64,
    /// NaN for a text or logical value COUNTA counts.
    pub(super) value: f64,
}

const SELECTION_COUNT_MAX: usize = 8;
/// Bounds the orders that would take quadratic time. Shuffled, reversed and
/// nearly sorted timelines of 20 to 200,000 points stay below 1.3.
const VISITS_PER_HALVING: usize = 8;

struct Split {
    earlier_end: usize,
    later_start: usize,
}

pub(super) fn sort_by_date(points: &mut [Point]) {
    if points.is_sorted_by(|earlier, later| earlier.time <= later.time) {
        return;
    }
    let halvings = usize_from_u32(points.len().ilog2());
    let mut visits_left = points.len().saturating_mul(VISITS_PER_HALVING * halvings);
    let mut unsorted = vec![points];
    while let Some(part) = unsorted.pop() {
        if part.len() <= SELECTION_COUNT_MAX {
            sort_by_selection(part);
        } else if let Some(left) = visits_left.checked_sub(part.len()) {
            visits_left = left;
            let split = partition(part);
            let (rest, later) = part.split_at_mut(split.later_start);
            let (earlier, _on_pivot_date) = rest.split_at_mut(split.earlier_end);
            unsorted.push(earlier);
            unsorted.push(later);
        } else {
            sort_stably(part);
        }
    }
}

/// Of several points on the latest date, the first one moves to the end.
fn sort_by_selection(points: &mut [Point]) {
    for end in (1..points.len()).rev() {
        let latest = points
            .iter()
            .take(end + 1)
            .enumerate()
            .reduce(|latest, point| {
                if point.1.time > latest.1.time {
                    point
                } else {
                    latest
                }
            })
            .map_or(end, |(index, _point)| index);
        points.swap(latest, end);
    }
}

/// Points on the pivot's date change sides only from the right, which decides
/// the order they end up in.
fn partition(points: &mut [Point]) -> Split {
    let count = points.len();
    let middle = div_floor(count, 2);
    let last = count - 1;
    let pivot = median_date_to_middle(points, middle, last);
    let mut left = 0;
    let mut right = last;
    loop {
        left = points
            .iter()
            .skip(left + 1)
            .position(|point| point.time > pivot)
            .map_or(count, |offset| left + 1 + offset);
        // The first point is never later than the pivot, so one is found.
        right = points
            .iter()
            .take(right)
            .rposition(|point| point.time <= pivot)
            .unwrap_or(0);
        if left > right {
            break;
        }
        points.swap(left, right);
    }
    let earlier_end = points
        .iter()
        .take(right + 1)
        .rposition(|point| point.time < pivot)
        .map_or(0, |index| index + 1);
    Split {
        earlier_end,
        later_start: left,
    }
}

fn median_date_to_middle(points: &mut [Point], middle: usize, last: usize) -> f64 {
    for (left, right) in [(0, middle), (0, last), (middle, last)] {
        if points[left].time > points[right].time {
            points.swap(left, right);
        }
    }
    points[middle].time
}

fn sort_stably(points: &mut [Point]) {
    let order = sorted_positions(points.len(), &mut |left, right| {
        points[left].time.total_cmp(&points[right].time)
    });
    let sorted: Vec<Point> = order.into_iter().map(|index| points[index]).collect();
    points.copy_from_slice(&sorted);
}
