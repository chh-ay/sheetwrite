use std::collections::BTreeMap;

/// Finds names in a list. Names are the same only letter by letter.
pub(crate) struct NameIndex<'a> {
    positions: BTreeMap<&'a str, usize>,
    has_repeated: bool,
}

impl<'a> NameIndex<'a> {
    pub(crate) fn new(names: &[&'a str]) -> Self {
        let mut positions = BTreeMap::new();
        let mut has_repeated = false;
        for (position, name) in names.iter().enumerate() {
            has_repeated |= positions.insert(*name, position).is_some();
        }

        Self {
            positions,
            has_repeated,
        }
    }

    /// The last position of `name`, when the list repeats it.
    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        self.positions.get(name).copied()
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.positions.contains_key(name)
    }

    pub(crate) const fn has_repeated(&self) -> bool {
        self.has_repeated
    }
}
