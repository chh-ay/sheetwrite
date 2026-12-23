//! The index from a name to the names that use it, so a change binds only the
//! names it can reach.
//!
//! A name is linked when its formulas are bound, and nowhere else, so no edit
//! can forget it. A name used before it is defined has an entry too: defining
//! it later finds its users.

use rustc_hash::FxHashSet;

use super::sheets::unquoted_sheet_name;
use super::uses::{used_names, NameUses};
use super::{NameEntry, NameTable};
use crate::calc::{is_external_sheet, sheet_name_key, workbook_name_key, NameId};

/// The names that an entry's formulas use, and the names whose formula uses
/// the entry.
#[derive(Default)]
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

    /// The uses qualified by a sheet `sheet_name` that the workbook didn't
    /// have, such as `Sheet2!Rate`.
    pub(super) fn uses_awaiting_sheet(&self, sheet_name: &str) -> Vec<NameId> {
        let awaits = |spelling: &str| {
            spelling.rsplit_once('!').is_some_and(|(qualifier, _)| {
                sheet_name_key(&unquoted_sheet_name(qualifier)) == sheet_name_key(sheet_name)
            })
        };
        self.entries_with_ids()
            .filter(|(_, entry)| entry.qualified().is_none() && awaits(&entry.spelling))
            .map(|(id, _)| id)
            .collect()
    }

    /// The ids of the names that the formulas of `id` use, sorted. `Sheet2!Rate`
    /// uses `Rate`, and itself while the workbook doesn't have that sheet.
    fn used_ids(&mut self, id: NameId) -> Vec<NameId> {
        let mut used = Vec::new();
        let entries = self.entry(id).into_iter();
        for (_, _, formula) in entries.flat_map(NameEntry::formulas) {
            let mut uses = NameUses::default();
            used_names(&formula.ast, &mut uses);
            for text in uses.names {
                used.push(text.to_owned());
                used.extend(name_on_sheet(text).map(str::to_owned));
            }
        }

        let mut ids: Vec<NameId> = used
            .iter()
            .filter_map(|text| self.intern(workbook_name_key(text), text))
            .collect();
        self.settle();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

/// The name in `text` when a sheet of this workbook qualifies it, there yet or
/// not. A linked workbook's name keeps its qualifier, which is part of it.
fn name_on_sheet(text: &str) -> Option<&str> {
    let (qualifier, name) = text.rsplit_once('!')?;
    (!is_external_sheet(&unquoted_sheet_name(qualifier))).then_some(name)
}
