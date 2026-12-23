//! One read of a defined name: what the name stands for in the formula being
//! read, and the guard that ends a loop of names.

use std::cell::Cell;

use super::{FormulaCell, NameEntry};
use crate::calc::{translate_name_refs, Ast};
use crate::eval::place::read_shifted;
use crate::types::{CellRange, FormulaError};

/// What a defined name stands for in the formula being read.
pub(super) enum NameView<'a> {
    /// No definition for the formula's sheet: `#NAME?`.
    Undefined,
    /// A name met again inside its own formula, which reads as undefined too.
    Itself,
    /// A name of a linked workbook that the link does not hold: `#REF!`, as
    /// in Excel.
    Linked,
    /// The formulas around this name nest past [`super::NESTED_LEVEL_LIMIT`]: `#NUM!`.
    TooDeep,
    /// A range. A name whose formula is one cell or range reference reads as
    /// one, so functions that take a reference accept it.
    Range(CellRange),
    /// The name's formula, the same for every cell that reads it. It reads
    /// unqualified references on the sheet of the formula that uses it.
    Formula(&'a Ast),
    /// The name's formula, read with its relative references moved by the
    /// reading cell's row and column.
    Shifted(&'a Ast, (u32, u32)),
    /// The name's formula placed in a copy for the cell that reads it.
    Placed(Box<Ast>),
}

/// A name whose formula a cell is reading, and what to put back when the
/// read ends: the cell that read it before, and the levels open before.
pub(super) struct FollowedName<'a> {
    pub(super) entry: &'a NameEntry,
    pub(super) followed_before: Option<FormulaCell>,
    pub(super) open_levels: &'a Cell<usize>,
    pub(super) levels_before: usize,
}

/// One read of a defined name by a formula ([`super::NameScope::read`]). While it
/// lives, a use of the name inside the name's own formula, for the same
/// cell, reads as undefined; dropping it ends that.
pub(crate) struct NameRead<'a> {
    pub(super) view: NameView<'a>,
    pub(super) followed: Option<FollowedName<'a>>,
}

impl<'a> NameRead<'a> {
    pub(super) const fn unguarded(view: NameView<'a>) -> Self {
        Self {
            view,
            followed: None,
        }
    }

    /// The name's formula: as defined, or placed in a copy for the reading
    /// cell; `None` for a range or an undefined name. A shifted formula comes
    /// as defined, so this serves walks of its shape and of the functions it
    /// calls; what reads its references goes through [`Self::with_formula`].
    pub(crate) fn formula(&self) -> Option<&Ast> {
        match &self.view {
            NameView::Formula(expression) | NameView::Shifted(expression, _) => Some(expression),
            NameView::Placed(expression) => Some(expression),
            NameView::Undefined
            | NameView::Itself
            | NameView::Linked
            | NameView::TooDeep
            | NameView::Range(_) => None,
        }
    }

    /// `read` of the name's formula with its references where the reading
    /// cell reads them: a shifted formula under its shift, a placed copy
    /// under none (it is placed already), and a formula every cell reads
    /// alike under the enclosing shift, which moves none of its references.
    /// `None` for a range or an undefined name.
    pub(crate) fn with_formula<T>(&self, read: impl FnOnce(&Ast) -> T) -> Option<T> {
        match &self.view {
            NameView::Formula(expression) => Some(read(expression)),
            NameView::Shifted(expression, shift) => Some(read_shifted(*shift, || read(expression))),
            NameView::Placed(expression) => Some(read_shifted((0, 0), || read(expression))),
            NameView::Undefined
            | NameView::Itself
            | NameView::Linked
            | NameView::TooDeep
            | NameView::Range(_) => None,
        }
    }

    /// The name's formula in a copy placed for the reading cell, for a
    /// rewrite that evaluates the copy in the name's place.
    pub(crate) fn placed_formula(&self) -> Option<Ast> {
        match &self.view {
            NameView::Formula(expression) => Some((*expression).clone()),
            NameView::Shifted(expression, (row, column)) => {
                let mut placed = (*expression).clone();
                translate_name_refs(&mut placed, *row, *column);
                Some(placed)
            }
            NameView::Placed(expression) => Some((**expression).clone()),
            NameView::Undefined
            | NameView::Itself
            | NameView::Linked
            | NameView::TooDeep
            | NameView::Range(_) => None,
        }
    }

    /// The range the name stands for, also when its formula is one
    /// reference.
    pub(crate) const fn range(&self) -> Option<CellRange> {
        match &self.view {
            NameView::Range(range) => Some(*range),
            NameView::Undefined
            | NameView::Itself
            | NameView::Linked
            | NameView::TooDeep
            | NameView::Formula(_)
            | NameView::Shifted(..)
            | NameView::Placed(_) => None,
        }
    }

    /// The error the name is: `#NAME?` when undefined, `#REF!` for a linked
    /// workbook's name the link does not hold, or `#NUM!` when names nest past
    /// [`super::NESTED_LEVEL_LIMIT`].
    pub(crate) const fn error(&self) -> Option<FormulaError> {
        match &self.view {
            NameView::Undefined | NameView::Itself => Some(FormulaError::Name),
            NameView::Linked => Some(FormulaError::Ref),
            NameView::TooDeep => Some(FormulaError::Num),
            NameView::Range(_)
            | NameView::Formula(_)
            | NameView::Shifted(..)
            | NameView::Placed(_) => None,
        }
    }

    /// The error of a name that only this chain of reads can't go into: one
    /// met again inside its own formula, or nested too deep. A copy that is
    /// evaluated outside the chain has to hold that error. Any other name
    /// reads the same there.
    pub(crate) const fn chain_error(&self) -> Option<FormulaError> {
        match &self.view {
            NameView::Itself | NameView::TooDeep => self.error(),
            NameView::Undefined
            | NameView::Linked
            | NameView::Range(_)
            | NameView::Formula(_)
            | NameView::Shifted(..)
            | NameView::Placed(_) => None,
        }
    }
}

impl Drop for NameRead<'_> {
    fn drop(&mut self) {
        if let Some(followed) = &self.followed {
            followed.entry.followed_by.set(followed.followed_before);
            followed.open_levels.set(followed.levels_before);
        }
    }
}
