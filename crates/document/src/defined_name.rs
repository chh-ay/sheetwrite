use sheetwrite_base::Axis;

use crate::areas::Areas;
use crate::formula::{Formula, FormulaChange};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, OwnFormulas, WithoutMissingSheets};
use crate::record::{checked_text, one_of, record};
use crate::sheet_area::SheetArea;
use crate::short_text::ShortText;
use crate::tabs::Tabs;
use crate::text_rules::is_within;

const NAME_UNITS_MAX: usize = 255;
const BROKEN: &str = "=#REF!";

checked_text! {
    /// Any name that Excel takes.
    NameText: is_name
}

one_of! {
    NameTarget {
        Cells(SheetArea) = "cells",
        /// Written for A1: used in C5, a name for `=Data!B2` reads `Data!D6`.
        Formula(Formula) = "formula",
    }
}

record! {
    /// On a sheet, it hides the name of the workbook that is spelled the same.
    DefinedName changed by field {
        id: ObjectId = "id",
        name: NameText = "name",
        target: NameTarget = "target",
        comment: Option<ShortText> = "comment",
        /// Left out of the list of names. Formulas can use it.
        is_hidden: bool = "hidden",
    }
}

/// What a file says about a name besides its target.
#[derive(Clone, Debug, Default)]
pub struct NameNotes {
    pub comment: Option<ShortText>,
    pub is_hidden: bool,
}

impl NameTarget {
    /// Not a formula that can be checked, but the one that Excel leaves too.
    fn broken() -> Option<Self> {
        Formula::new(BROKEN).map(Self::Formula)
    }

    pub(crate) const fn cells(&self) -> Option<&SheetArea> {
        match self {
            Self::Cells(cells) => Some(cells),
            Self::Formula(_) => None,
        }
    }

    /// `None` for a broken name too: it must stay usable without the code that reads formulas.
    pub(crate) fn formula_that_moves(&self) -> Option<&Formula> {
        match self {
            Self::Formula(formula) if formula.as_str() != BROKEN => Some(formula),
            Self::Formula(_) | Self::Cells(_) => None,
        }
    }
}

impl FollowsCells for DefinedName {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        let NameTarget::Cells(cells) = &self.target else {
            return WithoutMissingSheets::Same;
        };
        if tabs.tab(&cells.sheet_id).is_some() {
            return WithoutMissingSheets::Same;
        }

        NameTarget::broken().map_or(WithoutMissingSheets::Same, |target| {
            WithoutMissingSheets::Changed(Self {
                target,
                ..self.clone()
            })
        })
    }

    fn after_move(&self, _scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let NameTarget::Cells(cells) = &self.target else {
            return AfterMove::Same;
        };

        let after = moved
            .follow_reference(cells)
            .map(NameTarget::Cells)
            .or_else(NameTarget::broken);
        let is_same = after.as_ref() == Some(&self.target);

        if is_same {
            AfterMove::Same
        } else {
            AfterMove::Changed {
                on_own_sheet: after.map(|target| Self {
                    target,
                    ..self.clone()
                }),
                on_target_sheet: None,
            }
        }
    }
}

impl OwnFormulas for DefinedName {
    const CHANGED_TOGETHER: &'static [&'static str] = &[];

    fn rule_areas(&self) -> Option<&Areas> {
        None
    }

    fn with_formulas(&self, _areas: Option<Areas>, change: &mut FormulaChange<'_>) -> Option<Self> {
        self.target.formula_that_moves().map(|formula| Self {
            target: NameTarget::Formula(change(formula)),
            ..self.clone()
        })
    }
}

/// Recorded in Excel 16.0 (build 20625).
fn is_name(name: &str) -> bool {
    let is_word = |character: char| sheetwrite_base::is_in_name(character) || character == '_';
    let mut characters = name.chars();
    let starts_well = characters
        .next()
        .is_some_and(|first| sheetwrite_base::starts_name(first) || matches!(first, '_' | '\\'));
    let is_escape = name.starts_with('\\') && name.chars().count() == 2;

    starts_well
        && !is_escape
        && characters.all(|character| is_word(character) || matches!(character, '.' | '\\' | '?'))
        && is_within(name, NAME_UNITS_MAX)
        && !name.to_ascii_lowercase().starts_with("_xlnm.")
        && !["true", "false"].contains(&name.to_ascii_lowercase().as_str())
        && !is_cell_with_letters(name)
        && !is_cell_with_numbers(name)
}

/// `XFD1048576`, but not `XFE1`.
fn is_cell_with_letters(name: &str) -> bool {
    let digits_start = name
        .find(|character: char| character.is_ascii_digit())
        .unwrap_or(name.len());
    let (letters, digits) = name.split_at(digits_start);
    if !(1..=3).contains(&letters.len()) || !letters.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return false;
    }

    let column = letters.bytes().fold(0, |count, letter| {
        count * 26 + u32::from(letter.to_ascii_uppercase() - b'A') + 1
    });

    column <= Axis::Column.length() && is_line_number(digits, Axis::Row)
}

/// `R2C3`, `RC`, `R2` or `C`.
fn is_cell_with_numbers(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let (row, column) = match (lower.strip_prefix('r'), lower.strip_prefix('c')) {
        (Some(rest), _) => rest.split_once('c').unwrap_or((rest, "")),
        (None, Some(column)) => ("", column),
        (None, None) => return false,
    };

    let can_be = |digits: &str, axis| digits.is_empty() || is_line_number(digits, axis);
    can_be(row, Axis::Row) && can_be(column, Axis::Column)
}

fn is_line_number(digits: &str, axis: Axis) -> bool {
    !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && digits
            .parse()
            .is_ok_and(|number: u32| (1..=axis.length()).contains(&number))
}

#[cfg(test)]
mod tests;
