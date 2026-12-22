//! The engine checks that the tables and columns named here exist.

use std::collections::BTreeMap;

use super::names::NamesInUse;
use super::{other_than_changed, workbook_key};
use crate::data_model::Relationship;
use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;
use crate::text_rules::folded;

const MODEL_TYPES: [ObjectType; 6] = [
    ObjectType::Relationship,
    ObjectType::Measure,
    ObjectType::CalculatedColumn,
    ObjectType::DateTable,
    ObjectType::Hierarchy,
    ObjectType::StoredTable,
];

const COUNT_MAX: usize = 1_024;

pub(crate) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let is_concerned = |object_type| {
        previous
            .iter()
            .any(|(key, _)| key.object_type == object_type)
    };

    if !MODEL_TYPES.into_iter().any(is_concerned) {
        return Ok(());
    }

    for object_type in MODEL_TYPES {
        if objects.iter(&ObjectScope::Workbook, object_type).count() > COUNT_MAX {
            return Err(ObjectRefusal::TooMany(object_type));
        }
    }

    check_names(objects, previous)?;

    if is_concerned(ObjectType::Relationship) {
        check_relationships(objects, previous)?;
    }

    Ok(())
}

/// A formula writes a measure as `[Name]` and a column as `Table[Name]`, or
/// also `[Name]` in its own table. So a measure shares its name with neither.
fn check_names(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let mut measures = NamesInUse::new(previous);
    let mut column_names = BTreeMap::new();
    let mut in_table = NamesInUse::new(previous);
    let mut stored_tables = NamesInUse::new(previous);

    for object in MODEL_TYPES
        .into_iter()
        .flat_map(|object_type| objects.iter(&ObjectScope::Workbook, object_type))
    {
        let key = || workbook_key(object);
        match object {
            DocumentObject::Measure(measure) => {
                measures.add(folded(measure.name.as_str()), key())?;
            }
            DocumentObject::CalculatedColumn(column) => {
                let name = folded(column.name.as_str());
                column_names.insert(name.clone(), key());
                in_table.add((column.table_id.clone(), name), key())?;
            }
            DocumentObject::Hierarchy(hierarchy) => {
                let name = folded(hierarchy.name.as_str());
                in_table.add((hierarchy.table_id.clone(), name), key())?;
            }
            DocumentObject::StoredTable(table) => {
                stored_tables.add(folded(table.name.as_str()), key())?;
            }
            DocumentObject::Relationship(_)
            | DocumentObject::DateTable(_)
            | DocumentObject::SavedQuery(_)
            | DocumentObject::Note(_)
            | DocumentObject::Link(_)
            | DocumentObject::Merge(_)
            | DocumentObject::ProtectedRange(_)
            | DocumentObject::ValidationRule(_)
            | DocumentObject::ConditionalFormat(_)
            | DocumentObject::Table(_)
            | DocumentObject::DefinedName(_) => {}
        }
    }

    for (name, column_key) in column_names {
        measures.check_free(&name, &column_key)?;
    }

    Ok(())
}

fn check_relationships(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let mut by_columns = BTreeMap::new();
    let mut active_by_tables = BTreeMap::new();
    let mut paths = TablePaths::default();

    let all = objects
        .iter(&ObjectScope::Workbook, ObjectType::Relationship)
        .filter_map(|object| {
            let DocumentObject::Relationship(relationship) = object else {
                return None;
            };

            Some((relationship, workbook_key(object)))
        });

    // The ones that were there first: a cycle is then closed by a changed one.
    let (new, old): (Vec<_>, Vec<_>) = all.partition(|(_, key)| previous.0.contains_key(key));

    for (relationship, key) in old.into_iter().chain(new) {
        let Relationship {
            foreign_key,
            primary_key,
            is_inactive,
            ..
        } = relationship;
        if foreign_key.table_id == primary_key.table_id {
            return Err(ObjectRefusal::RelatesTableToItself(key));
        }

        if let Some(other) = by_columns.insert((foreign_key, primary_key), key.clone()) {
            return Err(ObjectRefusal::ColumnsAlreadyRelated(other_than_changed(
                previous, other, key,
            )));
        }

        if *is_inactive {
            continue;
        }

        let (foreign, primary) = (&foreign_key.table_id, &primary_key.table_id);
        let tables = (foreign.min(primary), foreign.max(primary));
        if let Some(other) = active_by_tables.insert(tables, key.clone()) {
            return Err(ObjectRefusal::TablesAlreadyRelated(other_than_changed(
                previous, other, key,
            )));
        }

        if !paths.connect(foreign, primary) {
            return Err(ObjectRefusal::ClosesRelationshipCycle(key));
        }
    }

    Ok(())
}

/// Which tables a filter can reach from each other, over any number of
/// relationships and in either direction.
#[derive(Default)]
struct TablePaths<'a> {
    /// A table that leads to the one standing for its whole group.
    towards_group: BTreeMap<&'a ObjectId, &'a ObjectId>,
}

impl<'a> TablePaths<'a> {
    /// `false` when a path between the two exists already.
    fn connect(&mut self, one: &'a ObjectId, other: &'a ObjectId) -> bool {
        let (group, other_group) = (self.group_of(one), self.group_of(other));
        if group == other_group {
            return false;
        }

        self.towards_group.insert(group, other_group);
        true
    }

    fn group_of(&mut self, table: &'a ObjectId) -> &'a ObjectId {
        let mut group = table;
        while let Some(next) = self.towards_group.get(group) {
            group = next;
        }

        // The next search for this table takes one step.
        if group != table {
            self.towards_group.insert(table, group);
        }

        group
    }
}

#[cfg(test)]
mod tests;
