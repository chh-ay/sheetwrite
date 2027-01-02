//! A file's values as the store keeps them: a kind and its payload.

use sheetwrite_base::CellError;
use sheetwrite_document::BlockCell;

use crate::cells::encode_num;
use crate::convert::u32_from_usize;
use crate::types::{KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_NUMBER};

/// Blank for a text and a formula, which need more than the cell itself.
pub(crate) fn plain(value: BlockCell<'_>) -> (u8, u64) {
    match value {
        BlockCell::Number(own) => number(own),
        BlockCell::Bool(is_true) => boolean(is_true),
        BlockCell::Error(own) => error(own),
        BlockCell::Blank | BlockCell::NotLoaded | BlockCell::Text(_) | BlockCell::Formula(_) => {
            (KIND_EMPTY, 0)
        }
    }
}

pub(crate) const fn number(value: f64) -> (u8, u64) {
    (KIND_NUMBER, encode_num(value))
}

pub(crate) fn boolean(is_true: bool) -> (u8, u64) {
    (KIND_BOOL, encode_num(f64::from(u8::from(is_true))))
}

pub(crate) fn error(value: CellError) -> (u8, u64) {
    (KIND_ERROR, u64::from(u32_from_usize(value.slot())))
}
