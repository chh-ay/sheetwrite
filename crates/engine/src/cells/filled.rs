use super::{CellStorage, CALCULATED};
use crate::types::KIND_EMPTY;

pub(super) fn count_set(kinds: &[u8], styles: &[u32]) -> usize {
    let cells = kinds.iter().zip(styles);
    let set = cells.filter(|(kind, style)| **kind & !CALCULATED != KIND_EMPTY || **style != 0);
    set.count()
}

impl CellStorage {
    /// How many cells of a sheet without edits have a value of their own or a style. What a formula
    /// or pivot shows doesn't count.
    pub(crate) fn count_set(&self) -> usize {
        self.paged.as_ref().map_or_else(
            || count_set(&self.kind, &self.style),
            |paged| paged.count_set(),
        )
    }
}
