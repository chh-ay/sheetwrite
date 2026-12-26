//! What the rules of a sheet do to each other when cells move.

use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;

use super::moved_formulas::rule_written_for;
use super::Document;
use crate::address::areas::Areas;
use crate::cells::formula::FormulaReferences;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::shared::SharedObject;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::record::sorted_positions::sorted_positions;
use crate::record::ObjectWriter;

struct RuleText {
    key: ObjectKey,
    /// The rule without its id and cells.
    text: String,
}

impl Document {
    /// Cells cut from another sheet bring their rules. The rules of the same type
    /// that were on these cells lose them. Cells without a rule change nothing, as
    /// in Excel.
    pub(super) fn make_room_for_rules(
        &self,
        changes: &mut ObjectChanges,
        scope: &ObjectScope,
        arrivals: &[DocumentObject],
        formulas: &dyn FormulaReferences,
    ) -> Result<(), ObjectRefusal> {
        for arrival in arrivals {
            let Some(taken) = arrival.rule_areas() else {
                continue;
            };

            let object_type = arrival.object_type();
            for key in self.keys_after(changes, scope, object_type) {
                self.take_cells(changes, key, taken, formulas)?;
            }
        }

        Ok(())
    }

    fn take_cells(
        &self,
        changes: &mut ObjectChanges,
        key: ObjectKey,
        taken: &Areas,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), ObjectRefusal> {
        let rule = self.object_after(changes, &key);
        let after = rule.map_or(Ok(None), |before| {
            without_cells(before, taken, &key, formulas)
        })?;
        if let Some(rest) = after {
            changes.insert(key, rest.on_own_cells.map(SharedObject::from));
        }

        Ok(())
    }

    /// Rules that differ only in their cells become one, so a sheet doesn't get
    /// more rules with every edit that cuts one apart. Only rules that this edit
    /// changed are joined with others.
    pub(super) fn join_equal_rules(
        &self,
        changes: &mut ObjectChanges,
        formulas: &dyn FormulaReferences,
    ) {
        for object_type in [ObjectType::ValidationRule, ObjectType::ConditionalFormat] {
            let scopes: Vec<_> = changes.scopes(object_type).into_iter().cloned().collect();
            for scope in scopes {
                self.join_equal_rules_on(changes, &scope, object_type, formulas);
            }
        }
    }

    fn join_equal_rules_on(
        &self,
        changes: &mut ObjectChanges,
        scope: &ObjectScope,
        object_type: ObjectType,
        formulas: &dyn FormulaReferences,
    ) {
        let rules: Vec<_> = self
            .keys_after(changes, scope, object_type)
            .into_iter()
            .filter_map(|key| {
                let text = text_without_cells(self.object_after(changes, &key)?, formulas)?;
                Some(RuleText { key, text })
            })
            .collect();

        let part_of = |position: usize| {
            let rule = rules.get(position);
            rule.map(|text_and_key| (text_and_key.text.as_str(), &text_and_key.key))
        };
        let by_text =
            sorted_positions(rules.len(), &|one, other| part_of(one).cmp(&part_of(other)));

        let mut first: Option<&RuleText> = None;
        for rule in by_text
            .into_iter()
            .filter_map(|position| rules.get(position))
        {
            match first.filter(|equal| equal.text == rule.text) {
                Some(equal) => self.join(changes, &equal.key, &rule.key, formulas),
                None => first = Some(rule),
            }
        }
    }

    /// Does nothing when neither rule changed, or when both are on one cell.
    fn join(
        &self,
        changes: &mut ObjectChanges,
        key: &ObjectKey,
        other_key: &ObjectKey,
        formulas: &dyn FormulaReferences,
    ) {
        if changes.get(key).is_none() && changes.get(other_key).is_none() {
            return;
        }

        let rules = self
            .object_after(changes, key)
            .zip(self.object_after(changes, other_key));
        let whole = rules.and_then(|(one, other)| {
            let areas = one.rule_areas()?.joined_with(other.rule_areas()?)?;
            rule_written_for(one, areas, formulas)
        });

        if let Some(rule) = whole {
            changes.insert(key.clone(), Some(rule.into()));
            if self.objects.object(other_key).is_some() {
                changes.insert(other_key.clone(), None);
            } else {
                changes.remove(other_key);
            }
        }
    }

    /// The objects there before and the ones that the changes add. Some of them
    /// may be gone.
    fn keys_after(
        &self,
        changes: &ObjectChanges,
        scope: &ObjectScope,
        object_type: ObjectType,
    ) -> Vec<ObjectKey> {
        let before = self.objects.iter(scope, object_type);
        let mut keys: Vec<_> = before.map(|rule| ObjectKey::of(rule, scope)).collect();
        let changed = changes.keys(scope, object_type);
        keys.extend(
            changed
                .filter(|key| self.objects.object(key).is_none())
                .cloned(),
        );

        keys
    }
}

struct WithoutCells {
    /// `None` when all its cells were taken.
    on_own_cells: Option<DocumentObject>,
}

/// `None` when the rule has none of the cells.
fn without_cells(
    rule: &DocumentObject,
    taken: &Areas,
    key: &ObjectKey,
    formulas: &dyn FormulaReferences,
) -> Result<Option<WithoutCells>, ObjectRefusal> {
    let Some(areas) = rule.rule_areas().filter(|own| own.meet(taken)) else {
        return Ok(None);
    };

    let mut cells = taken.as_slice().iter();
    let left = cells.try_fold(areas.clone(), |rest, taken_area| {
        rest.replaced(|area| area.without(*taken_area))
    });

    let on_own_cells = match left {
        None => None,
        Some(rest) if rest.are_too_many() => {
            return Err(ObjectRefusal::TooManyAreas(key.clone()));
        }
        Some(rest) => {
            let written = rule_written_for(rule, rest, formulas);
            Some(written.ok_or_else(|| ObjectRefusal::FormulaTooLong(key.clone()))?)
        }
    };

    Ok(Some(WithoutCells { on_own_cells }))
}

/// The same text for two rules that differ only in id and cells: both are
/// written for A1.
fn text_without_cells(rule: &DocumentObject, formulas: &dyn FormulaReferences) -> Option<String> {
    let at_first_cell = Areas::new(vec![Area::new(CellPos::A1, CellPos::A1)])?;
    let mut plain = rule_written_for(rule, at_first_cell, formulas)?;
    plain.set_id(ObjectId::new("rule")?);

    let mut text = String::new();
    let mut writer = ObjectWriter::open(&mut text);
    plain.write_field(&mut writer, "rule");
    writer.close();

    Some(text)
}

#[cfg(test)]
mod tests;
