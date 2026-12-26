use crate::record::whole_number;

whole_number! {
    /// Where an entry stands in its list. Two people can put an entry at the same place, so
    /// entries can have the same number; those stand in the order of their keys.
    #[derive(PartialOrd, Ord)]
    ListOrder(i64), -9_007_199_254_740_991..=9_007_199_254_740_991
}

/// Twenty entries fit in here, each put right after the same one.
const GAP: i64 = 1 << 20;

impl ListOrder {
    /// Of a list that is made as a whole.
    #[must_use]
    pub fn nth(index: u32) -> Self {
        Self(i64::from(index) * GAP)
    }
}

/// The orders of a list that gets one more entry at `position`. The others keep theirs as long
/// as a number is left there, so that only the new entry has to be sent.
pub(crate) fn orders_with_one_at(orders: &[ListOrder], position: usize) -> Vec<ListOrder> {
    let (before, after) = orders.split_at(position);
    let below = before.last().map(|order| order.get());
    let above = after.first().map(|order| order.get());
    let own = match (below, above) {
        (None, None) => 0,
        (None, Some(next)) => next - GAP,
        (Some(last), Some(next)) if next - last > 1 => last.midpoint(next),
        (Some(last), Some(_) | None) => last + GAP,
    };

    let mut in_the_way = Some(own);
    let later = after.iter().map(|order| {
        in_the_way = in_the_way
            .filter(|&last| order.get() <= last)
            .map(|last| last + GAP);
        in_the_way.unwrap_or_else(|| order.get())
    });

    let numbers = before.iter().map(|order| order.get());
    let all: Option<Vec<_>> = numbers
        .chain([own])
        .chain(later)
        .map(ListOrder::new)
        .collect();
    all.unwrap_or_else(|| {
        let numbered_anew = (0..).map(ListOrder::nth);
        numbered_anew.take(orders.len() + 1).collect()
    })
}

#[cfg(test)]
mod tests;
