//! The files of a column: its distinct values, and for each row the number of one ([MS-XLDM] 2.3
//! and 2.7). `dictionary` and `segments` read them, `packing` and `hierarchy_members` make them.

pub(super) mod dictionary;
pub(super) mod hierarchy_members;
pub(super) mod packing;
pub(super) mod segments;

/// The value of a run whose rows are the first packed ones. A later such run has this less the
/// number of packed rows before it.
const PACKED_RUN: i32 = -1;

/// The kinds of a dictionary.
const LONGS: i32 = 0;
const REALS: i32 = 1;
const TEXTS: i32 = 2;
/// A dictionary can have a table of hashes, which Excel makes itself if there is none.
const NO_HASH_TABLE: i64 = -1;
/// Marks around each page of texts.
const PAGE_BEGIN: u32 = 0xAABB_CCDD;
const PAGE_END: u32 = 0xABCD_ABCD;
/// The place of a text, and its page.
const HANDLE_BYTES: i32 = 8;
