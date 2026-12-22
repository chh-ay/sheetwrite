// packages/core/src/store/wire-tags.ts repeats these; wire-tags.test.ts compares them.
pub const KIND_EMPTY: u8 = 0;
pub const KIND_NUMBER: u8 = 1;
pub const KIND_STRING: u8 = 2;
pub const KIND_BOOL: u8 = 3;
/// The cell's number is the error's [`slot`](crate::CellError::slot).
pub const KIND_ERROR: u8 = 4;
pub const KIND_FORMULA: u8 = 8;

/// Every other kind sets a higher bit, so one OR over a run of kinds tells
/// whether it holds only literals.
pub const LITERAL_KIND_BITS: u8 = 0b111;
const _: () = assert!(
    KIND_EMPTY | KIND_NUMBER | KIND_STRING | KIND_BOOL | KIND_ERROR == LITERAL_KIND_BITS
        && KIND_FORMULA & !LITERAL_KIND_BITS != 0,
    "literal kinds fit in LITERAL_KIND_BITS and the formula kind does not"
);

/// Whether a cell can be written with this kind: a literal or a formula.
#[must_use]
pub const fn is_source_kind(kind: u8) -> bool {
    kind <= KIND_ERROR || kind == KIND_FORMULA
}
