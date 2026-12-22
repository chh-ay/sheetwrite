use sheetwrite_base::Axis;

use crate::areas::Areas;
use crate::formula::{Formula, FormulaReferences};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, HoldsFormulas, MoveRefusal, MovedCells, Pieces};
use crate::record::{checked_text, one_of, record};
use crate::sheet_area::SheetArea;
use crate::text_rules::is_within;

const NAME_UNITS_MAX: usize = 255;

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
    DefinedName {
        id: ObjectId = "id",
        name: NameText = "name",
        target: NameTarget = "target",
    }
}

impl NameTarget {
    /// Not a formula that can be checked, but the one that Excel leaves too.
    fn broken() -> Option<Self> {
        Formula::new("=#REF!").map(Self::Formula)
    }
}

impl FollowsCells for DefinedName {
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

    fn pieces_after_move(
        &self,
        scope: &ObjectScope,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<Option<Pieces<Self>>, MoveRefusal> {
        match self.target {
            NameTarget::Cells(_) => self.after_move(scope, moved).into_pieces(),
            NameTarget::Formula(_) => moved.follow_formulas(scope, self, formulas),
        }
    }

    fn with_formulas(&self, change: &mut dyn FnMut(&Formula) -> Formula) -> Option<Self> {
        Some(self.with(None, change))
    }
}

impl HoldsFormulas for DefinedName {
    fn areas(&self) -> Option<&Areas> {
        None
    }

    fn with(&self, _areas: Option<Areas>, change: &mut dyn FnMut(&Formula) -> Formula) -> Self {
        let target = match &self.target {
            NameTarget::Cells(cells) => NameTarget::Cells(cells.clone()),
            NameTarget::Formula(formula) => NameTarget::Formula(change(formula)),
        };

        Self {
            target,
            ..self.clone()
        }
    }
}

/// Recorded in Excel 16.0 (build 20625).
fn is_name(name: &str) -> bool {
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let mut characters = name.chars();
    let starts_well = characters
        .next()
        .is_some_and(|first| first.is_alphabetic() || matches!(first, '_' | '\\'));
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
