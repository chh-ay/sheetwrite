/// A row group and a column group. Together they have one cell for each value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GroupPair {
    pub(crate) row: u32,
    pub(crate) column: u32,
}

impl GroupPair {
    /// `group` is on the row axis if `on_rows`, and `other` is on the other one.
    pub(super) const fn on_axis(on_rows: bool, group: u32, other: u32) -> Self {
        let (row, column) = if on_rows {
            (group, other)
        } else {
            (other, group)
        };
        Self { row, column }
    }

    /// One number hashes faster than two.
    pub(super) fn key(self) -> u64 {
        (u64::from(self.row) << 32) | u64::from(self.column)
    }

    pub(super) const fn from_key(key: u64) -> Self {
        Self {
            row: (key >> 32) as u32,
            column: key as u32,
        }
    }
}
