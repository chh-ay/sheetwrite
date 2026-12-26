use super::{orders_with_one_at, ListOrder, GAP};

#[test]
fn a_new_entry_takes_a_free_number_and_moves_others_only_without_one() {
    const LAST: i64 = 9_007_199_254_740_991;

    for (orders, position, expected) in [
        (vec![], 0, vec![0]),
        (vec![5], 1, vec![5, 5 + GAP]),
        (vec![5], 0, vec![5 - GAP, 5]),
        (vec![0, 10, 20], 1, vec![0, 5, 10, 20]),
        // No number is left: only those in the way move.
        (
            vec![0, 1, GAP * 9, GAP * 9],
            1,
            vec![0, GAP, GAP * 2, GAP * 9, GAP * 9],
        ),
        (vec![7, 7, 8], 1, vec![7, 7 + GAP, 7 + GAP * 2, 7 + GAP * 3]),
        // At the end of all numbers, the whole list gets new ones.
        (vec![3, LAST], 2, vec![0, GAP, GAP * 2]),
        (vec![-LAST, 3], 0, vec![0, GAP, GAP * 2]),
    ] {
        let orders_of = |numbers: &[i64]| -> Vec<_> {
            let orders = numbers.iter().map(|&number| ListOrder::new(number));
            orders.collect::<Option<_>>().unwrap()
        };
        let before = orders_of(&orders);
        let after = orders_with_one_at(&before, position);
        let numbers: Vec<_> = after.iter().map(|order| order.get()).collect();
        assert_eq!(numbers, expected, "{orders:?} at {position}");
    }
}
