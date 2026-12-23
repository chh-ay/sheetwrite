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

    pub(in crate::eval) const fn cells(self) -> usize {
        self.rows * self.columns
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
pub(in crate::eval) struct SizeBound(Bound);

#[derive(Clone, Copy, Debug)]
enum Bound {
    Exactly(Extent),
    AtMost(Extent),
    Unknown,
    /// Exactly known, and past the array limit.
    TooLarge,
}

impl SizeBound {
    pub(in crate::eval) const CELL: Self = Self(Bound::Exactly(Extent::CELL));

    pub(in crate::eval) const UNKNOWN: Self = Self(Bound::Unknown);

    pub(in crate::eval) fn exactly(rows: usize, columns: usize) -> Self {
        if rows == 0 || columns == 0 {
            return Self::UNKNOWN;
        }

        Self(
            EvalMatrix::validate_reference_shape(rows, columns).map_or(Bound::TooLarge, |_| {
                Bound::Exactly(Extent { rows, columns })
            }),
        )
    }

    pub(in crate::eval) fn at_most(rows: usize, columns: usize) -> Self {
        Self::exactly(rows, columns).or_smaller()
    }

    /// The bound of an array that can be smaller than this one.
    pub(in crate::eval) const fn or_smaller(self) -> Self {
        match self.0 {
            Bound::Exactly(extent) => Self(Bound::AtMost(extent)),
            Bound::TooLarge => Self::UNKNOWN,
            Bound::AtMost(_) | Bound::Unknown => self,
        }
    }

    /// The bound of an argument whose refusal is one error value.
    pub(in crate::eval) const fn or_error_value(self) -> Self {
        match self.0 {
            Bound::TooLarge => Self::UNKNOWN,
            Bound::Exactly(_) | Bound::AtMost(_) | Bound::Unknown => self,
        }
    }

    pub(in crate::eval) fn and_then(self, derive: impl FnOnce(Extent) -> Self) -> Self {
        match self.0 {
            Bound::Exactly(extent) => derive(extent),
            Bound::AtMost(extent) => derive(extent).or_smaller(),
            Bound::Unknown | Bound::TooLarge => self,
        }
    }

    pub(in crate::eval) fn combined_with(
        self,
        other: Self,
        derive: impl FnOnce(Extent, Extent) -> Self,
    ) -> Self {
        if matches!(other.0, Bound::TooLarge) {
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
        match self.0 {
            Bound::Exactly(extent) => Some(extent),
            Bound::AtMost(_) | Bound::Unknown | Bound::TooLarge => None,
        }
    }

    pub(in crate::eval) const fn largest(self) -> Option<Extent> {
        match self.0 {
            Bound::Exactly(extent) | Bound::AtMost(extent) => Some(extent),
            Bound::Unknown | Bound::TooLarge => None,
        }
    }

    pub(in crate::eval) const fn refuse_too_large(self) -> FormulaResult<()> {
        match self.0 {
            Bound::TooLarge => Err(FormulaError::Num),
            Bound::Exactly(_) | Bound::AtMost(_) | Bound::Unknown => Ok(()),
        }
    }

    /// The cells charged to the spill budget before the calculation; `None`
    /// when only the result tells them.
    pub(in crate::eval) const fn cells(self) -> Option<usize> {
        match self.0 {
            Bound::Exactly(extent) | Bound::AtMost(extent) => Some(extent.cells()),
            Bound::Unknown | Bound::TooLarge => None,
        }
    }

    pub(in crate::eval) const fn holds(self, rows: usize, columns: usize) -> bool {
        match self.0 {
            Bound::Exactly(extent) => rows == extent.rows && columns == extent.columns,
            Bound::AtMost(extent) => rows <= extent.rows && columns <= extent.columns,
            Bound::Unknown => true,
            Bound::TooLarge => false,
        }
    }
}
