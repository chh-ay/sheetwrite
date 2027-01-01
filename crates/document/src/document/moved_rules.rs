//! What the rules of a sheet do to each other when cells move.

use sheetwrite_base::{Area, CellPos};

use super::moved_formulas::rule_written_for;
use super::without_cells::{without_cells, WithoutCells};
use super::Document;
use crate::areas::Areas;
use crate::formula::FormulaReferences;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::MadeBy;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::record::ObjectWriter;
use crate::sorted_positions::sorted_positions;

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
        let after = rule.map_or(Ok(WithoutCells::Same), |before| {
            without_cells(before, taken.as_slice(), &key, formulas)
        })?;
        match after {
            WithoutCells::Same => {}
            WithoutCells::Smaller(rest) => changes.insert(key, Some(SharedObject::from(rest))),
            WithoutCells::Gone => changes.insert(key, None),
        }

        Ok(())
    }

    /// Rules that differ only in their cells become one, so a sheet doesn't get
    /// more rules with every edit that cuts one apart. Only rules that this edit
    /// changed are joined with others.
    pub(super) fn join_equal_rules(
        &self,
        changes: &mut ObjectChanges,
        made_by: MadeBy,
        formulas: &dyn FormulaReferences,
    ) {
        let changed_rules = changes
            .iter()
            .filter(|(_, object)| object.is_some_and(|rule| rule.rule_areas().is_some()));
        let mut lists: Vec<_> = changed_rules
            .map(|(key, _)| (key.scope.clone(), key.object_type))
            .collect();
        lists.dedup();

        for (scope, object_type) in lists {
            self.join_equal_rules_on(changes, &scope, object_type, made_by, formulas);
        }
    }

    fn join_equal_rules_on(
        &self,
        changes: &mut ObjectChanges,
        scope: &ObjectScope,
        object_type: ObjectType,
        made_by: MadeBy,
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
                Some(equal) if self.may_join(changes, [&equal.key, &rule.key], made_by) => {
                    self.join(changes, &equal.key, &rule.key, formulas);
                }
                Some(_) => {}
                None => first = Some(rule),
            }
        }
    }

    /// Whoever goes back writes the rules as they were, so none of those may have the cells of
    /// another one. A piece that splits off on the way was joined by the edit, too.
    fn may_join(&self, changes: &ObjectChanges, keys: [&ObjectKey; 2], made_by: MadeBy) -> bool {
        keys.into_iter().any(|key| match made_by {
            MadeBy::ThisPerson | MadeBy::Peer => changes.get(key).is_some(),
            MadeBy::Undo | MadeBy::TakingBack => self.objects.object(key).is_none(),
        })
    }

    /// Does nothing when both are on one cell.
    fn join(
        &self,
        changes: &mut ObjectChanges,
        key: &ObjectKey,
        other_key: &ObjectKey,
        formulas: &dyn FormulaReferences,
    ) {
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
