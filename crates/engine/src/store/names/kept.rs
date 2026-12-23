//! The definitions of all names, kept while an edit may be taken back.

use super::{DefinedName, NameTable, ScopedDefinition};
use crate::calc::NameId;
use crate::store::CellStore;

/// Of each name, in the order of their ids, which stay for the store's life.
pub(in crate::store) struct KeptNames(Vec<Vec<ScopedDefinition>>);

impl NameTable {
    pub(in crate::store) fn kept(&self) -> KeptNames {
        let entries = self.entries().iter();
        KeptNames(entries.map(|entry| entry.definitions.clone()).collect())
    }
}

impl CellStore {
    /// The names stand for what they stood for at [`NameTable::kept`], and the formulas
    /// that use a name which changed since read it again.
    pub(in crate::store) fn restore_names(&mut self, kept: KeptNames) {
        let entries = self.bindings.names.settled().entries_mut().iter_mut();
        let mut changed = Vec::new();
        for ((entry, definitions), index) in entries.zip(kept.0).zip(0..) {
            if !stand_for_the_same(&entry.definitions, &definitions) {
                entry.definitions = definitions;
                changed.extend(NameId::at(index));
            }
        }

        self.rebind_name_users(&changed);
    }
}

fn stand_for_the_same(left: &[ScopedDefinition], right: &[ScopedDefinition]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(one, other)| match (&one.1, &other.1) {
                (DefinedName::Range(range), DefinedName::Range(before)) => range == before,
                (DefinedName::Formula(formula), DefinedName::Formula(before)) => {
                    one.0 == other.0 && formula.source == before.source
                }
                (DefinedName::Range(_), DefinedName::Formula(_))
                | (DefinedName::Formula(_), DefinedName::Range(_)) => false,
            })
}
