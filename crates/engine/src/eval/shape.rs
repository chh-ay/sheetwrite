use super::matrix::{EvalMatrix, SPILL_MAX_ROWS};
use crate::types::{FormulaError, FormulaResult};
use sheetwrite_base::Axis;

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
        // Two written sizes, such as `A:XFD`, can pass what 32 bits hold.
        self.rows.saturating_mul(self.columns)
    }

    const fn length(self, axis: Axis) -> usize {
        match axis {
            Axis::Row => self.rows,
            Axis::Column => self.columns,
        }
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
    /// With each range as far as its sheet goes, which is what the evaluation reads.
    read: Bound,
    /// With each range as it is written, and without the array limit; `None` when no sheet ends
    /// before one.
    written: Option<Bound>,
}

#[derive(Clone, Copy, Debug)]
enum Bound {
    Exactly(Extent),
    AtMost(Extent),
    Unknown,
    /// Exactly known, and past the array limit.
    TooLarge(Extent),
}

impl Bound {
    fn exactly(Extent { rows, columns }: Extent) -> Self {
        if rows == 0 || columns == 0 {
            return Self::Unknown;
        }

        let extent = Extent { rows, columns };
        EvalMatrix::validate_reference_shape(rows, columns)
            .map_or(Self::TooLarge(extent), |_| Self::Exactly(extent))
    }

    /// As in Excel, whose sheets have room for more than one array holds here.
    const fn without_limit(self) -> Self {
        match self {
            Self::TooLarge(extent) => Self::Exactly(extent),
            Self::Exactly(_) | Self::AtMost(_) | Self::Unknown => self,
        }
    }

    const fn or_smaller(self) -> Self {
        match self {
            Self::Exactly(extent) => Self::AtMost(extent),
            Self::TooLarge(_) => Self::Unknown,
            Self::AtMost(_) | Self::Unknown => self,
        }
    }

    const fn or_error_value(self) -> Self {
        match self {
            Self::TooLarge(_) => Self::Unknown,
            Self::Exactly(_) | Self::AtMost(_) | Self::Unknown => self,
        }
    }
}

impl SizeBound {
    pub(in crate::eval) const CELL: Self = Self::uncut(Bound::Exactly(Extent::CELL));

    pub(in crate::eval) const UNKNOWN: Self = Self::uncut(Bound::Unknown);

    const fn uncut(bound: Bound) -> Self {
        Self {
            read: bound,
            written: None,
        }
    }

    pub(in crate::eval) fn exactly(rows: usize, columns: usize) -> Self {
        Self::uncut(Bound::exactly(Extent { rows, columns }))
    }

    /// The size of a range that is `written` larger than the part its sheet has.
    pub(in crate::eval) fn of_range(read: Extent, written: Extent) -> Self {
        Self {
            read: Bound::exactly(read),
            written: (written != read).then_some(Bound::Exactly(written)),
        }
    }

    fn as_written(self) -> Bound {
        self.written.unwrap_or(self.read).without_limit()
    }

    pub(in crate::eval) fn at_most(rows: usize, columns: usize) -> Self {
        Self::exactly(rows, columns).or_smaller()
    }

    /// The bound of an array that can be smaller than this one.
    pub(in crate::eval) fn or_smaller(self) -> Self {
        Self {
            read: self.read.or_smaller(),
            written: self.written.map(Bound::or_smaller),
        }
    }

    /// The bound of an argument whose refusal is one error value.
    pub(in crate::eval) const fn or_error_value(self) -> Self {
        Self {
            read: self.read.or_error_value(),
            written: self.written,
        }
    }

    /// `derive` is not generic, so that each caller doesn't get a copy of this.
    pub(in crate::eval) fn and_then(self, derive: &dyn Fn(Extent) -> Self) -> Self {
        let derived = match self.read {
            Bound::Exactly(extent) => derive(extent),
            Bound::AtMost(extent) => derive(extent).or_smaller(),
            Bound::Unknown | Bound::TooLarge(_) => return self,
        };
        let Some(written) = self.written else {
            return derived;
        };

        Self {
            read: derived.read,
            written: Some(match written {
                Bound::Exactly(extent) => derive(extent).as_written(),
                Bound::AtMost(extent) => derive(extent).as_written().or_smaller(),
                Bound::Unknown | Bound::TooLarge(_) => written,
            }),
        }
    }

    pub(in crate::eval) fn combined_with(
        self,
        other: Self,
        derive: &dyn Fn(Extent, Extent) -> Self,
    ) -> Self {
        if matches!(other.read, Bound::TooLarge(_)) {
            return other;
        }

        self.and_then(&|extent| other.and_then(&|other_extent| derive(extent, other_extent)))
    }

    /// The bound that covers both, as an operator stretches its operands.
    pub(in crate::eval) fn covering(self, other: Self) -> Self {
        self.combined_with(other, &|left, right| {
            Self::exactly(left.rows.max(right.rows), left.columns.max(right.columns))
        })
    }

    /// How many rows or columns a spill needs so that no range of its formula is cut short, when it
    /// has `read` now. `None` when an Excel sheet has only `most` for it, and that is too few.
    pub(in crate::eval) fn length_with_room(
        self,
        axis: Axis,
        read: usize,
        most: usize,
    ) -> Option<usize> {
        let needed = match self.written {
            None => read,
            Some(Bound::Exactly(extent) | Bound::TooLarge(extent)) => extent.length(axis),
            Some(Bound::AtMost(extent)) if extent.length(axis) <= most => extent.length(axis),
            // The longer range can add its empty cells to the result: UNIQUE gives one for them.
            Some(Bound::AtMost(_) | Bound::Unknown) => read + 1,
        };

        (needed <= most).then_some(needed)
    }

    pub(in crate::eval) const fn known(self) -> Option<Extent> {
        match self.read {
            Bound::Exactly(extent) => Some(extent),
            Bound::AtMost(_) | Bound::Unknown | Bound::TooLarge(_) => None,
        }
    }

    pub(in crate::eval) const fn refuse_too_large(self) -> FormulaResult<()> {
        match self.read {
            Bound::TooLarge(_) => Err(FormulaError::Num),
            Bound::Exactly(_) | Bound::AtMost(_) | Bound::Unknown => Ok(()),
        }
    }

    /// The cells charged to the spill budget before the calculation; `None`
    /// when only the result tells them.
    pub(in crate::eval) const fn cells(self) -> Option<usize> {
        match self.read {
            Bound::Exactly(extent) | Bound::AtMost(extent) => Some(extent.cells()),
            Bound::Unknown | Bound::TooLarge(_) => None,
        }
    }

    pub(in crate::eval) const fn holds(self, rows: usize, columns: usize) -> bool {
        match self.read {
            Bound::Exactly(extent) => rows == extent.rows && columns == extent.columns,
            Bound::AtMost(extent) => rows <= extent.rows && columns <= extent.columns,
            Bound::Unknown => true,
            Bound::TooLarge(_) => false,
        }
    }
}
