//! The engine checks that the tables and columns named here exist.

use super::names::check_names;
use crate::data_model::Relationship;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::objects::Objects;
use crate::document::on_demand_object::OnDemandObject;
use crate::record::repeats::first_repeat;
use crate::record::sorted_positions::sorted_positions;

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
        if objects.count(&ObjectScope::Workbook, object_type) > COUNT_MAX {
            return Err(ObjectRefusal::TooMany(object_type));
        }
    }

    check_names(objects, previous, &MODEL_TYPES, &|(_, one), (_, other)| {
        exclude_each_other(one, other)
    })?;

    if is_concerned(ObjectType::Relationship) {
        check_relationships(objects, previous)?;
    }

    Ok(())
}

/// A formula writes a measure as `[Name]` and a column as `Table[Name]`, or
/// also `[Name]` in its own table. So a measure shares its name with neither.
fn exclude_each_other(one: &DocumentObject, other: &DocumentObject) -> bool {
    let (Some(first), Some(second)) = (one.on_demand(), other.on_demand()) else {
        return false;
    };

    if let (Some(table), Some(other_table)) = (table_with(first), table_with(second)) {
        return table == other_table;
    }

    let is_measure = |object| matches!(object, &OnDemandObject::Measure(_));
    let is_column = |object| matches!(object, &OnDemandObject::CalculatedColumn(_));
    let is_stored_table = |object| matches!(object, &OnDemandObject::StoredTable(_));

    (is_measure(first) && (is_measure(second) || is_column(second)))
        || (is_column(first) && is_measure(second))
        || (is_stored_table(first) && is_stored_table(second))
}

/// The table whose columns and hierarchies this is one of.
const fn table_with(object: &OnDemandObject) -> Option<&ObjectId> {
    if let OnDemandObject::CalculatedColumn(column) = object {
        Some(&column.table_id)
    } else if let OnDemandObject::Hierarchy(hierarchy) = object {
        Some(&hierarchy.table_id)
    } else {
        None
    }
}

fn check_relationships(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let key_of = |relationship: &Relationship| ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::Relationship,
        id: relationship.id.clone(),
    };

    // A cycle can go through all of them, and there are at most `COUNT_MAX`.
    let mut old = Vec::new();
    let mut new = Vec::new();
    for object in objects.iter(&ObjectScope::Workbook, ObjectType::Relationship) {
        let Some(OnDemandObject::Relationship(relationship)) = object.on_demand() else {
            continue;
        };

        let key = key_of(relationship);
        if relationship.foreign_key.table_id == relationship.primary_key.table_id {
            return Err(ObjectRefusal::RelatesTableToItself(key));
        }

        let list = if previous.get(&key).is_some() {
            &mut new
        } else {
            &mut old
        };
        list.push(relationship);
    }

    // The ones that were there first: a cycle is then closed by a changed one.
    old.append(&mut new);
    let all = old;

    let columns_of = |position: usize| (&all[position].foreign_key, &all[position].primary_key);
    let same_columns = first_repeat(all.len(), &|one, other| {
        columns_of(one).cmp(&columns_of(other))
    });
    if let Some((one, _)) = same_columns {
        return Err(ObjectRefusal::ColumnsAlreadyRelated(key_of(all[one])));
    }

    let active: Vec<&Relationship> = all
        .into_iter()
        .filter(|relationship| !relationship.is_inactive)
        .collect();
    let same_tables = first_repeat(active.len(), &|one, other| {
        tables_of(active[one]).cmp(&tables_of(active[other]))
    });
    if let Some((one, _)) = same_tables {
        return Err(ObjectRefusal::TablesAlreadyRelated(key_of(active[one])));
    }

    closes_cycle(&active).map_or(Ok(()), |relationship| {
        Err(ObjectRefusal::ClosesRelationshipCycle(key_of(relationship)))
    })
}

/// In the order of their ids, whichever side they are on.
fn tables_of(relationship: &Relationship) -> [&ObjectId; 2] {
    let foreign = &relationship.foreign_key.table_id;
    let primary = &relationship.primary_key.table_id;

    if foreign < primary {
        [foreign, primary]
    } else {
        [primary, foreign]
    }
}

/// The first one between two tables that a filter can reach from each other
/// already, over any number of relationships and in either direction.
fn closes_cycle<'r>(relationships: &[&'r Relationship]) -> Option<&'r Relationship> {
    let ends: Vec<&ObjectId> = relationships.iter().copied().flat_map(tables_of).collect();
    let by_id = sorted_positions(ends.len(), &|one, other| ends[one].cmp(ends[other]));

    // Each end leads to another one of its group, or to itself.
    let mut leads_to: Vec<usize> = (0..ends.len()).collect();
    for (&one, &next) in by_id.iter().zip(by_id.iter().skip(1)) {
        if ends[one] == ends[next] {
            leads_to[next] = leads_to[one];
        }
    }

    for (position, &relationship) in relationships.iter().enumerate() {
        let one = group_of(&mut leads_to, position * 2);
        let other = group_of(&mut leads_to, position * 2 + 1);
        if one == other {
            return Some(relationship);
        }

        leads_to[one] = other;
    }

    None
}

const fn group_of(leads_to: &mut [usize], end: usize) -> usize {
    let mut group = end;
    while leads_to[group] != group {
        group = leads_to[group];
    }

    // The next search for this end takes one step.
    leads_to[end] = group;
    group
}

#[cfg(test)]
mod tests;
