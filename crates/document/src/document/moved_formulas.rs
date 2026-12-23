//! Makes an object follow an edit together with the references in its formulas.

use sheetwrite_base::CellPos;

use crate::areas::Areas;
use crate::formula::{Formula, FormulaReferences};
use crate::ids::ObjectScope;
use crate::moved_cells::{AfterMove, MoveRefusal, MovedCells, SameFormulas};
use crate::object::DocumentObject;

/// The new text of a formula.
type FormulaText<'c> = dyn FnMut(&Formula) -> String + 'c;

/// What an edit makes of one object: usually one piece, none if it goes.
#[derive(Default)]
pub(super) struct Pieces {
    pub(super) on_own_sheet: Vec<DocumentObject>,
    pub(super) on_target_sheet: Vec<DocumentObject>,
}

/// `None` when the edit leaves the object as it is.
pub(super) fn pieces_after_move(
    object: &DocumentObject,
    scope: &ObjectScope,
    moved: &MovedCells<'_>,
    formulas: &dyn FormulaReferences,
) -> Result<Option<Pieces>, MoveRefusal> {
    let first_cell = first_cell_of(object.rule_areas());
    let mut references = Vec::new();
    let with_formulas = object.with_formulas(None, &mut |formula| {
        references.push(formulas.references_from(formula, first_cell));
        formula.clone()
    });
    if with_formulas.is_none() {
        return without_formulas(object.after_move(scope, moved));
    }

    let after = moved.formulas_after_edit(scope, object.rule_areas(), references)?;
    let Some(groups) = after else {
        return Ok(None);
    };

    let mut pieces = Pieces::default();
    for same in groups {
        let is_on_target_sheet = same.is_on_target_sheet;
        let piece = piece_of(object, same, formulas)?;
        if is_on_target_sheet {
            pieces.on_target_sheet.push(piece);
        } else {
            pieces.on_own_sheet.push(piece);
        }
    }

    let is_same = pieces.on_target_sheet.is_empty()
        && matches!(pieces.on_own_sheet.as_slice(), [only] if only == object);
    Ok((!is_same).then_some(pieces))
}

fn without_formulas(after: AfterMove<DocumentObject>) -> Result<Option<Pieces>, MoveRefusal> {
    match after {
        AfterMove::Same => Ok(None),
        AfterMove::Changed {
            on_own_sheet,
            on_target_sheet,
        } => Ok(Some(Pieces {
            on_own_sheet: on_own_sheet.into_iter().collect(),
            on_target_sheet: on_target_sheet.into_iter().collect(),
        })),
        AfterMove::Refused(refusal) => Err(refusal),
    }
}

fn piece_of(
    object: &DocumentObject,
    same: SameFormulas,
    formulas: &dyn FormulaReferences,
) -> Result<DocumentObject, MoveRefusal> {
    let areas = Areas::of_pieces(same.areas);
    if areas.as_ref().is_some_and(Areas::are_too_many) {
        return Err(MoveRefusal::TooManyAreas);
    }

    let first_cell = first_cell_of(areas.as_ref());
    let mut references_of_next = same.references.into_iter();
    let piece = with_new_formulas(object, areas, &mut |formula| {
        let mut references = references_of_next.next().into_iter().flatten();

        formulas.with_references(formula.as_str(), &mut |_| {
            let after = references.next().flatten()?;
            Some(after.seen_from(first_cell))
        })
    });

    piece.ok_or(MoveRefusal::FormulaTooLong)
}

/// The same rule on other cells; `None` when a formula gets too long.
pub(super) fn rule_written_for(
    rule: &DocumentObject,
    areas: Areas,
    formulas: &dyn FormulaReferences,
) -> Option<DocumentObject> {
    let from = first_cell_of(rule.rule_areas());
    let to = areas.first_cell();

    with_new_formulas(rule, Some(areas), &mut |formula| {
        formulas.formula_in(formula, from, to)
    })
}

/// `None` for an object without formulas, or when one gets too long.
pub(super) fn with_new_formulas(
    object: &DocumentObject,
    areas: Option<Areas>,
    change: &mut FormulaText<'_>,
) -> Option<DocumentObject> {
    let mut is_too_long = false;
    let changed = object.with_formulas(areas, &mut |formula| {
        Formula::new(&change(formula)).unwrap_or_else(|| {
            is_too_long = true;
            formula.clone()
        })
    });

    changed.filter(|_| !is_too_long)
}

fn first_cell_of(areas: Option<&Areas>) -> CellPos {
    areas.map_or(CellPos::A1, Areas::first_cell)
}

#[cfg(test)]
mod tests;
