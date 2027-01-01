//! Takes cells away from an object that is on areas, such as a rule.

use sheetwrite_base::Area;

use super::moved_formulas::rule_written_for;
use super::DocumentChanges;
use crate::areas::Areas;
use crate::formula::FormulaReferences;
use crate::ids::ObjectScope;
use crate::object::change::ObjectKey;
use crate::object::refusal::ObjectRefusal;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::cells_of_object;
use crate::sheet_area::SheetArea;

pub(crate) enum WithoutCells {
    /// It is on none of them.
    Same,
    Smaller(DocumentObject),
    /// It was on no others.
    Gone,
}

/// Where a validation rule is that others have set or changed.
pub(crate) struct RuledCells {
    pub(crate) rule: ObjectKey,
    pub(crate) cells: Vec<SheetArea>,
}

impl DocumentChanges {
    /// Where the object is afterwards, if these changes decide it. Empty when they remove it.
    pub(crate) fn place_of(&self, key: &ObjectKey) -> Option<Vec<SheetArea>> {
        let mut patches = self.patches.iter();
        if let Some(patch) = patches.find(|patch| patch.key() == *key && patch.has_its_place()) {
            return Some(cells_of_object(key, patch.whole()));
        }
        let after = self.objects.get(key)?;
        let cells = after.as_ref().map(|object| cells_of_object(key, object));
        Some(cells.unwrap_or_default())
    }

    /// Leaves cells out of the validation rules that it puts somewhere, because others have set
    /// another one there: a cell has at most one. Returns the cells.
    pub(crate) fn leave_out_ruled_cells(
        &mut self,
        ruled: &[RuledCells],
        formulas: &dyn FormulaReferences,
    ) -> Result<Vec<SheetArea>, ObjectRefusal> {
        let mut left_out = Vec::new();
        let mut rest_of = |key: &ObjectKey, rule: &DocumentObject| {
            let taken = ruled_cells_of(key, rule, ruled);
            let areas: Vec<Area> = taken.iter().map(|cells| cells.area).collect();
            left_out.extend(taken);
            without_cells(rule, &areas, key, formulas)
        };

        let rules = self.objects.iter().filter_map(|(key, rule)| {
            let is_rule = key.object_type == ObjectType::ValidationRule;
            Some((key.clone(), rule.filter(|_| is_rule)?.clone()))
        });
        for (key, rule) in rules.collect::<Vec<_>>() {
            match rest_of(&key, &rule)? {
                WithoutCells::Same => {}
                WithoutCells::Smaller(rest) => {
                    self.objects.insert(key, Some(SharedObject::from(rest)));
                }
                WithoutCells::Gone => self.objects.remove(&key),
            }
        }

        let mut patches = Vec::with_capacity(self.patches.len());
        for patch in std::mem::take(&mut self.patches) {
            let key = patch.key();
            let is_placed_rule =
                key.object_type == ObjectType::ValidationRule && patch.has_its_place();
            if !is_placed_rule {
                patches.push(patch);
                continue;
            }
            match rest_of(&key, patch.whole())? {
                WithoutCells::Same => patches.push(patch),
                WithoutCells::Smaller(rest) => patches.push(patch.moved_to(rest)),
                WithoutCells::Gone => {}
            }
        }
        self.patches = patches;

        Ok(left_out)
    }
}

fn ruled_cells_of(key: &ObjectKey, rule: &DocumentObject, ruled: &[RuledCells]) -> Vec<SheetArea> {
    let (ObjectScope::Sheet(sheet), Some(own)) = (&key.scope, areas_of(rule)) else {
        return Vec::new();
    };

    let others = ruled.iter().filter(|other| other.rule != *key);
    let on_sheet = others
        .flat_map(|other| &other.cells)
        .filter(|cells| cells.sheet_id == *sheet);
    let met = on_sheet.flat_map(|cells| {
        let areas = own.as_slice().iter();
        areas.filter_map(|area| area.intersection(cells.area))
    });
    met.map(|area| SheetArea {
        sheet_id: sheet.clone(),
        area,
    })
    .collect()
}

/// A formula of a rule is written again when another cell is the first one.
pub(crate) fn without_cells(
    object: &DocumentObject,
    taken: &[Area],
    key: &ObjectKey,
    formulas: &dyn FormulaReferences,
) -> Result<WithoutCells, ObjectRefusal> {
    if let DocumentObject::Merge(merge) = object {
        return merge_without_cells(merge.area.area(), taken, key);
    }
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

/// Merged cells come apart as a whole or not at all.
fn merge_without_cells(
    merged: Area,
    taken: &[Area],
    key: &ObjectKey,
) -> Result<WithoutCells, ObjectRefusal> {
    if !taken.iter().any(|area| area.intersects(merged)) {
        Ok(WithoutCells::Same)
    } else if merged.without_all(taken).is_empty() {
        Ok(WithoutCells::Gone)
    } else {
        Err(ObjectRefusal::TearsMerge(key.clone()))
    }
}

fn areas_of(object: &DocumentObject) -> Option<&Areas> {
    if let DocumentObject::Link(link) = object {
        Some(&link.areas)
    } else {
        object.rule_areas()
    }
}
