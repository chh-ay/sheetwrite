use super::names::check_names;
use super::other_than_changed;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object_type::ObjectType;
use crate::document::objects::Objects;
use crate::document::on_demand_object::OnDemandObject;
use crate::query::saved_query::SavedQuery;
use crate::record::repeats::first_repeat;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let is_concerned = previous
        .iter()
        .any(|(key, _)| key.object_type == ObjectType::SavedQuery);
    if !is_concerned {
        return Ok(());
    }

    if objects.count(&ObjectScope::Workbook, ObjectType::SavedQuery) > SavedQuery::COUNT_MAX {
        return Err(ObjectRefusal::TooMany(ObjectType::SavedQuery));
    }

    check_names(objects, previous, &[ObjectType::SavedQuery], &|_, _| true)?;

    // A cycle can go through all of them, and there are at most `SavedQuery::COUNT_MAX`.
    let queries: Vec<&SavedQuery> = objects
        .iter(&ObjectScope::Workbook, ObjectType::SavedQuery)
        .filter_map(|object| {
            if let Some(OnDemandObject::SavedQuery(query)) = object.on_demand() {
                Some(query.as_ref())
            } else {
                None
            }
        })
        .collect();
    check_outputs(&queries, previous)?;
    check_joins(&queries)
}

fn key_of(query: &SavedQuery) -> ObjectKey {
    ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::SavedQuery,
        id: query.id.clone(),
    }
}

fn check_outputs(queries: &[&SavedQuery], previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let outputs: Vec<(&ObjectId, &SavedQuery)> = queries
        .iter()
        .filter_map(|query| Some((&query.output.as_ref()?.table_id, *query)))
        .collect();
    let same_table = first_repeat(outputs.len(), &|one, other| {
        outputs[one].0.cmp(outputs[other].0)
    });

    same_table.map_or(Ok(()), |(one, other)| {
        let key_at = |position: usize| key_of(outputs[position].1);
        let in_the_way = other_than_changed(previous, key_at(one), key_at(other));
        Err(ObjectRefusal::OutputTableTaken(in_the_way))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visit {
    Never,
    /// What it joins is being followed.
    Open,
    Done,
}

/// Every query can run once all queries it joins have run. `queries` are in the
/// order of their ids.
fn check_joins(queries: &[&SavedQuery]) -> Result<(), ObjectRefusal> {
    let mut joined_positions: Vec<Vec<usize>> = Vec::with_capacity(queries.len());
    for query in queries {
        let mut joined = Vec::new();
        for id in query.joined_query_ids() {
            let Ok(position) = queries.binary_search_by(|other| other.id.cmp(id)) else {
                return Err(ObjectRefusal::JoinsMissingQuery {
                    query: key_of(query),
                    missing_id: id.clone(),
                });
            };

            joined.push(position);
        }

        joined_positions.push(joined);
    }

    let mut visits = vec![Visit::Never; queries.len()];
    for start in 0..queries.len() {
        if let Some(in_cycle) = follow_joins(start, &joined_positions, &mut visits) {
            return Err(ObjectRefusal::JoinsItself(key_of(queries[in_cycle])));
        }
    }

    Ok(())
}

/// A query in a cycle that `start` leads to. A list in place of recursion,
/// because a chain can be as long as there are queries.
fn follow_joins(
    start: usize,
    joined_positions: &[Vec<usize>],
    visits: &mut [Visit],
) -> Option<usize> {
    if visits[start] != Visit::Never {
        return None;
    }

    visits[start] = Visit::Open;
    let mut path = vec![(start, 0)];
    while let Some((position, next)) = path.last_mut() {
        let Some(&joined) = joined_positions[*position].get(*next) else {
            visits[*position] = Visit::Done;
            path.pop();
            continue;
        };

        *next += 1;
        match visits[joined] {
            Visit::Open => return Some(joined),
            Visit::Done => {}
            Visit::Never => {
                visits[joined] = Visit::Open;
                path.push((joined, 0));
            }
        }
    }

    None
}

#[cfg(test)]
mod tests;
