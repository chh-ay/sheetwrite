//! Makes an object follow an edit together with the references in its formulas.

use std::collections::BTreeMap;

use sheetwrite_base::CellPos;

use crate::areas::Areas;
use crate::formula::{Formula, FormulaChange, FormulaReferences, ReferenceFromCell};
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::{
    AfterMove, FollowsCells, MoveRefusal, MovedCells, ReadByLock, SameFormulas,
};
use crate::object::DocumentObject;
use crate::objects::ObjectReferences;
use crate::protected_range::ProtectedRange;
use crate::table::Table;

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

    if let (DocumentObject::Table(table), ObjectScope::Sheet(sheet_id)) = (object, scope) {
        return table_with_formulas(table, sheet_id, moved, &read, formulas);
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

/// The cells follow as those of a table without formulas. As in Excel, the formula of a
/// column follows like the one in the first of its cells that stays, and is written for the
/// first data cell that there is then. A total goes on to read the same cells.
fn table_with_formulas(
    before: &Table,
    sheet_id: &SheetId,
    moved: &MovedCells<'_>,
    references: &[Vec<ReferenceFromCell>],
    formulas: &dyn FormulaReferences,
) -> Result<Option<Pieces>, MoveRefusal> {
    let scope = ObjectScope::Sheet(sheet_id.clone());
    let table_after = before.after_move(&scope, moved);
    let after = without_formulas(table_after.map(|table| DocumentObject::Table(Box::new(table))))?;
    let follower = moved.follower_on(sheet_id);

    let mut left = references;
    let columns_before: BTreeMap<_, _> = before
        .columns_with_cells()
        .ok_or(MoveRefusal::TearsTable)?
        .map(|(column, cells)| {
            let (own, others) = left.split_at(column.formulas().count());
            left = others;
            (&column.id, (cells, own))
        })
        .collect();

    let written = |object: DocumentObject, is_on_target_sheet: bool| {
        let DocumentObject::Table(table) = &object else {
            return Ok(object);
        };

        let mut texts = Vec::new();
        for (column, cells) in table.columns_with_cells().ok_or(MoveRefusal::TearsTable)? {
            // An inserted column has no formula.
            let Some(&(cells_before, own)) = columns_before.get(&column.id) else {
                continue;
            };
            let same_cells = (cells_before.first(), cells.first());
            let of_column = column.formula.as_ref().map(|_| {
                moved
                    .first_cell_staying(sheet_id, cells_before, cells, is_on_target_sheet)
                    .unwrap_or(same_cells)
            });
            let places = of_column.into_iter().chain(std::iter::repeat(same_cells));

            for ((formula, read), (from, to)) in column.formulas().zip(own).zip(places) {
                let followed = follower.formula_from_new_place(from, to, is_on_target_sheet, read);
                texts.push(text_with(formula, followed, cells.first(), formulas));
            }
        }
        if texts.is_empty() {
            return Ok(object);
        }

        let mut next_text = texts.into_iter();
        with_new_formulas(&object, None, &mut |formula| {
            next_text
                .next()
                .unwrap_or_else(|| formula.as_str().to_owned())
        })
        .ok_or(MoveRefusal::FormulaTooLong)
    };

    let is_moved = after.is_some();
    let pieces = after.unwrap_or_else(|| Pieces {
        on_own_sheet: vec![DocumentObject::Table(Box::new(before.clone()))],
        on_target_sheet: Vec::new(),
    });
    let on_own_sheet = pieces.on_own_sheet.into_iter();
    let on_target_sheet = pieces.on_target_sheet.into_iter();
    let changed = Pieces {
        on_own_sheet: on_own_sheet
            .map(|object| written(object, false))
            .collect::<Result<_, _>>()?,
        on_target_sheet: on_target_sheet
            .map(|object| written(object, true))
            .collect::<Result<_, _>>()?,
    };

    let is_same = !is_moved
        && matches!(changed.on_own_sheet.as_slice(), [DocumentObject::Table(only)] if **only == *before);
    Ok((!is_same).then_some(changed))
}

/// The formula with these references in their order, as `cell` sees them. `None` is one
/// that is gone.
fn text_with(
    formula: &Formula,
    references: Vec<Option<ReferenceFromCell>>,
    cell: CellPos,
    formulas: &dyn FormulaReferences,
) -> String {
    let mut next = references.into_iter();

    formulas.with_references(formula.as_str(), &mut |_| {
        Some(next.next().flatten()?.seen_from(cell))
    })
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
        let references = references_of_next.next().into_iter().flatten().collect();
        text_with(formula, references, first_cell, formulas)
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
    unless_too_long(change, |new| object.with_formulas(areas, new))
}

fn unless_too_long(
    change: &mut FormulaText<'_>,
    visit: impl FnOnce(&mut FormulaChange<'_>) -> Option<DocumentObject>,
) -> Option<DocumentObject> {
    let mut is_too_long = false;
    let changed = visit(&mut |formula| {
        Formula::new(&change(formula)).unwrap_or_else(|| {
            is_too_long = true;
            formula.clone()
        })
    });

    changed.filter(|_| !is_too_long)
}

/// Changes the texts that the object had already as `was`, each in its place. `None` for an
/// object without formulas, or when one gets too long.
pub(super) fn with_older_formulas_changed(
    object: &DocumentObject,
    was: Option<&DocumentObject>,
    change: &dyn Fn(&str) -> String,
) -> Option<DocumentObject> {
    let mut older = was.map(|object| formulas_of(object).into_iter());
    let mut change_older = |formula: &Formula| {
        let stood_here = older
            .as_mut()
            .is_none_or(|left| left.next().as_ref() == Some(formula));
        if stood_here {
            change(formula.as_str())
        } else {
            formula.as_str().to_owned()
        }
    };
    unless_too_long(&mut change_older, |new| object.with_spellings(new))
}

/// In the order in which [`DocumentObject::with_spellings`] visits them.
fn formulas_of(object: &DocumentObject) -> Vec<Formula> {
    let mut all = Vec::new();
    object.with_spellings(&mut |formula| {
        all.push(formula.clone());
        formula.clone()
    });
    all
}

fn first_cell_of(areas: Option<&Areas>) -> CellPos {
    areas.map_or(CellPos::A1, Areas::first_cell)
}

#[cfg(test)]
mod tests;
