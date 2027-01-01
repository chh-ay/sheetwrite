//! The small archive around a model's files ([MS-XLDM] 2.1).

pub(super) mod change;
pub(super) mod lz77;
pub(super) mod read;
pub(super) mod write;

/// The archive's head has the first page.
const PAGE_BYTES: usize = 4096;
/// Follows each file.
const CHECKSUM_BYTES: usize = 4;
/// The folder on the writing machine that the log's paths start with. Excel names one of its own in
/// each model that it has loaded, also if it changed nothing.
const SERVER_ROOT: &str = r"\\?\C:\Sheetwrite\VertiPaq";
