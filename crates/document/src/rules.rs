//! What must hold between the objects of a workbook. A rule sees the workbook
//! after all changes that are made together, so their order never matters.

mod dashboard_items;
mod data_model;
mod giving_way;
mod kept_parts;
mod named_views;
mod names;
mod overlap;
mod pictures;
mod pivots;
mod saved_queries;
mod slicers;
mod sparklines;
mod tables;
mod workbook_names;

use crate::contents::Contents;
use crate::ids::ObjectScope;
use crate::images::Images;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;
pub(crate) use giving_way::giving_way;
use overlap::object_in_the_way;
pub(crate) use tables::merges_on_tables;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Notes,
    Merges,
    WorkbookNames,
    Tables,
    OnDemand(OnDemandRule),
}

/// Their code is loaded with the objects that they are about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnDemandRule {
    Pictures,
    KeptParts,
    NamedViews,
    Sparklines,
    DataModel,
    SavedQueries,
    Pivots,
    Slicers,
    DashboardItems,
}

/// What can be broken when an object of this type is added, changed or removed.
const fn rules_about(object_type: ObjectType) -> &'static [Rule] {
    match object_type {
        ObjectType::Note => &[Rule::Notes],
        ObjectType::Merge => &[Rule::Merges, Rule::Tables],
        ObjectType::Table => &[Rule::WorkbookNames, Rule::Tables],
        ObjectType::DefinedName => &[Rule::WorkbookNames],
        ObjectType::NamedView => &[Rule::OnDemand(OnDemandRule::NamedViews)],
        ObjectType::Picture => &[
            Rule::OnDemand(OnDemandRule::Pictures),
            Rule::OnDemand(OnDemandRule::KeptParts),
        ],
        ObjectType::KeptPart | ObjectType::KeptFrame => &[Rule::OnDemand(OnDemandRule::KeptParts)],
        ObjectType::SparklineGroup => &[Rule::OnDemand(OnDemandRule::Sparklines)],
        ObjectType::Slicer | ObjectType::Timeline => &[Rule::OnDemand(OnDemandRule::Slicers)],
        ObjectType::DashboardItem => &[Rule::OnDemand(OnDemandRule::DashboardItems)],
        ObjectType::Relationship
        | ObjectType::Measure
        | ObjectType::CalculatedColumn
        | ObjectType::DateTable
        | ObjectType::Hierarchy
        | ObjectType::StoredTable => &[Rule::OnDemand(OnDemandRule::DataModel)],
        ObjectType::SavedQuery => &[Rule::OnDemand(OnDemandRule::SavedQueries)],
        // A pivot doesn't know its slicers.
        ObjectType::Pivot => &[
            Rule::OnDemand(OnDemandRule::Pivots),
            Rule::OnDemand(OnDemandRule::Slicers),
        ],
        ObjectType::Link
        | ObjectType::ProtectedRange
        | ObjectType::SpillHolder
        | ObjectType::ValidationRule
        | ObjectType::ConditionalFormat
        | ObjectType::Chart => &[],
    }
}

/// `previous` holds the changed objects as they were before.
pub(crate) fn check(
    objects: &Objects,
    images: &Images,
    contents: &Contents,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    let mut checked = Vec::new();
    for object_type in previous.object_types() {
        for &rule in rules_about(object_type) {
            if checked.contains(&rule) {
                continue;
            }

            checked.push(rule);
            check_one(rule, objects, images, contents, previous)?;
        }
    }

    Ok(())
}

fn check_one(
    rule: Rule,
    objects: &Objects,
    images: &Images,
    contents: &Contents,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    match rule {
        Rule::Notes => object_in_the_way(objects, previous, ObjectType::Note)
            .map_or(Ok(()), |note| Err(ObjectRefusal::CellHasNote(note))),
        Rule::Merges => object_in_the_way(objects, previous, ObjectType::Merge)
            .map_or(Ok(()), |merge| Err(ObjectRefusal::OverlapsMerge(merge))),
        Rule::WorkbookNames => workbook_names::check(objects, previous),
        Rule::Tables => check_tables(objects, previous),
        Rule::OnDemand(on_demand) => {
            check_on_demand_family(on_demand, objects, images, contents, previous)
        }
    }
}

/// No merge is put on a table, and no table on another one.
pub(crate) fn check_tables(
    objects: &Objects,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    if objects.has(ObjectType::Table) {
        tables::check(objects, previous)
    } else {
        Ok(())
    }
}

#[inline(never)]
fn check_on_demand_family(
    rule: OnDemandRule,
    objects: &Objects,
    images: &Images,
    contents: &Contents,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    match rule {
        OnDemandRule::Pictures => pictures::check(objects, images, previous),
        OnDemandRule::KeptParts => kept_parts::check(objects, contents, previous),
        OnDemandRule::NamedViews => named_views::check(objects, previous),
        OnDemandRule::Sparklines => sparklines::check(objects, previous),
        OnDemandRule::DataModel => data_model::check(objects, previous),
        OnDemandRule::SavedQueries => saved_queries::check(objects, previous),
        OnDemandRule::Pivots => pivots::check(objects, previous),
        OnDemandRule::Slicers => slicers::check(objects, previous),
        OnDemandRule::DashboardItems => dashboard_items::check(objects, previous),
    }
}

fn workbook_key(object: &DocumentObject) -> ObjectKey {
    ObjectKey::of(object, &ObjectScope::Workbook)
}

/// Which of two objects that exclude each other was there before.
fn other_than_changed(previous: &ObjectChanges, one: ObjectKey, other: ObjectKey) -> ObjectKey {
    if previous.get(&one).is_some() {
        other
    } else {
        one
    }
}
