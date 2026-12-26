use super::{DefinedName, Links, NameTable, ScopedDefinition};

/// Of each name, in the order of their ids, which stay for the store's life.
pub(in crate::store) struct KeptNames(Vec<KeptName>);

struct KeptName {
    definitions: Vec<ScopedDefinition>,
    links: Option<Box<Links>>,
}

/// A definition with the names of sheets in place of their numbers.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct NameInWords<'n> {
    /// `None` for a name of the whole workbook.
    scope: Option<&'n str>,
    name: &'n str,
    meaning: NameMeaning<'n>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum NameMeaning<'n> {
    Formula(&'n str),
    /// The first row and column, then the last ones.
    Range(&'n str, [u32; 4]),
}

fn sorted<'n>(names: impl Iterator<Item = NameInWords<'n>>) -> Vec<NameInWords<'n>> {
    let mut list: Vec<_> = names.collect();
    list.sort_unstable();
    list
}

impl NameTable {
    #[cfg(test)]
    pub(crate) fn described(&self) -> Vec<String> {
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

    /// Whether both define the same names. `sheet_names` and `other_sheet_names` stand for the
    /// numbers of sheets, which each store gives by itself.
    pub(in crate::store) fn defines_the_same(
        &self,
        sheet_names: &[String],
        other: &Self,
        other_sheet_names: &[String],
    ) -> bool {
        let own = || self.in_words(sheet_names);
        let theirs = || other.in_words(other_sheet_names);
        // Two versions of one workbook nearly always have them in the same order.
        own().eq(theirs()) || sorted(own()) == sorted(theirs())
    }

    fn in_words<'n>(&'n self, sheet_names: &'n [String]) -> impl Iterator<Item = NameInWords<'n>> {
        self.definitions().map(|(scope, _, definition)| {
            let (name, meaning) = match definition {
                DefinedName::Formula(formula) => {
                    (&formula.name, NameMeaning::Formula(&formula.source))
                }
                DefinedName::Range(range) => {
                    let corners = [
                        range.row_start,
                        range.col_start,
                        range.row_end,
                        range.col_end,
                    ];
                    (
                        &range.name,
                        NameMeaning::Range(&sheet_names[range.sheet], corners),
                    )
                }
            };
            NameInWords {
                scope: scope.map(|sheet| sheet_names[sheet].as_str()),
                name,
                meaning,
            }
        })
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
