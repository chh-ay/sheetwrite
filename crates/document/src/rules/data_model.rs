//! Tables on sheets aren't objects yet. Until they are, the engine checks that
//! the tables and columns named here exist.

use super::names::{check_names, folded, NamedObject};
use super::other_than_changed;
use crate::data_model::Relationship;
use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;
use crate::repeats::first_repeat;
use crate::sorted_positions::sorted_positions;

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

    check_model_names(objects, previous)?;

    if is_concerned(ObjectType::Relationship) {
        check_relationships(objects, previous)?;
    }

    Ok(())
}

/// A formula writes a measure as `[Name]` and a column as `Table[Name]`, or
/// also `[Name]` in its own table. So a measure shares its name with neither.
fn check_model_names(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let mut measures = Vec::new();
    let mut columns = Vec::new();
    let mut in_tables = Vec::new();
    let mut stored_tables = Vec::new();

    for (_, object) in objects.of_types(&MODEL_TYPES) {
        let named = |table_id, name| NamedObject {
            table_id,
            name: folded(name),
            scope: &ObjectScope::Workbook,
            object,
        };

        if let Some(OnDemandObject::Measure(measure)) = object.on_demand() {
            measures.push(named(None, measure.name.as_str()));
        } else if let Some(OnDemandObject::CalculatedColumn(column)) = object.on_demand() {
            let name = column.name.as_str();
            columns.push(named(None, name));
            in_tables.push(named(Some(&column.table_id), name));
        } else if let Some(OnDemandObject::Hierarchy(hierarchy)) = object.on_demand() {
            in_tables.push(named(Some(&hierarchy.table_id), hierarchy.name.as_str()));
        } else if let Some(OnDemandObject::StoredTable(table)) = object.on_demand() {
            stored_tables.push(named(None, table.name.as_str()));
        } else {
            // Relationships and date tables have no name.
        }
    }

    for named in [&measures, &in_tables, &stored_tables] {
        check_names(named, previous)?;
    }

    // Columns of two tables can have the same name, so this isn't one list.
    let by_name = sorted_positions(columns.len(), &|one, other| {
        columns[one].name.cmp(&columns[other].name)
    });
    for measure in &measures {
        let found = by_name.binary_search_by(|&column| columns[column].name.cmp(&measure.name));
        if let Ok(position) = found {
            let column = columns[by_name[position]].key();
            let in_the_way = other_than_changed(previous, column, measure.key());
            return Err(ObjectRefusal::NameTaken(in_the_way));
        }
    }

    Ok(())
}

fn check_relationships(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let key_of = |relationship: &Relationship| ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::Relationship,
        id: relationship.id.clone(),
    };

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
