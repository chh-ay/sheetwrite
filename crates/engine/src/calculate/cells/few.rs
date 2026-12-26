/// A list that needs no memory of its own for one entry: a formula over 5 cells
/// has one block with one column.
#[derive(Clone)]
pub(in crate::calculate) enum Few<T> {
    One(T),
    Many(Vec<T>),
}

impl<T> Few<T> {
    pub(in crate::calculate) const fn new() -> Self {
        Self::Many(Vec::new())
    }

    pub(in crate::calculate) const fn as_slice(&self) -> &[T] {
        match self {
            Self::One(entry) => std::slice::from_ref(entry),
            Self::Many(entries) => entries.as_slice(),
        }
    }

    pub(in crate::calculate) fn try_map<U, E>(
        self,
        change: impl Fn(T) -> Result<U, E>,
    ) -> Result<Few<U>, E> {
        match self {
            Self::One(entry) => change(entry).map(Few::One),
            Self::Many(entries) => entries
                .into_iter()
                .map(change)
                .collect::<Result<_, _>>()
                .map(Few::Many),
        }
    }

    pub(in crate::calculate) fn push(&mut self, entry: T) {
        *self = match std::mem::replace(self, Self::new()) {
            Self::One(first) => Self::Many(vec![first, entry]),
            Self::Many(entries) if entries.is_empty() => Self::One(entry),
            Self::Many(mut entries) => {
                entries.push(entry);
                Self::Many(entries)
            }
        };
    }
}

impl<T> FromIterator<T> for Few<T> {
    fn from_iter<I: IntoIterator<Item = T>>(entries: I) -> Self {
        let mut few = Self::new();
        for entry in entries {
            few.push(entry);
        }
        few
    }
}
