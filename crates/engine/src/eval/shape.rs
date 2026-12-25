use super::matrix::{EvalMatrix, SPILL_MAX_ROWS};
use crate::types::{FormulaError, FormulaResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::eval) struct Extent {
    pub(in crate::eval) rows: usize,
    pub(in crate::eval) columns: usize,
}

impl Extent {
    pub(in crate::eval) const CELL: Self = Self {
        rows: 1,
        columns: 1,
    };

    /// How many cells there are, or the largest number when it doesn't fit: two
    /// whole columns against each other are 2^40, and WebAssembly counts to 2^32.
    pub(in crate::eval) const fn cells(self) -> usize {
        self.rows.saturating_mul(self.columns)
    }

    /// The columns, or the rows, that SORT and UNIQUE compare.
    pub(in crate::eval) const fn items(self, by_col: bool) -> usize {
        if by_col {
            self.columns
        } else {
            self.rows
        }
    }

    /// The rows and columns asked of SEQUENCE. Excel gives #VALUE! outside 0
    /// to 1,048,576 before any array limit applies.
    pub(in crate::eval) fn requested(rows: i64, columns: i64) -> FormulaResult<Self> {
        let axis = |requested: i64| {
            usize::try_from(requested)
                .ok()
                .filter(|count| *count <= SPILL_MAX_ROWS)
                .ok_or(FormulaError::Value)
        };
        Ok(Self {
            rows: axis(rows)?,
            columns: axis(columns)?,
        })
    }
}

/// The size of a formula's array, as far as the formula alone tells.
///
/// Only an exact size can refuse an array: FILTER can keep fewer rows than
/// its bound, so a bound past the limit says nothing.
#[derive(Clone, Copy, Debug)]
pub(in crate::eval) struct SizeBound {
    bound: Bound,
    /// Whether it comes from a range that goes past its sheet's cells: how much
    /// such an array holds, only the calculation tells.
    is_past_sheet: bool,
    /// Whether an argument that fails as a whole can leave fewer cells: it takes
    /// part as one value. The size limits apply to the size that is told.
    can_be_smaller: bool,
}

#[derive(Clone, Copy, Debug)]
enum Bound {
    Exactly(Extent),
    AtMost(Extent),
    Unknown,
    /// Exactly known, and past the array limit.
    TooLarge,
}

impl SizeBound {
    pub(in crate::eval) const CELL: Self = Self::of(Bound::Exactly(Extent::CELL));

    pub(in crate::eval) const UNKNOWN: Self = Self::of(Bound::Unknown);

    const fn of(bound: Bound) -> Self {
        Self {
            bound,
            is_past_sheet: false,
            can_be_smaller: false,
        }
    }

    pub(in crate::eval) fn exactly(rows: usize, columns: usize) -> Self {
        if rows == 0 || columns == 0 {
            return Self::UNKNOWN;
        }

        Self::of(
            EvalMatrix::validate_reference_shape(rows, columns).map_or(Bound::TooLarge, |_| {
                Bound::Exactly(Extent { rows, columns })
            }),
        )
    }

    pub(in crate::eval) fn at_most(rows: usize, columns: usize) -> Self {
        Self::exactly(rows, columns).or_smaller()
    }

    /// The bound of a range of `written` size that goes past its sheet's cells.
    pub(in crate::eval) fn past_sheet(written: Extent) -> Self {
        Self {
            is_past_sheet: true,
            ..Self::exactly(written.rows, written.columns).or_unknown()
        }
    }

    const fn with(self, bound: Bound) -> Self {
        Self { bound, ..self }
    }

    /// The bound of an array that can be smaller than this one.
    pub(in crate::eval) const fn or_smaller(self) -> Self {
        match self.bound {
            Bound::Exactly(extent) => self.with(Bound::AtMost(extent)),
            Bound::TooLarge => Self::UNKNOWN,
            Bound::AtMost(_) | Bound::Unknown => self,
        }
    }

    /// The bound of a call that takes an argument that fails as a whole as one
    /// value: `IFERROR(SEQUENCE(3,1,NA()),5)` is one cell.
    pub(in crate::eval) const fn unless_argument_fails(self) -> Self {
        Self {
            can_be_smaller: true,
            ..self
        }
    }

    /// The bound of an argument for a call that doesn't fail as a whole when
    /// the argument is too large.
    pub(in crate::eval) const fn or_unknown(self) -> Self {
        match self.bound {
            Bound::TooLarge => self.with(Bound::Unknown),
            Bound::Exactly(_) | Bound::AtMost(_) | Bound::Unknown => self,
        }
    }

    pub(in crate::eval) fn and_then(self, derive: impl FnOnce(Extent) -> Self) -> Self {
        let derived = match self.bound {
            Bound::Exactly(extent) => derive(extent),
            Bound::AtMost(extent) => derive(extent).or_smaller(),
            Bound::Unknown | Bound::TooLarge => return self,
        };
        let told = if self.is_past_sheet {
            Self {
                is_past_sheet: true,
                ..derived.or_unknown()
            }
        } else {
            derived
        };

        Self {
            can_be_smaller: self.can_be_smaller || derived.can_be_smaller,
            ..told
        }
    }

    pub(in crate::eval) fn combined_with(
        self,
        other: Self,
        derive: impl FnOnce(Extent, Extent) -> Self,
    ) -> Self {
        if matches!(other.bound, Bound::TooLarge) {
            return other;
        }

        self.and_then(|extent| other.and_then(|other_extent| derive(extent, other_extent)))
    }

    /// The bound that covers both, as an operator stretches its operands.
    pub(in crate::eval) fn covering(self, other: Self) -> Self {
        self.combined_with(other, |left, right| {
            Self::exactly(left.rows.max(right.rows), left.columns.max(right.columns))
        })
    }

    pub(in crate::eval) const fn known(self) -> Option<Extent> {
        match self.bound {
            Bound::Exactly(extent) => Some(extent),
            Bound::AtMost(_) | Bound::Unknown | Bound::TooLarge => None,
        }
    }

    /// [`Self::known`], unless an argument that fails can leave fewer cells.
    pub(in crate::eval) const fn certain(self) -> Option<Extent> {
        if self.can_be_smaller {
            None
        } else {
            self.known()
        }
    }

    /// The size of an array that holds a value for each cell, when it is known.
    /// A function's own limit applies to it before anything is calculated.
    pub(in crate::eval) const fn known_values(self) -> Option<Extent> {
        if self.is_past_sheet {
            None
        } else {
            self.known()
        }
    }

    pub(in crate::eval) const fn largest(self) -> Option<Extent> {
        match self.bound {
            Bound::Exactly(extent) | Bound::AtMost(extent) => Some(extent),
            Bound::Unknown | Bound::TooLarge => None,
        }
    }

    pub(in crate::eval) const fn refuse_too_large(self) -> FormulaResult<()> {
        match self.bound {
            Bound::TooLarge => Err(FormulaError::Num),
            Bound::Exactly(_) | Bound::AtMost(_) | Bound::Unknown => Ok(()),
        }
    }

    /// The cells charged to the spill budget before the calculation; `None`
    /// when only the result tells them.
    pub(in crate::eval) const fn cells(self) -> Option<usize> {
        match self.bound {
            Bound::Exactly(extent) | Bound::AtMost(extent) => Some(extent.cells()),
            Bound::Unknown | Bound::TooLarge => None,
        }
    }

    pub(in crate::eval) const fn holds(self, rows: usize, columns: usize) -> bool {
        match self.bound {
            Bound::Exactly(extent) if !self.can_be_smaller => {
                rows == extent.rows && columns == extent.columns
            }
            Bound::Exactly(extent) | Bound::AtMost(extent) => {
                rows <= extent.rows && columns <= extent.columns
            }
            Bound::Unknown => true,
            Bound::TooLarge => false,
        }
    }
}
