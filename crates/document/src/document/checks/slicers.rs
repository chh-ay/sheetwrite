use super::names::check_names;
use crate::document::ids::ObjectScope;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::objects::own_name;
use crate::document::objects::Objects;
use crate::document::on_demand_object::OnDemandObject;
use crate::pivot::slicer::SlicerConnections;
use crate::pivot::PivotSource;

const COUNT_ON_SHEET_MAX: usize = 100;

const SLICER_TYPES: [ObjectType; 2] = [ObjectType::Slicer, ObjectType::Timeline];

/// A slicer and a timeline differ in name from all others in the workbook, and
/// all pivots that one filters read the same source.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let changes = |object_types: &[ObjectType]| {
        previous
            .iter()
            .any(|(key, _)| object_types.contains(&key.object_type))
    };

    if changes(&SLICER_TYPES) {
        check_counts(objects, previous)?;
        // Two that differ in letter case only are allowed.
        check_names(objects, previous, &SLICER_TYPES, &|(_, one), (_, other)| {
            own_name(one) == own_name(other)
        })?;

        for (key, _) in previous.iter() {
            if let Some(object) = objects.object(key) {
                check_sources(objects, &key.scope, object)?;
            }
        }
    }

    // A pivot doesn't know its slicers.
    if changes(&[ObjectType::Pivot]) {
        for (scope, object) in objects.of_types(&SLICER_TYPES) {
            check_sources(objects, scope, object)?;
        }
    }

    Ok(())
}

fn check_sources(
    objects: &Objects,
    scope: &ObjectScope,
    object: &DocumentObject,
) -> Result<(), ObjectRefusal> {
    let Some(connections) = connections_of(object) else {
        return Ok(());
    };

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

    Ok(())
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

        let on_sheet = SLICER_TYPES.map(|object_type| objects.count(scope, object_type));
        if added > removed && on_sheet.into_iter().sum::<usize>() > COUNT_ON_SHEET_MAX {
            return Err(ObjectRefusal::TooMany(ObjectType::Slicer));
        }
    }

    Ok(())
}

fn connections_of(object: &DocumentObject) -> Option<&SlicerConnections> {
    if let Some(OnDemandObject::Slicer(slicer)) = object.on_demand() {
        Some(&slicer.connections)
    } else if let Some(OnDemandObject::Timeline(timeline)) = object.on_demand() {
        Some(&timeline.connections)
    } else {
        None
    }
}

fn source_of(objects: &Objects, pivot_id: crate::document::ids::ObjectId) -> Option<&PivotSource> {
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
