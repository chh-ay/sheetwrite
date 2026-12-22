use std::borrow::Cow;

use super::names::{check_names, NamedObject};
use crate::ids::ObjectScope;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;
use crate::pivot::PivotSource;
use crate::short_text::ShortText;
use crate::slicer::SlicerConnections;

const COUNT_ON_SHEET_MAX: usize = 100;

const SLICER_TYPES: [ObjectType; 2] = [ObjectType::Slicer, ObjectType::Timeline];

/// A slicer and a timeline differ in name from all others in the workbook, and
/// all pivots that one filters read the same source.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let concerns_slicers = previous.iter().any(|(key, _)| {
        SLICER_TYPES.contains(&key.object_type) || key.object_type == ObjectType::Pivot
    });
    if !concerns_slicers {
        return Ok(());
    }

    check_counts(objects, previous)?;

    let mut named = Vec::new();
    for (scope, object) in objects.of_types(&SLICER_TYPES) {
        let Some((name, connections)) = name_and_connections(object) else {
            continue;
        };

        named.push(NamedObject {
            table_id: None,
            name: Cow::Borrowed(name.as_str()),
            scope,
            object,
        });

        let mut sources = connections
            .as_slice()
            .iter()
            .filter_map(|connection| source_of(objects, connection.pivot_id.clone()));
        if let Some(first) = sources.next() {
            if sources.any(|source| source != first) {
                let key = ObjectKey::of(object, scope);
                return Err(ObjectRefusal::PivotsReadDifferentSources(key));
            }
        }
    }

    check_names(&named, previous)
}

/// Cells cut to another sheet can bring more slicers than can be added there.
/// So only a change that adds some is refused.
fn check_counts(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let mut checked = None;
    for (ObjectKey { scope, .. }, _) in previous.iter() {
        // The changes of a sheet come together.
        if checked == Some(scope) {
            continue;
        }

        checked = Some(scope);
        let (mut added, mut removed) = (0, 0);
        for (key, before) in previous.iter() {
            if key.scope == *scope && SLICER_TYPES.contains(&key.object_type) {
                added += usize::from(before.is_none());
                removed += usize::from(objects.object(key).is_none());
            }
        }

        let on_sheet = SLICER_TYPES.map(|object_type| objects.iter(scope, object_type).count());
        if added > removed && on_sheet.into_iter().sum::<usize>() > COUNT_ON_SHEET_MAX {
            return Err(ObjectRefusal::TooMany(ObjectType::Slicer));
        }
    }

    Ok(())
}

fn name_and_connections(object: &DocumentObject) -> Option<(&ShortText, &SlicerConnections)> {
    if let Some(OnDemandObject::Slicer(slicer)) = object.on_demand() {
        Some((&slicer.name, &slicer.connections))
    } else if let Some(OnDemandObject::Timeline(timeline)) = object.on_demand() {
        Some((&timeline.name, &timeline.connections))
    } else {
        None
    }
}

fn source_of(objects: &Objects, pivot_id: crate::ids::ObjectId) -> Option<&PivotSource> {
    let key = ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::Pivot,
        id: pivot_id,
    };

    let Some(OnDemandObject::Pivot(pivot)) = objects.object(&key)?.on_demand() else {
        return None;
    };

    Some(&pivot.source)
}
