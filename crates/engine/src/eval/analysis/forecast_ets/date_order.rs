//! The order Excel reads a timeline's points in. Points already in date
//! order are read as they stand. Any others go through a quicksort that is
//! not stable, and where it leaves the points of one date decides the last
//! digits of their sum. The steps here give the order recorded from Excel
//! for shuffled timelines of 6 to 40 points.

use super::super::sorted_positions;
use super::series::Point;
use crate::convert::{div_floor, usize_from_u32};

/// A part of at most this many points is sorted by selection.
const SELECTION_COUNT_MAX: usize = 8;
/// How often, per halving of the timeline, a point may be visited before the
/// parts still unsorted take a stable sort. Shuffled, reversed and nearly
/// sorted timelines of 20 to 200,000 points stay below 1.3. Some orders make
/// the visits grow with the square of the count, which would stop the grid on
/// a long timeline.
const VISITS_PER_HALVING: usize = 8;

/// Where a part splits: the points before `below` are earlier than its
/// pivot, those from `above` on are later, and those between share its date.
struct Split {
    below: usize,
    above: usize,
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
            let (rest, above) = part.split_at_mut(split.above);
            let (below, _on_pivot_date) = rest.split_at_mut(split.below);
            unsorted.push(below);
            unsorted.push(above);
        } else {
            sort_stably(part);
        }
    }
}

/// Moves the latest point, the first of those on its date, to the end, then
/// does the same for the points before it.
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

/// Splits `points` around the median date of its first, middle and last
/// point. From both ends inward, a later point on the left changes places
/// with a point on the right that is not later.
fn partition(points: &mut [Point]) -> Split {
    let count = points.len();
    let middle = div_floor(count, 2);
    let last = count - 1;
    let pivot = median_to_middle(points, middle, last);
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
    let below = points
        .iter()
        .take(right + 1)
        .rposition(|point| point.time < pivot)
        .map_or(0, |index| index + 1);
    Split { below, above: left }
}

/// Puts the first, middle and last point in date order and returns the
/// middle one's date.
fn median_to_middle(points: &mut [Point], middle: usize, last: usize) -> f64 {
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
