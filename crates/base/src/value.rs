//! What a cell can hold: its kind, and Excel's errors.

pub(crate) mod cell_error;
pub(crate) mod cell_kind;

pub use cell_error::CellError;
pub use cell_kind::is_source_kind;
pub use cell_kind::CellKind;
pub use cell_kind::KIND_BOOL;
pub use cell_kind::KIND_EMPTY;
pub use cell_kind::KIND_ERROR;
pub use cell_kind::KIND_FORMULA;
pub use cell_kind::KIND_NUMBER;
pub use cell_kind::KIND_STRING;
pub use cell_kind::LITERAL_KIND_BITS;
