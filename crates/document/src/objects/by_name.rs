use sheetwrite_base::{name_key, sheet_name_key};

use super::sorted_blocks::SortedBlocks;
use crate::ids::ObjectId;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::sorted_positions::sorted_positions;
use crate::text_rules::folded;

/// The spelling that finds an object of this type by its name.
pub(crate) fn own_name_key(object_type: ObjectType, name: &str) -> String {
    if object_type == ObjectType::SavedQuery {
        folded(name)
    } else if object_type == ObjectType::LinkedWorkbook {
        // Formulas find the workbook by this key.
        sheet_name_key(&format!("[{name}]"))
    } else {
        name_key(name)
    }
}

/// The name that some others may not have.
pub(crate) fn own_name(object: &DocumentObject) -> Option<&str> {
    let on_demand = match object {
        DocumentObject::DefinedName(defined) => return Some(defined.name.as_str()),
        DocumentObject::Table(table) => return Some(table.name.as_str()),
        DocumentObject::Note(_)
        | DocumentObject::Link(_)
        | DocumentObject::Merge(_)
        | DocumentObject::ProtectedRange(_)
        | DocumentObject::SpillHolder(_) => return None,
        DocumentObject::OnDemand(on_demand) => on_demand.object(),
    };

    match on_demand {
        OnDemandObject::NamedView(view) => Some(view.name.as_str()),
        OnDemandObject::Slicer(slicer) => Some(slicer.name.as_str()),
        OnDemandObject::Timeline(timeline) => Some(timeline.name.as_str()),
        OnDemandObject::Measure(measure) => Some(measure.name.as_str()),
        OnDemandObject::CalculatedColumn(column) => Some(column.name.as_str()),
        OnDemandObject::Hierarchy(hierarchy) => Some(hierarchy.name.as_str()),
        OnDemandObject::StoredTable(table) => Some(table.name.as_str()),
        OnDemandObject::SavedQuery(query) => Some(query.name.as_str()),
        OnDemandObject::LinkedWorkbook(workbook) => Some(workbook.name.as_str()),
        OnDemandObject::ValidationRule(_)
        | OnDemandObject::ConditionalFormat(_)
        | OnDemandObject::Picture(_)
        | OnDemandObject::SparklineGroup(_)
        | OnDemandObject::Chart(_)
        | OnDemandObject::DashboardItem(_)
        | OnDemandObject::Relationship(_)
        | OnDemandObject::DateTable(_)
        | OnDemandObject::Pivot(_) => None,
    }
}

/// Finds the objects of a list by their own name, in any letter case.
/// Without the objects themselves, so that they can change in place.
#[derive(Clone, Debug, Default)]
pub(super) struct IdsByName {
    /// In the order of the names' keys.
    sorted: SortedBlocks<(String, ObjectId)>,
}

impl IdsByName {
    pub(super) fn new(objects: &[SharedObject]) -> Self {
        let named: Vec<_> = objects.iter().filter_map(entry).collect();
        let order = sorted_positions(named.len(), &|one, other| {
            named.get(one).cmp(&named.get(other))
        });

        Self {
            sorted: SortedBlocks::new(order.into_iter().map(|position| named[position].clone())),
        }
    }

    pub(super) fn insert(&mut self, object: &SharedObject) {
        if let Some(added) = entry(object) {
            self.sorted.insert(added, Ord::cmp);
        }
    }

    pub(super) fn remove(&mut self, object: &SharedObject) {
        if let Some(removed) = entry(object) {
            self.sorted.remove(&|other| other.cmp(&removed), &|_| true);
        }
    }

    /// While a change is checked, two objects can have the same name.
    pub(super) fn ids<'n>(&'n self, key: &'n str) -> impl Iterator<Item = &'n ObjectId> {
        self.sorted
            .from(&|(name, _)| name.as_str() < key)
            .take_while(move |(name, _)| name == key)
            .map(|(_, id)| id)
    }
}

fn entry(object: &SharedObject) -> Option<(String, ObjectId)> {
    let key = own_name_key(object.object_type(), own_name(object)?);

    Some((key, object.id().clone()))
}
