//! The index from a name to the names that use it, so a change binds only the
//! names it can reach.
//!
//! A name is linked when its formulas are bound, and nowhere else, so no edit
//! can forget it. A name used before it is defined has an entry too: defining
//! it later finds its users.

use rustc_hash::FxHashSet;

use super::uses::{used_names, NameUses};
use super::{NameEntry, NameTable};
use crate::calc::{workbook_name_key, NameId};

/// The names that an entry's formulas use, and the names whose formula uses
/// the entry.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct Links {
    /// Sorted.
    uses: Vec<NameId>,
    pub(super) users: FxHashSet<NameId>,
}

impl NameTable {
    /// `changed` and every name whose formula uses one of them, directly or
    /// through other names.
    pub(super) fn reached_from(&self, changed: &[NameId]) -> FxHashSet<NameId> {
        let mut reached = FxHashSet::default();
        let mut next = changed.to_vec();
        while let Some(id) = next.pop() {
            if !reached.insert(id) {
                continue;
            }
            if let Some(links) = self.entry(id).and_then(|entry| entry.links.as_ref()) {
                next.extend(&links.users);
            }
        }
        reached
    }

    /// Links `id` with the names its formulas use now, defined or not.
    pub(super) fn link(&mut self, id: NameId) {
        let uses = self.used_ids(id);
        let Some(entry) = self.entries_mut().get_mut(id.index()) else {
            return;
        };
        if uses.is_empty() && entry.links.is_none() {
            return;
        }

        let links = entry.links.get_or_insert_with(Box::default);
        let before = std::mem::replace(&mut links.uses, uses.clone());
        let entries = self.entries_mut();
        for &used in &before {
            if uses.binary_search(&used).is_err() {
                entries[used.index()].users_mut().remove(&id);
            }
        }
        for used in uses {
            if before.binary_search(&used).is_err() {
                entries[used.index()].users_mut().insert(id);
            }
        }
    }

    /// The ids of the names that the formulas of `id` use, sorted.
    fn used_ids(&mut self, id: NameId) -> Vec<NameId> {
        let mut uses = NameUses::default();
        let entries = self.entry(id).into_iter();
        for (_, _, formula) in entries.flat_map(NameEntry::formulas) {
            used_names(&formula.ast, &mut uses);
        }

        let mut ids = uses.bound;
        ids.extend(
            uses.names
                .iter()
                .filter_map(|text| self.intern(workbook_name_key(text), text)),
        );
        self.settle();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}
