use super::{SortedBlocks, ITEMS_MAX};
use crate::document::tests::Random;

#[test]
fn holds_what_a_plain_sorted_list_holds() {
    let mut random = Random(3);
    let mut blocks = SortedBlocks::new((0..1_000).map(|number| (number * 3, 0)));
    let mut plain: Vec<(u32, u32)> = (0..1_000).map(|number| (number * 3, 0)).collect();

    for step in 0..12_000 {
        // Few different numbers, so that many are equal in the order.
        let number = random.below(400);
        // It grows, shrinks until it is empty, and grows again.
        if [0..3_000, 6_000..9_000]
            .iter()
            .any(|grows| grows.contains(&step))
        {
            let place = plain.partition_point(|item| item.0 <= number);
            plain.insert(place, (number, step));
            blocks.insert((number, step), Ord::cmp);
        } else if let Some(&wanted) =
            plain.get(usize::try_from(number).unwrap() % plain.len().max(1))
        {
            plain.retain(|item| *item != wanted);
            blocks.remove(&|item| item.0.cmp(&wanted.0), &|item| *item == wanted);
        } else {
            assert!(blocks.blocks.is_empty());
        }

        let from: Vec<_> = blocks.from(&|item| item.0 < number).take(5).collect();
        let start = plain.partition_point(|item| item.0 < number);
        assert_eq!(from, plain[start..].iter().take(5).collect::<Vec<_>>());
    }

    assert!(blocks.from(&|_| false).eq(&plain));
    assert!(blocks
        .blocks
        .iter()
        .all(|block| !block.is_empty() && block.len() <= ITEMS_MAX));
}
