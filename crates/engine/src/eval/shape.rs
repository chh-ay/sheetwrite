use super::matrix::{SPILL_MAX_CELLS, SPILL_MAX_ROWS};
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

/// The largest size a formula's array can have, as far as the formula alone
/// tells. Its rows and columns stay private, because only the evaluated
/// array has a size: FILTER can keep fewer rows than its bound.
#[derive(Clone, Copy, Debug)]
pub(in crate::eval) struct SizeBound(Bound);

#[derive(Clone, Copy, Debug)]
enum Bound {
    AtMost(Extent),
    Unknown,
}

impl SizeBound {
    pub(in crate::eval) const CELL: Self = Self(Bound::AtMost(Extent::CELL));

    pub(in crate::eval) const UNKNOWN: Self = Self(Bound::Unknown);

    /// Unknown past the array limit, since the result can still be smaller.
    pub(in crate::eval) const fn at_most(rows: usize, columns: usize) -> Self {
        match rows.checked_mul(columns) {
            Some(cells) if cells <= SPILL_MAX_CELLS => {
                Self(Bound::AtMost(Extent { rows, columns }))
            }
            _ => Self::UNKNOWN,
        }
    }

    pub(in crate::eval) fn and_then(self, derive: impl FnOnce(Extent) -> Self) -> Self {
        match self.0 {
            Bound::AtMost(extent) => derive(extent),
            Bound::Unknown => self,
        }
    }

    pub(in crate::eval) fn with(
        self,
        other: Self,
        derive: impl FnOnce(Extent, Extent) -> Self,
    ) -> Self {
        self.and_then(|extent| other.and_then(|other_extent| derive(extent, other_extent)))
    }

    /// An unknown size is charged one cell, so a spent budget refuses the
    /// formula unevaluated; the rest is charged once the result is there.
    pub(in crate::eval) const fn cells_to_charge(self) -> usize {
        match self.0 {
            Bound::AtMost(Extent { rows, columns }) => rows * columns,
            Bound::Unknown => 1,
        }
    }

    pub(in crate::eval) const fn holds(self, rows: usize, columns: usize) -> bool {
        match self.0 {
            Bound::AtMost(extent) => rows <= extent.rows && columns <= extent.columns,
            Bound::Unknown => true,
        }
    }
}
