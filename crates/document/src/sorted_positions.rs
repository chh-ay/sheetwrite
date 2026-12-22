use std::cmp::Ordering;

/// The positions from 0 to `count` in the order of `compare`. Equal ones stay in
/// the order they had.
///
/// The rules use this and plain lists. Each type of map or sort of its own adds
/// 5 to 20 KB to the WebAssembly module: standard ones made up half of this
/// crate. The standard sort alone is 7 KB, this merge sort less than 1.
pub(crate) fn sorted_positions(
    count: usize,
    compare: &dyn Fn(usize, usize) -> Ordering,
) -> Vec<usize> {
    let mut positions: Vec<usize> = (0..count).collect();
    let mut merged = positions.clone();

    let mut run_length = 1;
    while run_length < count {
        for start in (0..count).step_by(2 * run_length) {
            let middle = count.min(start + run_length);
            let end = count.min(middle + run_length);
            merge(&positions, &mut merged, [start, middle, end], compare);
        }

        std::mem::swap(&mut positions, &mut merged);
        run_length *= 2;
    }

    positions
}

/// Joins the sorted runs `start..middle` and `middle..end`.
fn merge(
    positions: &[usize],
    merged: &mut [usize],
    [start, middle, end]: [usize; 3],
    compare: &dyn Fn(usize, usize) -> Ordering,
) {
    let (mut left, mut right) = (start, middle);
    for place in &mut merged[start..end] {
        let is_from_left =
            right == end || (left < middle && compare(positions[left], positions[right]).is_le());
        let next = if is_from_left { &mut left } else { &mut right };

        *place = positions[*next];
        *next += 1;
    }
}

/// Whether no two of `count` things are equal.
pub(crate) fn are_different(count: usize, compare: &dyn Fn(usize, usize) -> Ordering) -> bool {
    let positions = sorted_positions(count, compare);
    let mut neighbours = positions.iter().zip(positions.iter().skip(1));

    neighbours.all(|(&one, &other)| compare(one, other) != Ordering::Equal)
}
