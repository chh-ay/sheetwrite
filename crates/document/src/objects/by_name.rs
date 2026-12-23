use crate::ids::ObjectId;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::on_demand_object::OnDemandObject;
use crate::sorted_positions::sorted_positions;
use crate::text_rules::folded;

/// The name that formulas use the object by.
pub(crate) fn name_in_formulas(object: &DocumentObject) -> Option<&str> {
    if let DocumentObject::DefinedName(defined) = object {
        return Some(defined.name.as_str());
    }

    if let Some(OnDemandObject::Table(table)) = object.on_demand() {
        Some(table.name.as_str())
    } else {
        None
    }
}

/// Finds the objects of a list by the name that formulas use, in any letter case.
/// Without the objects themselves, so that they can change in place.
#[derive(Clone, Debug, Default)]
pub(super) struct IdsByName {
    /// In the order of the folded names.
    sorted: Vec<(String, ObjectId)>,
}

impl IdsByName {
    pub(super) fn new(objects: &[SharedObject]) -> Self {
        let named: Vec<_> = objects.iter().filter_map(|object| entry(object)).collect();
        let order = sorted_positions(named.len(), &|one, other| {
            named.get(one).cmp(&named.get(other))
        });

        Self {
            sorted: order
                .into_iter()
                .map(|position| named[position].clone())
                .collect(),
        }
    }

    pub(super) fn insert(&mut self, object: &SharedObject) {
        if let Some(added) = entry(object) {
            let place = self.sorted.partition_point(|other| *other < added);
            self.sorted.insert(place, added);
        }
    }

    pub(super) fn remove(&mut self, object: &SharedObject) {
        if let Some(removed) = entry(object) {
            if let Ok(place) = self.sorted.binary_search(&removed) {
                self.sorted.remove(place);
            }
        }
    }

    /// While a change is checked, two objects can have the same name.
    pub(super) fn ids<'n>(&'n self, folded_name: &'n str) -> impl Iterator<Item = &'n ObjectId> {
        let first = self
            .sorted
            .partition_point(|(name, _)| name.as_str() < folded_name);

        self.sorted[first..]
            .iter()
            .take_while(move |(name, _)| name == folded_name)
            .map(|(_, id)| id)
    }
}

fn entry(object: &SharedObject) -> Option<(String, ObjectId)> {
    Some((folded(name_in_formulas(object)?), object.id().clone()))
}
