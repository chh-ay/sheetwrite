//! The definitions of all names, kept while an edit may be taken back.

use super::{Links, NameTable, ScopedDefinition};

/// Of each name, in the order of their ids, which stay for the store's life.
pub(in crate::store) struct KeptNames(Vec<KeptName>);

struct KeptName {
    definitions: Vec<ScopedDefinition>,
    links: Option<Box<Links>>,
}

impl NameTable {
    /// All of each name, for tests.
    #[cfg(test)]
    pub(in crate::store) fn described(&self) -> Vec<String> {
        let entries = self.entries().iter();
        let names = entries.filter(|entry| !entry.definitions.is_empty());
        names
            .map(|entry| {
                let super::NameEntry {
                    spelling,
                    definitions,
                    links,
                    followed_by: _, // only during a walk
                } = entry;
                format!("name {spelling}: {definitions:?} linked {links:?}")
            })
            .collect()
    }

    pub(in crate::store) fn kept(&self) -> KeptNames {
        let entries = self.entries().iter();
        let names = entries.map(|entry| KeptName {
            definitions: entry.definitions.clone(),
            links: entry.links.clone(),
        });
        KeptNames(names.collect())
    }

    /// The names stand for what they stood for at [`Self::kept`]. The formulas that use
    /// them come back by themselves. A name that was met since stays without a meaning.
    pub(in crate::store) fn restore(&mut self, kept: KeptNames) {
        let mut names = kept.0.into_iter();
        for entry in self.settled().entries_mut() {
            let before = names.next();
            let (definitions, links) =
                before.map_or_else(Default::default, |name| (name.definitions, name.links));
            entry.definitions = definitions;
            entry.links = links;
        }
    }
}
