/// What a cell holds: nothing, a literal or a formula. A stored or transferred
/// cell names its kind by this byte.
// packages/core/src/store/wire-tags.ts repeats these; wire-tags.test.ts compares them.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum CellKind {
    Empty = 0,
    Number = 1,
    String = 2,
    Bool = 3,
    /// The cell's number is the error's [`slot`](crate::CellError::slot).
    Error = 4,
    Formula = 8,
}

impl CellKind {
    /// `None` for a byte that names no kind.
    #[inline]
    #[must_use]
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Empty),
            1 => Some(Self::Number),
            2 => Some(Self::String),
            3 => Some(Self::Bool),
            4 => Some(Self::Error),
            8 => Some(Self::Formula),
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    #[expect(clippy::as_conversions, reason = "the discriminant is the kind's byte")]
    pub const fn byte(self) -> u8 {
        self as u8
    }
}

// Visits every kind: a new one doesn't compile until it is in this `match`, and
// then not until `from_byte` reads it.
const _: () = {
    let mut kind = CellKind::Empty;
    loop {
        let byte = kind.byte();
        assert!(
            matches!(CellKind::from_byte(byte), Some(read) if read.byte() == byte),
            "from_byte leaves out a kind"
        );
        assert!(is_source_kind(byte), "is_source_kind leaves out a kind");
        kind = match kind {
            CellKind::Empty => CellKind::Number,
            CellKind::Number => CellKind::String,
            CellKind::String => CellKind::Bool,
            CellKind::Bool => CellKind::Error,
            CellKind::Error => CellKind::Formula,
            CellKind::Formula => break,
        };
    }
};

// The engine's storage still works on bytes; new code takes a `CellKind`.
pub const KIND_EMPTY: u8 = CellKind::Empty.byte();
pub const KIND_NUMBER: u8 = CellKind::Number.byte();
pub const KIND_STRING: u8 = CellKind::String.byte();
pub const KIND_BOOL: u8 = CellKind::Bool.byte();
pub const KIND_ERROR: u8 = CellKind::Error.byte();
pub const KIND_FORMULA: u8 = CellKind::Formula.byte();

/// Every other kind sets a higher bit, so one OR over a run of kinds tells
/// whether it holds only literals.
pub const LITERAL_KIND_BITS: u8 = 0b111;
const _: () = assert!(
    KIND_EMPTY | KIND_NUMBER | KIND_STRING | KIND_BOOL | KIND_ERROR == LITERAL_KIND_BITS
        && KIND_FORMULA & !LITERAL_KIND_BITS != 0,
    "literal kinds fit in LITERAL_KIND_BITS and the formula kind does not"
);

/// Whether the byte names a kind, without a branch for each cell of a block.
#[must_use]
pub const fn is_source_kind(kind: u8) -> bool {
    kind <= KIND_ERROR || kind == KIND_FORMULA
}
