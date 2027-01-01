//! Makes an object follow an edit together with the references in its formulas.

use sheetwrite_base::CellPos;

use crate::areas::Areas;
use crate::formula::{Formula, FormulaReferences, ReferenceFromCell};
use crate::ids::ObjectScope;
use crate::moved_cells::{AfterMove, MoveRefusal, MovedCells, ReadByLock, SameFormulas};
use crate::object::DocumentObject;
use crate::objects::ObjectReferences;
use crate::protected_range::ProtectedRange;

/// The new text of a formula.
type FormulaText<'c> = dyn FnMut(&Formula) -> String + 'c;

/// What an edit makes of one object: usually one piece, none if it goes.
#[derive(Default)]
pub(crate) struct Pieces {
    pub(crate) on_own_sheet: Vec<DocumentObject>,
    pub(super) on_target_sheet: Vec<DocumentObject>,
}

impl Pieces {
    pub(crate) const fn only_one_on_own_sheet(&self) -> Option<&DocumentObject> {
        match (
            self.on_own_sheet.as_slice(),
            self.on_target_sheet.as_slice(),
        ) {
            ([only], []) => Some(only),
            _ => None,
        }
    }
}

/// `None` when the edit leaves the object as it is. `references` are those of its
/// formulas, if it has any.
pub(crate) fn pieces_after_move(
    object: &DocumentObject,
    scope: &ObjectScope,
    moved: &MovedCells<'_>,
    references: ObjectReferences,
    formulas: &dyn FormulaReferences,
) -> Result<Option<Pieces>, MoveRefusal> {
    let Some(read) = references else {
        return without_formulas(object.after_move(scope, moved));
    };

    if let (DocumentObject::ProtectedRange(range), ObjectScope::Sheet(sheet_id)) = (object, scope) {
        if let Some(lock) = &range.locked_when {
            let after = moved.read_by_lock_after_edit(sheet_id, &range.areas, &read)?;
            return locked_range_after_move(
                range,
                lock,
                after,
                moved.follow_protected(scope, &range.areas),
                formulas,
            );
        }
    }

    let after = moved.formulas_after_edit(scope, object.rule_areas(), &read)?;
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

/// The areas follow as those of a range without a lock, and the lock is written
/// again for the cell that is the first one then.
fn locked_range_after_move(
    range: &ProtectedRange,
    lock: &Formula,
    read: ReadByLock,
    cells_after: AfterMove<Areas>,
    formulas: &dyn FormulaReferences,
) -> Result<Option<Pieces>, MoveRefusal> {
    let (own_areas, target_areas) = match cells_after {
        AfterMove::Same => (Some(range.areas.clone()), None),
        AfterMove::Changed {
            on_own_sheet,
            on_target_sheet,
        } => (on_own_sheet, on_target_sheet),
        AfterMove::Refused(refusal) => return Err(refusal),
    };

    let piece = |areas: Option<Areas>, references: Vec<ReferenceFromCell>| {
        areas
            .map(|cells| {
                let first_cell = cells.first_cell();
                let mut next = references.into_iter();
                let text = formulas.with_references(lock.as_str(), &mut |_| {
                    next.next().map(|reference| reference.seen_from(first_cell))
                });
                let written = Formula::new(&text).ok_or(MoveRefusal::FormulaTooLong)?;
                Ok(DocumentObject::ProtectedRange(
                    range.with_lock(cells, written),
                ))
            })
            .transpose()
    };
    let on_own_sheet = piece(own_areas, read.on_own_sheet)?;
    let on_target_sheet = piece(target_areas, read.on_target_sheet)?;

    let is_same = on_target_sheet.is_none()
        && matches!(&on_own_sheet, Some(DocumentObject::ProtectedRange(after)) if after == range);
    Ok((!is_same).then(|| Pieces {
        on_own_sheet: on_own_sheet.into_iter().collect(),
        on_target_sheet: on_target_sheet.into_iter().collect(),
    }))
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
