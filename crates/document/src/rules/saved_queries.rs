use std::collections::{BTreeMap, BTreeSet};

use super::names::NamesInUse;
use super::{other_than_changed, workbook_key};
use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::ObjectChanges;
use crate::object::change::ObjectKey;
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;
use crate::saved_query::SavedQuery;
use crate::text_rules::folded;

const COUNT_MAX: usize = 1_024;

pub(crate) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let is_concerned = previous
        .iter()
        .any(|(key, _)| key.object_type == ObjectType::SavedQuery);
    if !is_concerned {
        return Ok(());
    }

    let queries: Vec<(&SavedQuery, ObjectKey)> = objects
        .iter(&ObjectScope::Workbook, ObjectType::SavedQuery)
        .filter_map(|object| {
            let DocumentObject::SavedQuery(query) = object else {
                return None;
            };

            Some((query, workbook_key(object)))
        })
        .collect();
    if queries.len() > COUNT_MAX {
        return Err(ObjectRefusal::TooMany(ObjectType::SavedQuery));
    }

    let mut names = NamesInUse::new(previous);
    let mut output_tables = BTreeMap::new();
    for (query, key) in &queries {
        names.add(folded(query.name.as_str()), key.clone())?;

        let Some(output) = &query.output else {
            continue;
        };

        if let Some(other) = output_tables.insert(&output.table_id, key.clone()) {
            return Err(ObjectRefusal::OutputTableTaken(other_than_changed(
                previous,
                other,
                key.clone(),
            )));
        }
    }

    check_joins(&queries)
}

/// Every query can run once all queries it joins have run.
fn check_joins(queries: &[(&SavedQuery, ObjectKey)]) -> Result<(), ObjectRefusal> {
    let mut unmet_joins: BTreeMap<&ObjectId, usize> =
        queries.iter().map(|(query, _)| (&query.id, 0)).collect();
    let mut joined_by: BTreeMap<&ObjectId, Vec<&ObjectId>> = BTreeMap::new();

    for (query, key) in queries {
        for joined in query.joined_query_ids() {
            if !unmet_joins.contains_key(joined) {
                return Err(ObjectRefusal::JoinsMissingQuery {
                    query: key.clone(),
                    missing_id: joined.clone(),
                });
            }

            joined_by.entry(joined).or_default().push(&query.id);
            *unmet_joins.entry(&query.id).or_default() += 1;
        }
    }

    let mut ready: Vec<&ObjectId> = unmet_joins
        .iter()
        .filter_map(|(id, count)| (*count == 0).then_some(*id))
        .collect();
    while let Some(id) = ready.pop() {
        unmet_joins.remove(id);
        for reader in joined_by.remove(id).unwrap_or_default() {
            let Some(count) = unmet_joins.get_mut(reader) else {
                continue;
            };

            *count -= 1;
            if *count == 0 {
                ready.push(reader);
            }
        }
    }

    // What is left waits for a cycle or is in one. Following the joins ends in it.
    let waiting: BTreeMap<_, _> = queries
        .iter()
        .filter(|(query, _)| unmet_joins.contains_key(&query.id))
        .map(|(query, key)| (&query.id, (*query, key)))
        .collect();
    let mut followed = BTreeSet::new();
    let mut current = waiting.values().next();
    while let Some((query, key)) = current {
        if !followed.insert(&query.id) {
            return Err(ObjectRefusal::JoinsItself((*key).clone()));
        }

        current = query.joined_query_ids().find_map(|id| waiting.get(id));
    }

    Ok(())
}

#[cfg(test)]
mod tests;
