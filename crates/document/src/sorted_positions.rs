use std::cmp::Ordering;

/// The positions from 0 to `count` in the order of `compare`.
///
/// The rules use this and plain lists. Each type of map or sort of its own adds
/// 5 to 20 KB to the WebAssembly module: standard ones made up half of this crate.
pub(crate) fn sorted_positions(
    count: usize,
    compare: &dyn Fn(usize, usize) -> Ordering,
) -> Vec<usize> {
    let mut positions: Vec<usize> = (0..count).collect();
    positions.sort_unstable_by(|&one, &other| compare(one, other));
    positions
}

/// Whether no two of `count` things are equal.
pub(crate) fn are_different(count: usize, compare: &dyn Fn(usize, usize) -> Ordering) -> bool {
    let positions = sorted_positions(count, compare);
    let mut neighbours = positions.iter().zip(positions.iter().skip(1));

    neighbours.all(|(&one, &other)| compare(one, other) != Ordering::Equal)
}
