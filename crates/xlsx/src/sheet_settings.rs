//! What a sheet has besides its cells.

mod protection;

pub(crate) use self::protection::{read_sheet_protection, stricter_protection};
