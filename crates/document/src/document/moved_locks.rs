//! Makes a protected range follow an edit together with its lock. It isn't loaded on
//! demand like the rules: other people's edits move a lock from the start.

use crate::areas::Areas;
use crate::formula::{Formula, FormulaReferences, ReferenceFromCell};
use crate::ids::ObjectScope;
use crate::moved_cells::{AfterMove, MoveRefusal, MovedCells};
use crate::object::DocumentObject;
use crate::protected_range::ProtectedRange;

/// Where an object goes that is resident, with its formula if it has one.
pub(super) fn resident_after_move(
    object: &DocumentObject,
    scope: &ObjectScope,
    moved: &MovedCells<'_>,
    formulas: &dyn FormulaReferences,
) -> AfterMove<DocumentObject> {
    let DocumentObject::ProtectedRange(range) = object else {
        return object.after_move(scope, moved);
    };
    let Some(lock) = &range.locked_when else {
        return object.after_move(scope, moved);
    };

    match locked_range_after_move(range, lock, scope, moved, formulas) {
        Err(refusal) => AfterMove::Refused(refusal),
        Ok([Some(own), None]) if own == *range => AfterMove::Same,
        Ok([on_own_sheet, on_target_sheet]) => AfterMove::Changed {
            on_own_sheet: on_own_sheet.map(DocumentObject::ProtectedRange),
            on_target_sheet: on_target_sheet.map(DocumentObject::ProtectedRange),
        },
    }
}

/// The part on its own sheet and the part on the target sheet.
type Parts = [Option<ProtectedRange>; 2];

/// The areas follow as those
/// of a range without a lock, and the lock is written again for the cell that is the
/// first one then.
fn locked_range_after_move(
    range: &ProtectedRange,
    lock: &Formula,
    scope: &ObjectScope,
    moved: &MovedCells<'_>,
    formulas: &dyn FormulaReferences,
) -> Result<Parts, MoveRefusal> {
    let ObjectScope::Sheet(sheet_id) = scope else {
        return Ok([Some(range.clone()), None]);
    };
    let references = formulas.references_from(lock, range.areas.first_cell());
    let read = moved.read_by_lock_after_edit(sheet_id, &range.areas, references)?;
    let (own_areas, target_areas) = match moved.follow_areas(scope, &range.areas) {
        AfterMove::Same => (Some(range.areas.clone()), None),
        AfterMove::Changed {
            on_own_sheet,
            on_target_sheet,
        } => (on_own_sheet, on_target_sheet),
        AfterMove::Refused(refusal) => return Err(refusal),
    };

    let part = |areas: Option<Areas>, references: Vec<ReferenceFromCell>| {
        areas
            .map(|cells| {
                let first_cell = cells.first_cell();
                let mut next = references.into_iter();
                let text = formulas.with_references(lock.as_str(), &mut |_| {
                    next.next().map(|reference| reference.seen_from(first_cell))
                });
                let written = Formula::new(&text).ok_or(MoveRefusal::FormulaTooLong)?;
                Ok(range.with_lock(cells, written))
            })
            .transpose()
    };

    Ok([
        part(own_areas, read.on_own_sheet)?,
        part(target_areas, read.on_target_sheet)?,
    ])
}
