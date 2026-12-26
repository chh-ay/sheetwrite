use std::cmp::Ordering;

use crate::record::sorted_positions::sorted_positions;

/// Two positions whose entries `compare` finds equal, the lower one first.
pub(crate) fn first_repeat(
    count: usize,
    compare: &dyn Fn(usize, usize) -> Ordering,
) -> Option<(usize, usize)> {
    let positions = sorted_positions(count, &|one, other| {
        compare(one, other).then(one.cmp(&other))
    });
    let mut pairs = positions.iter().zip(positions.iter().skip(1));
    let (one, other) = pairs.find(|pair| compare(*pair.0, *pair.1).is_eq())?;

    Some((*one, *other))
}
