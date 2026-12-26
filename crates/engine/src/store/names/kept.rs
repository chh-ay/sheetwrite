use super::{DefinedName, Links, NameTable, ScopedDefinition};
use crate::sheet_handle::SheetHandle;

/// Of each name, in the order of their ids, which stay for the store's life.
pub(in crate::store) struct KeptNames(Vec<KeptName>);

struct KeptName {
    definitions: Vec<ScopedDefinition>,
    links: Option<Box<Links>>,
}

impl NameTable {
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

    /// Scope, name and meaning of each definition, with the names of sheets in place of their
    /// numbers, which another store can give to other sheets.
    pub(in crate::store) fn in_words(&self, sheet_names: &[String]) -> Vec<[String; 3]> {
        let named =
            |sheet: SheetHandle| sheet_names.get(sheet.index()).cloned().unwrap_or_default();
        let definitions = self.definitions().map(|(scope, _, definition)| {
            let (name, meaning) = match definition {
                DefinedName::Formula(formula) => (&formula.name, formula.source.clone()),
                DefinedName::Range(range) => {
                    let rows = (range.row_start, range.row_end);
                    let columns = (range.col_start, range.col_end);
                    (
                        &range.name,
                        format!("{} {rows:?} {columns:?}", named(range.sheet)),
                    )
                }
            };
            [scope.map(named).unwrap_or_default(), name.clone(), meaning]
        });
        let mut words: Vec<_> = definitions.collect();
        words.sort_unstable();
        words
    }

    pub(in crate::store) fn kept(&self) -> KeptNames {
        let entries = self.entries().iter();
        let names = entries.map(|entry| KeptName {
            definitions: entry.definitions.clone(),
            links: entry.links.clone(),
        });
        KeptNames(names.collect())
    }

    /// The names stand for what they did at [`Self::kept`]. The formulas that use them come back by
    /// themselves. A name that was met since stays without a meaning.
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
