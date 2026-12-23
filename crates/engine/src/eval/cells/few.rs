/// A list that needs no memory of its own for one entry: a formula over 5 cells
/// has one block with one column.
#[derive(Clone)]
pub(in crate::eval) enum Few<T> {
    One([T; 1]),
    Many(Vec<T>),
}

impl<T> Few<T> {
    pub(in crate::eval) const fn new() -> Self {
        Self::Many(Vec::new())
    }

    pub(in crate::eval) const fn one(entry: T) -> Self {
        Self::One([entry])
    }

    pub(in crate::eval) const fn as_slice(&self) -> &[T] {
        match self {
            Self::One(entry) => entry,
            Self::Many(entries) => entries.as_slice(),
        }
    }

    pub(super) fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        match self {
            Self::One(entry) => entry.iter_mut(),
            Self::Many(entries) => entries.iter_mut(),
        }
    }

    pub(super) fn map<U>(self, change: impl Fn(T) -> U) -> Few<U> {
        match self {
            Self::One([entry]) => Few::one(change(entry)),
            Self::Many(entries) => entries.into_iter().map(change).collect(),
        }
    }

    pub(in crate::eval) const fn len(&self) -> usize {
        self.as_slice().len()
    }

    pub(in crate::eval) fn push(&mut self, entry: T) {
        *self = match std::mem::replace(self, Self::new()) {
            Self::One([first]) => Self::Many(vec![first, entry]),
            Self::Many(entries) if entries.is_empty() => Self::one(entry),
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
