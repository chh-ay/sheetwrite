/// Neighbouring lines of the earlier version, listed in the order of the later one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Block {
    pub(crate) first: u32,
    pub(crate) count: u32,
    /// The log never moved it. Such blocks are in order among themselves.
    pub(crate) is_fixed: bool,
}

/// The longest run in order that ends with one block.
#[derive(Clone, Copy, Debug)]
struct OrderedRun {
    /// The first line of that block.
    last_first: u32,
    line_count: u32,
    last_block: usize,
}

/// Which blocks are in the earlier order: all fixed ones, and between two of them the most
/// lines that fit. The others were moved. So lines that moved away and back again did not move.
pub(crate) fn still_in_order(blocks: &[Block]) -> Vec<bool> {
    let candidates = between_fixed_neighbours(blocks);

    // A run with a later end is kept only if it has more lines, so both numbers rise.
    let mut longest: Vec<OrderedRun> = Vec::new();
    let mut previous: Vec<Option<usize>> = vec![None; blocks.len()];
    for (index, block) in blocks.iter().enumerate() {
        if !candidates[index] {
            continue;
        }

        let place = longest.partition_point(|run| run.last_first < block.first);
        let before = longest[..place].last();
        let line_count = before.map_or(0, |run| run.line_count) + block.count;
        previous[index] = before.map(|run| run.last_block);

        let is_surpassed = |run: &OrderedRun| run.line_count <= line_count;
        let surpassed = longest[place..].partition_point(is_surpassed);
        let own = OrderedRun {
            last_first: block.first,
            line_count,
            last_block: index,
        };
        longest.splice(place..place + surpassed, [own]);
    }

    let mut is_in_order = vec![false; blocks.len()];
    let mut next = longest.last().map(|run| run.last_block);
    while let Some(index) = next {
        is_in_order[index] = true;
        next = previous[index];
    }

    is_in_order
}

fn between_fixed_neighbours(blocks: &[Block]) -> Vec<bool> {
    let mut limit = u32::MAX;
    let mut ends_before_next: Vec<bool> = blocks
        .iter()
        .rev()
        .map(|block| {
            let fits = block.first + block.count <= limit;
            if block.is_fixed {
                limit = block.first;
            }
            fits
        })
        .collect();
    ends_before_next.reverse();

    let mut start = 0;
    blocks
        .iter()
        .zip(ends_before_next)
        .map(|(block, is_before_next)| {
            let fits = is_before_next && start <= block.first;
            if block.is_fixed {
                start = block.first + block.count;
            }
            fits
        })
        .collect()
}
