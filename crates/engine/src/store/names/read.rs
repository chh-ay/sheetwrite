use std::cell::Cell;

use super::{FormulaCell, NameEntry};
use crate::calc::{translate_name_refs, Ast};
use crate::eval::place::read_shifted;
use crate::types::{CellRange, FormulaError};

pub(super) enum NameView<'a> {
    /// No definition for the formula's sheet: `#NAME?`.
    Undefined,
    /// Met again inside its own formula, which reads as undefined too.
    Itself,
    /// Of a linked workbook that does not hold it: `#REF!`, as in Excel.
    Linked,
    /// Past [`super::NESTED_LEVEL_LIMIT`]: `#NUM!`.
    TooDeep,
    /// Also a name whose formula is one cell or range reference, so functions that take a reference
    /// accept it.
    Range(CellRange),
    /// The same for every cell. It reads unqualified references on the sheet of the formula that
    /// uses it.
    Formula(&'a Ast),
    /// With its relative references moved by the reading cell's row and column.
    Shifted(&'a Ast, (u32, u32)),
    /// A copy placed for the cell that reads it.
    Placed(Box<Ast>),
}

/// With what to put back when the read ends: the cell that read it before, and the levels open
/// before.
pub(super) struct FollowedName<'a> {
    pub(super) entry: &'a NameEntry,
    pub(super) followed_before: Option<FormulaCell>,
    pub(super) open_levels: &'a Cell<usize>,
    pub(super) levels_before: usize,
}

/// See [`super::NameScope::read`]. While it lives, a use of the name inside its own formula, for
/// the same cell, reads as undefined.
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

    /// `None` for a range or an undefined name. A shifted formula comes as defined, so this serves
    /// walks of its shape and of the functions it calls; what reads its references goes through
    /// [`Self::with_formula`].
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

    /// A shifted formula is read under its shift, a placed copy under none, and a formula every
    /// cell reads alike under the enclosing shift, which moves none of its references. `None` for a
    /// range or an undefined name.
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

    /// For a rewrite that evaluates the copy in the name's place.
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

    /// Also when its formula is one reference.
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

    /// For a name met again inside its own formula, or nested too deep: only this chain of reads
    /// can't go into it, so a copy that is evaluated outside the chain has to hold the error.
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
