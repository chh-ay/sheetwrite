//! Takes cells away from an object that is on areas, such as a rule.

use sheetwrite_base::Area;

use super::moved_formulas::rule_written_for;
use crate::areas::Areas;
use crate::formula::FormulaReferences;
use crate::object::change::ObjectKey;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;

pub(crate) enum WithoutCells {
    /// It is on none of them.
    Same,
    Smaller(DocumentObject),
    /// It was on no others.
    Gone,
}

/// A formula of a rule is written again when another cell is the first one.
pub(crate) fn without_cells(
    object: &DocumentObject,
    taken: &[Area],
    key: &ObjectKey,
    formulas: &dyn FormulaReferences,
) -> Result<WithoutCells, ObjectRefusal> {
    let Some(areas) = areas_of(object) else {
        return Ok(WithoutCells::Same);
    };
    let is_hit = |own: &Area| taken.iter().any(|area| area.intersects(*own));
    if !areas.as_slice().iter().any(is_hit) {
        return Ok(WithoutCells::Same);
    }

    let mut cells = taken.iter();
    let left = cells.try_fold(areas.clone(), |rest, taken_area| {
        rest.replaced(|area| area.without(*taken_area))
    });
    match left {
        None => Ok(WithoutCells::Gone),
        Some(rest) if rest.are_too_many() => Err(ObjectRefusal::TooManyAreas(key.clone())),
        Some(rest) => {
            let smaller = if let DocumentObject::Link(link) = object {
                Some(DocumentObject::Link(link.with_areas(rest)))
            } else {
                rule_written_for(object, rest, formulas)
            };
            let written = smaller.ok_or_else(|| ObjectRefusal::FormulaTooLong(key.clone()))?;
            Ok(WithoutCells::Smaller(written))
        }
    }
}

fn areas_of(object: &DocumentObject) -> Option<&Areas> {
    if let DocumentObject::Link(link) = object {
        Some(&link.areas)
    } else {
        object.rule_areas()
    }
}
