use std::cmp::Ordering;

const ITEMS_MAX: usize = 256;

/// A sorted list in which an insertion moves the items of one block, not all that
/// come after it. So many insertions one after the other cost no more each.
#[derive(Clone, Debug)]
pub(super) struct SortedBlocks<T> {
    /// None of them empty.
    blocks: Vec<Vec<T>>,
}

type IsBefore<'f, T> = dyn Fn(&T) -> bool + 'f;
type Compared<'f, T> = dyn Fn(&T) -> Ordering + 'f;
type Compare<T> = fn(&T, &T) -> Ordering;

impl<T> Default for SortedBlocks<T> {
    fn default() -> Self {
        Self { blocks: Vec::new() }
    }
}

impl<T> SortedBlocks<T> {
    /// Of items that are sorted already.
    pub(super) fn new(sorted: impl Iterator<Item = T>) -> Self {
        let mut blocks: Vec<Vec<T>> = Vec::new();
        for item in sorted {
            match blocks.last_mut() {
                Some(block) if block.len() < ITEMS_MAX >> 1 => block.push(item),
                _ => blocks.push(vec![item]),
            }
        }

        Self { blocks }
    }

    pub(super) fn insert(&mut self, item: T, compare: Compare<T>) {
        let (at, offset) = self.first_not(&|other| compare(other, &item).is_lt());
        let Some(block) = self.blocks.get_mut(at) else {
            self.blocks.push(vec![item]);
            return;
        };

        block.insert(offset, item);
        if block.len() > ITEMS_MAX {
            let second_half = block.split_off(ITEMS_MAX >> 1);
            self.blocks.insert(at + 1, second_half);
        }
    }

    /// Removes the first item that is equal in the order and the wanted one.
    pub(super) fn remove(&mut self, compared: &Compared<'_, T>, is_wanted: &IsBefore<'_, T>) {
        let (mut at, mut offset) = self.first_not(&|item| compared(item).is_lt());
        while let Some(block) = self.blocks.get_mut(at) {
            match block.get(offset) {
                None => (at, offset) = (at + 1, 0),
                Some(item) if compared(item).is_gt() => return,
                Some(item) if is_wanted(item) => {
                    block.remove(offset);
                    break;
                }
                Some(_) => offset += 1,
            }
        }

        if self.blocks.get(at).is_some_and(Vec::is_empty) {
            self.blocks.remove(at);
        }
    }

    /// The items from the first one on that isn't before.
    pub(super) fn from(&self, is_before: &IsBefore<'_, T>) -> impl Iterator<Item = &T> {
        let (at, offset) = self.first_not(is_before);
        let (own, later) = match self.blocks.get(at..) {
            Some([own, later @ ..]) => (own.get(offset..).unwrap_or_default(), later),
            _ => (&[][..], &[][..]),
        };

        own.iter().chain(later.iter().flatten())
    }

    /// Its block and the place there. Past the last item, that is the end of the last
    /// block.
    fn first_not(&self, is_before: &IsBefore<'_, T>) -> (usize, usize) {
        let past = self
            .blocks
            .partition_point(|block| block.last().is_some_and(is_before));
        let at = past.min(self.blocks.len().saturating_sub(1));
        let offset = self
            .blocks
            .get(at)
            .map_or(0, |block| block.partition_point(is_before));

        (at, offset)
    }
}

#[cfg(test)]
mod tests;
