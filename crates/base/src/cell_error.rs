#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CellError {
    DivZero,
    Ref,
    Num,
    Value,
    Name,
    Na,
    Spill,
    Calc,
    Loading,
    Null,
    /// An async host function has not returned yet.
    Busy,
    /// Stops the readers of a circular reference during a calculation. It is no
    /// Excel error, and no cell keeps it: the cell shows 0.
    Circular,
}

const _: () = assert!(
    size_of::<CellError>() == 1,
    "CellError changed size, and every stored value grows with it"
);

// A new error goes before `Circular`. These checks refuse one that `COUNT`,
// `slot` or `from_stored` leaves out, or that `slot` counts out of order.
#[expect(
    clippy::as_conversions,
    reason = "the discriminant is the variant's place in the enum"
)]
const _: () = {
    assert!(
        CellError::Circular as usize == CellError::COUNT,
        "COUNT is the number of errors before Circular"
    );
    let mut slot = 0;
    while slot < CellError::COUNT {
        match CellError::from_stored(slot as u64) {
            Some(error) => assert!(
                error as usize == slot && error.slot() == slot,
                "an error's slot is its place in the enum"
            ),
            None => panic!("from_stored leaves out an error"),
        }
        slot += 1;
    }
};

/// Excel shows `#NUM!` for a result too large to compute.
impl From<std::num::TryFromIntError> for CellError {
    fn from(_: std::num::TryFromIntError) -> Self {
        Self::Num
    }
}

impl From<std::collections::TryReserveError> for CellError {
    fn from(_: std::collections::TryReserveError) -> Self {
        Self::Num
    }
}

impl CellError {
    pub const COUNT: usize = 11;
    /// [`Self::Circular`]'s slot, which [`Self::from_stored`] refuses.
    #[expect(clippy::as_conversions, reason = "u64 holds every usize")]
    pub const CIRCULAR_PAYLOAD: u64 = Self::COUNT as u64;

    #[must_use]
    pub const fn shown_text(self) -> &'static str {
        match self {
            Self::DivZero => "#DIV/0!",
            Self::Ref => "#REF!",
            Self::Num => "#NUM!",
            Self::Value => "#VALUE!",
            Self::Name => "#NAME?",
            Self::Na => "#N/A",
            Self::Spill => "#SPILL!",
            Self::Calc => "#CALC!",
            Self::Loading => "#GETTING_DATA",
            Self::Null => "#NULL!",
            Self::Busy => "#BUSY!",
            Self::Circular => "0",
        }
    }

    /// The number that a stored or transferred cell holds for the error.
    #[must_use]
    pub const fn slot(self) -> usize {
        match self {
            Self::DivZero => 0,
            Self::Ref => 1,
            Self::Num => 2,
            Self::Value => 3,
            Self::Name => 4,
            Self::Na => 5,
            Self::Spill => 6,
            Self::Calc => 7,
            Self::Loading => 8,
            Self::Null => 9,
            Self::Busy => 10,
            Self::Circular => Self::COUNT,
        }
    }

    /// `None` for a number that names no error, and for [`Self::Circular`],
    /// which no stored or transferred cell holds.
    #[must_use]
    pub const fn from_stored(slot: u64) -> Option<Self> {
        match slot {
            0 => Some(Self::DivZero),
            1 => Some(Self::Ref),
            2 => Some(Self::Num),
            3 => Some(Self::Value),
            4 => Some(Self::Name),
            5 => Some(Self::Na),
            6 => Some(Self::Spill),
            7 => Some(Self::Calc),
            8 => Some(Self::Loading),
            9 => Some(Self::Null),
            10 => Some(Self::Busy),
            _ => None,
        }
    }

    /// During a calculation, a cell can also hold [`Self::Circular`].
    #[must_use]
    pub const fn from_calculated_or_value_error(payload: u64) -> Self {
        match Self::from_stored(payload) {
            Some(error) => error,
            None if payload == Self::CIRCULAR_PAYLOAD => Self::Circular,
            None => Self::Value,
        }
    }
}
