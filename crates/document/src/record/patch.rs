//! Changes that name only some fields of a record, so that two people can change
//! different ones at the same time.

use super::{read_with, Fields, OnDemandCode, RecordError};

/// Some fields of a record, by their places in its `FIELDS`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FieldSet(u64);

impl FieldSet {
    pub(crate) const FIELD_COUNT_MAX: usize = 64;

    /// Says of each field, in order, whether it is in the set.
    pub(crate) fn new(is_in_set: impl IntoIterator<Item = bool>) -> Self {
        let bits = is_in_set.into_iter().enumerate();
        Self(bits.fold(0, |all, (place, is_in)| all | u64::from(is_in) << place))
    }

    pub(crate) fn named(fields: &[&str], is_in_set: impl Fn(&str) -> bool) -> Self {
        Self::new(fields.iter().map(|name| is_in_set(name)))
    }

    /// For each field, in order, whether it is in the set.
    pub(crate) fn each(self) -> impl Iterator<Item = bool> {
        (0..Self::FIELD_COUNT_MAX).map(move |place| self.0 >> place & 1 == 1)
    }

    pub(crate) const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub(crate) const fn meets(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub(crate) const fn joined_with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub(crate) const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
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
    /// for a field that has none.
    fn with_read_fields(&self, fields: &Fields<'_, '_>) -> Self;

    fn with_fields_of(&self, other: &Self, fields: FieldSet) -> Self;

    fn fields_unlike(&self, other: &Self) -> FieldSet;

    /// As an object of JSON that has only these fields, without those that can be left out.
    fn write_fields(&self, fields: FieldSet, out: &mut String);
}

impl<T: ChangedByField> ChangedByField for Box<T> {
    const FIELDS: &'static [&'static str] = T::FIELDS;

    fn with_read_fields(&self, fields: &Fields<'_, '_>) -> Self {
        Self::new(T::with_read_fields(self, fields))
    }

    fn with_fields_of(&self, other: &Self, fields: FieldSet) -> Self {
        Self::new(T::with_fields_of(self, other, fields))
    }

    fn fields_unlike(&self, other: &Self) -> FieldSet {
        T::fields_unlike(self, other)
    }

    fn write_fields(&self, fields: FieldSet, out: &mut String) {
        T::write_fields(self, fields, out);
    }
}

/// A record with new values from a text, and the fields that the text names.
pub(crate) struct ReadFields<T> {
    pub(crate) record: T,
    pub(crate) fields: FieldSet,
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
        let fields = Fields::open(input, T::FIELDS);
        let named = FieldSet::named(T::FIELDS, |name| fields.has(name));

        ReadFields {
            record: record.with_read_fields(&fields),
            fields: named,
        }
    })
}
