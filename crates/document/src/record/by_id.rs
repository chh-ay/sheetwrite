//! A list whose entries have a key, such as the filters of a table by column. Two people can
//! change different entries of it at the same time.

use std::cmp::Ordering;
use std::fmt::Debug;

use super::{
    write_list, EntryChange, EntryKeys, FieldChange, Fields, Input, ListOrder, ObjectWriter, Record,
};
use crate::sorted_positions::{sorted, sorted_if_different, sorted_positions};

/// An entry of a [`ById`].
pub trait Keyed: Clone + Debug + PartialEq + Record {
    /// It never changes while the entry lives.
    type Key: Clone + Debug + Ord + Record;

    const COUNT_MAX: usize;

    fn key(&self) -> &Self::Key;

    /// Where it stands, for a list whose order counts. Somebody can move one entry while
    /// somebody else changes another.
    fn order(&self) -> Option<ListOrder> {
        None
    }
}

/// No two entries have the same key. They stand in their order, or by key without one, so
/// equal lists are equal JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ById<E>(Vec<E>);

/// `{"put":{…}}` for a new or changed entry, `{"remove":key}` for one that goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ByIdChange<E: Keyed> {
    Put(E),
    Remove(E::Key),
}

/// Names whole entries. A patch of an object that has such a list says the same in place of
/// the list, and changes no other entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByIdPatch<E: Keyed>(Vec<ByIdChange<E>>);

impl<E> Default for ById<E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<E: Keyed> Default for ByIdPatch<E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<E: Keyed> ByIdChange<E> {
    #[must_use]
    pub fn key(&self) -> &E::Key {
        match self {
            Self::Put(entry) => entry.key(),
            Self::Remove(key) => key,
        }
    }

    const fn entry(&self) -> Option<&E> {
        match self {
            Self::Put(entry) => Some(entry),
            Self::Remove(_) => None,
        }
    }
}

impl<E: Keyed> ByIdPatch<E> {
    /// Takes them in any order. `None` for too many, or for two with the same key.
    #[must_use]
    pub fn new(changes: Vec<ByIdChange<E>>) -> Option<Self> {
        if changes.len() > E::COUNT_MAX {
            return None;
        }

        sorted_if_different(changes, |one, other| one.key().cmp(other.key())).map(Self)
    }

    #[must_use]
    pub const fn as_slice(&self) -> &[ByIdChange<E>] {
        self.0.as_slice()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// With what `change` makes of each change, which keeps its key.
    pub(crate) fn with_each(
        &self,
        change: impl FnMut(&ByIdChange<E>) -> Option<ByIdChange<E>>,
    ) -> Self {
        Self(self.0.iter().filter_map(change).collect())
    }
}

fn by_key<E: Keyed>(one: &E, other: &E) -> Ordering {
    one.key().cmp(other.key())
}

fn by_place<E: Keyed>(one: &E, other: &E) -> Ordering {
    let order = one.order().cmp(&other.order());
    order.then_with(|| by_key(one, other))
}

impl<E: Keyed> ById<E> {
    /// Takes them in any order. `None` for too many, or for two with the same key.
    #[must_use]
    pub fn new(entries: Vec<E>) -> Option<Self> {
        if entries.len() > E::COUNT_MAX {
            return None;
        }

        let different = sorted_if_different(entries, by_key)?;
        Some(Self(sorted(different, by_place)))
    }

    #[must_use]
    pub const fn as_slice(&self) -> &[E] {
        self.0.as_slice()
    }

    /// Every entry, for a list that had none before.
    pub(crate) fn to_patch(&self) -> ByIdPatch<E> {
        let mut changes: Vec<_> = self.0.iter().cloned().map(ByIdChange::Put).collect();
        changes.sort_unstable_by(|one, other| one.key().cmp(other.key()));
        ByIdPatch(changes)
    }

    #[must_use]
    pub fn get(&self, key: &E::Key) -> Option<&E> {
        if stand_by_key(&self.0) {
            place_among(&self.0, key).map(|at| &self.0[at])
        } else {
            self.0.iter().find(|entry| entry.key() == key)
        }
    }

    /// With what `change` makes of each entry, which keeps its key.
    pub(crate) fn with_each(&self, change: impl FnMut(&E) -> Option<E>) -> Self {
        Self(self.0.iter().filter_map(change).collect())
    }

    /// Returns the patch that undoes it, with only what really changed: an empty one says
    /// that nothing did. `None`, changing nothing, for too many entries.
    pub fn apply(&mut self, patch: &ByIdPatch<E>) -> Option<ByIdPatch<E>> {
        let index = KeyIndex::of(self);
        let places: Vec<_> = patch.0.iter().map(|own| index.place(own.key())).collect();
        let changes = patch.0.iter().zip(places);

        let added = changes
            .clone()
            .filter(|(own, place)| own.entry().is_some() && place.is_none());
        let removed = changes
            .clone()
            .filter(|(own, place)| own.entry().is_none() && place.is_some());
        if self.0.len() + added.count() - removed.count() > E::COUNT_MAX {
            return None;
        }

        let mut undo = Vec::new();
        let mut entries: Vec<_> = std::mem::take(&mut self.0).into_iter().map(Some).collect();
        for (own, place) in changes {
            match (place, own.entry()) {
                (Some(at), after) if entries[at].as_ref() == after => {}
                (Some(at), after) => {
                    let before = std::mem::replace(&mut entries[at], after.cloned());
                    undo.extend(before.map(ByIdChange::Put));
                }
                (None, Some(new)) => {
                    entries.push(Some(new.clone()));
                    undo.push(ByIdChange::Remove(new.key().clone()));
                }
                (None, None) => {}
            }
        }

        self.0 = sorted(entries.into_iter().flatten().collect(), by_place);
        Some(ByIdPatch(undo))
    }
}

fn stand_by_key<E: Keyed>(entries: &[E]) -> bool {
    entries.first().is_none_or(|entry| entry.order().is_none())
}

/// Among entries that stand by key.
fn place_among<E: Keyed>(entries: &[E], key: &E::Key) -> Option<usize> {
    entries.binary_search_by(|entry| entry.key().cmp(key)).ok()
}

/// Finds many entries of a list by key.
struct KeyIndex<'l, E> {
    entries: &'l [E],
    /// `None` when they stand by key.
    places: Option<Vec<usize>>,
}

impl<'l, E: Keyed> KeyIndex<'l, E> {
    fn of(list: &'l ById<E>) -> Self {
        let entries = list.0.as_slice();
        let compare = |one: usize, other: usize| by_key(&entries[one], &entries[other]);

        Self {
            entries,
            places: (!stand_by_key(entries)).then(|| sorted_positions(entries.len(), &compare)),
        }
    }

    fn place(&self, key: &E::Key) -> Option<usize> {
        let Some(places) = &self.places else {
            return place_among(self.entries, key);
        };

        let found = places.binary_search_by(|&at| self.entries[at].key().cmp(key));
        found.ok().map(|nth| places[nth])
    }

    fn entry(&self, key: &E::Key) -> Option<&'l E> {
        self.place(key).map(|at| &self.entries[at])
    }
}

impl<E: Keyed> Record for ByIdChange<E> {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["put", "remove"]);
        let put = fields.field::<Option<E>>("put").map(Self::Put);
        let remove = fields.field::<Option<E::Key>>("remove").map(Self::Remove);
        if put.is_some() == remove.is_some() {
            input.refuse();
        }

        put.or(remove)
            .unwrap_or_else(|| Self::Put(fields.field("put")))
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Put(entry) => object.field_always("put", entry),
            Self::Remove(key) => object.field_always("remove", key),
        }
        object.close();
    }
}

impl<E: Keyed> Record for ByIdPatch<E> {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let changes = input.list(E::COUNT_MAX);
        input.checked(Self::new(changes), Self::default)
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }
}

impl<E: Keyed> Record for ById<E> {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let entries = input.list(E::COUNT_MAX);
        input.checked(Self::new(entries), Self::default)
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }

    fn read_change(&self, input: &mut Input<'_, '_>) -> (Self, FieldChange) {
        let patch = ByIdPatch::read(input);
        let mut after = self.clone();
        // Only the entries that really change: somebody else can have changed one that the
        // patch puts as it was.
        let undo = input.checked(after.apply(&patch), ByIdPatch::default);
        let keys = undo.0.iter().map(|back| match back {
            ByIdChange::Remove(key) => (key, EntryChange::Adds),
            ByIdChange::Put(entry) => (entry.key(), EntryChange::Changes),
        });
        let changed = EntryKeys::new(keys);

        (after, FieldChange::Entries(changed))
    }

    fn change_from(&self, other: &Self) -> FieldChange {
        let (now, before) = (KeyIndex::of(self), KeyIndex::of(other));
        let own = self
            .0
            .iter()
            .filter_map(|entry| match before.entry(entry.key()) {
                None => Some((entry.key(), EntryChange::Adds)),
                Some(earlier) => (earlier != entry).then(|| (entry.key(), EntryChange::Changes)),
            });
        let gone = other.0.iter().map(Keyed::key);
        let removed = gone
            .filter(|key| now.place(key).is_none())
            .map(|key| (key, EntryChange::Changes));

        FieldChange::Entries(EntryKeys::new(own.chain(removed)))
    }

    fn with_entries_of(&self, source: &Self, keys: &EntryKeys) -> Option<Self> {
        let index = KeyIndex::of(self);
        let kept = self
            .0
            .iter()
            .filter(|entry| keys.change_of(entry.key()).is_none());
        let taken = source
            .0
            .iter()
            .filter(|entry| match keys.change_of(entry.key()) {
                Some(EntryChange::Adds) => true,
                Some(EntryChange::Changes) => index.place(entry.key()).is_some(),
                None => false,
            });

        Self::new(kept.chain(taken).cloned().collect())
    }
}

#[cfg(test)]
mod tests;
