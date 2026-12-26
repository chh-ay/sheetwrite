//! A file's values as the store keeps them: a kind and its payload.

use sheetwrite_base::value::CellError;

use crate::convert::u32_from_usize;
use crate::sheet::cells::encode_num;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_NUMBER;

pub(super) const fn number(value: f64) -> (u8, u64) {
    (KIND_NUMBER, encode_num(value))
}

pub(super) fn boolean(is_true: bool) -> (u8, u64) {
    (KIND_BOOL, encode_num(f64::from(u8::from(is_true))))
}

pub(super) fn error(value: CellError) -> (u8, u64) {
    (KIND_ERROR, u64::from(u32_from_usize(value.slot())))
}
