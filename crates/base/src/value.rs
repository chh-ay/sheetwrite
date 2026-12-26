//! What a cell can hold: its kind, and Excel's errors.

pub(crate) mod cell_error;
pub(crate) mod cell_kind;

pub use cell_error::CellError;
pub use cell_kind::{
    is_source_kind, CellKind, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER,
    KIND_STRING, LITERAL_KIND_BITS,
};
