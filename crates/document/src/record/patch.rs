//! Changes that name only some fields of a record, and only some entries of a list by key,
//! so that two people can change different ones at the same time.

use super::{read_with, to_json, Fields, OnDemandCode, Record, RecordError};

/// What a patch does with the entry of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EntryChange {
    Adds,
    /// Or removes it. It was there when the patch was made, so if it is gone now, somebody
    /// else has removed it, and it stays gone.
    Changes,
}

/// The keys of some entries of a list by key. They are kept as sorted JSON, so that one
/// patch can hold keys of different types. A key never changes while its entry lives: under
/// another one, the entry would lose its change without a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryKeys(Vec<(String, EntryChange)>);

impl EntryKeys {
    /// Each key occurs once.
    pub(crate) fn new<'k, K: Record + 'k>(
        keys: impl Iterator<Item = (&'k K, EntryChange)>,
    ) -> Self {
        let mut texts: Vec<_> = keys.map(|(key, change)| (to_json(key), change)).collect();
        texts.sort_unstable();
        Self(texts)
    }

    pub(crate) fn change_of(&self, key: &impl Record) -> Option<EntryChange> {
        let text = to_json(key);
        let found = self.0.binary_search_by(|(own, _)| own.cmp(&text));
        found.ok().map(|place| self.0[place].1)
    }

    fn without(mut self, others: &Self) -> FieldChange {
        let is_others = |key: &String| others.0.binary_search_by(|(own, _)| own.cmp(key)).is_ok();
        self.0.retain(|(key, _)| !is_others(key));

        if self.0.is_empty() {
            FieldChange::Nothing
        } else {
            FieldChange::Entries(self)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldChange {
    Nothing,
    /// Only in a list by key, a [`super::ById`].
    Entries(EntryKeys),
    Whole,
}

impl FieldChange {
    fn without(self, other: &Self) -> Self {
        match (self, other) {
            (own, Self::Nothing) => own,
            (Self::Entries(own), Self::Entries(others)) => own.without(others),
            (Self::Nothing | Self::Entries(_) | Self::Whole, _) => Self::Nothing,
        }
    }
}

/// What a patch changes in each field of a record, in the order of its `FIELDS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFields(Vec<FieldChange>);

impl ChangedFields {
    pub(crate) const fn new(changes: Vec<FieldChange>) -> Self {
        Self(changes)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.iter().all(|change| *change == FieldChange::Nothing)
    }

    /// `fields` are the `FIELDS` of the record.
    pub(crate) fn change_one_of(&self, names: &[&str], fields: &[&str]) -> bool {
        let mut changes = self.0.iter().zip(fields);
        changes.any(|(change, field)| *change != FieldChange::Nothing && names.contains(field))
    }

    /// The fields of `together` change as a whole when one of them changes at all. `fields`
    /// are the `FIELDS` of the record.
    pub(crate) fn with_dependent(self, together: &[&str], fields: &[&str]) -> Self {
        if crate::rules::is_planted("not-together") || !self.change_one_of(together, fields) {
            return self;
        }

        let changes = self.0.into_iter().zip(fields);
        Self(
            changes
                .map(|(change, field)| {
                    if together.contains(field) {
                        FieldChange::Whole
                    } else {
                        change
                    }
                })
                .collect(),
        )
    }

    /// What is left beside `others`, who changed the same record.
    pub(crate) fn without(self, others: &Self) -> Self {
        let changes = self.0.into_iter().zip(&others.0);
        Self(changes.map(|(own, other)| own.without(other)).collect())
    }

    pub(crate) fn values(&self) -> ChangedValues<'_> {
        ChangedValues {
            changes: &self.0,
            place: 0,
        }
    }
}

/// Goes through the fields of a record in their order.
pub(crate) struct ChangedValues<'c> {
    changes: &'c [FieldChange],
    place: usize,
}

impl ChangedValues<'_> {
    /// The next field after the patch, with what changes taken from `source`. `None` when a
    /// list would have too many entries.
    pub(crate) fn next<T: Record + Clone>(&mut self, own: &T, source: &T) -> Option<T> {
        let change = &self.changes[self.place];
        self.place += 1;

        match change {
            FieldChange::Nothing => Some(own.clone()),
            FieldChange::Entries(keys) => own.with_entries_of(source, keys),
            FieldChange::Whole => Some(source.clone()),
        }
    }
}

pub(crate) fn change_between<T: Record + PartialEq>(one: &T, other: &T) -> FieldChange {
    if one == other {
        FieldChange::Nothing
    } else {
        one.change_from(other)
    }
}

/// For lists of names that a type gives in a constant.
pub(crate) const fn are_all_fields(names: &[&str], fields: &[&str]) -> bool {
    let mut left = names;
    while let [name, rest @ ..] = left {
        if !is_field(name, fields) {
            return false;
        }
        left = rest;
    }
    true
}

const fn is_field(name: &str, fields: &[&str]) -> bool {
    let mut left = fields;
    while let [field, rest @ ..] = left {
        if is_same_text(name.as_bytes(), field.as_bytes()) {
            return true;
        }
        left = rest;
    }
    false
}

/// `==` can't be asked in a constant yet.
const fn is_same_text(one: &[u8], other: &[u8]) -> bool {
    let (mut one_left, mut other_left) = (one, other);
    while let ([first, rest @ ..], [other_first, other_rest @ ..]) = (one_left, other_left) {
        if *first != *other_first {
            return false;
        }
        (one_left, other_left) = (rest, other_rest);
    }
    one_left.is_empty() && other_left.is_empty()
}

/// `record! { Note changed by field { … } }` implements it.
pub(crate) trait ChangedByField: Clone {
    const FIELDS: &'static [&'static str];

    /// With the fields that a text names. `null` stands for the default, and is refused
    /// for a field that has none. A list by key gets the changes of its entries.
    fn with_read_fields(&self, fields: &Fields<'_, '_>) -> ReadFields<Self>;

    /// `None` when a list would have too many entries.
    fn with_fields_of(&self, other: &Self, fields: &ChangedFields) -> Option<Self>;

    fn fields_unlike(&self, other: &Self) -> ChangedFields;
}

impl<T: ChangedByField> ChangedByField for Box<T> {
    const FIELDS: &'static [&'static str] = T::FIELDS;

    fn with_read_fields(&self, fields: &Fields<'_, '_>) -> ReadFields<Self> {
        T::with_read_fields(self, fields).map(Self::new)
    }

    fn with_fields_of(&self, other: &Self, fields: &ChangedFields) -> Option<Self> {
        T::with_fields_of(self, other, fields).map(Self::new)
    }

    fn fields_unlike(&self, other: &Self) -> ChangedFields {
        T::fields_unlike(self, other)
    }
}

/// A record with new values from a text, and what the text changes.
pub(crate) struct ReadFields<T> {
    pub(crate) record: T,
    pub(crate) fields: ChangedFields,
}

impl<T> ReadFields<T> {
    pub(crate) fn map<U>(self, change: impl FnOnce(T) -> U) -> ReadFields<U> {
        ReadFields {
            record: change(self.record),
            fields: self.fields,
        }
    }
}

/// Reads an object of JSON that has only some of the fields.
pub(crate) fn read_onto<T: ChangedByField>(
    record: &T,
    text: &str,
) -> Result<ReadFields<T>, RecordError> {
    read_with(text, OnDemandCode::Loaded, |input| {
        record.with_read_fields(&Fields::open(input, T::FIELDS))
    })
}

#[cfg(test)]
mod tests;
