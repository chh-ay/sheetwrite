/// Neighbouring rows or columns of a later version that were neighbours in the
/// earlier one too, or that are all new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeptLines {
    pub first: u32,
    pub count: u32,
    /// Where the first one was. `None` for new lines.
    pub earlier_first: Option<u32>,
}
