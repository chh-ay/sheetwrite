use std::borrow::Cow;

use super::other_than_changed;
use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::repeats::first_repeat;
use crate::text_rules;

/// Names that differ only in case are the same name.
pub(super) fn folded(name: &str) -> Cow<'_, str> {
    Cow::Owned(text_rules::folded(name))
}

#[derive(Clone)]
pub(super) struct NamedObject<'o> {
    /// The name is its own in this table; without one, among all in the list.
    pub(super) table_id: Option<&'o ObjectId>,
    pub(super) name: Cow<'o, str>,
    pub(super) scope: &'o ObjectScope,
    pub(super) object: &'o DocumentObject,
}

impl NamedObject<'_> {
    pub(super) fn key(&self) -> ObjectKey {
        ObjectKey::of(self.object, self.scope)
    }
}

pub(super) fn check_names(
    named: &[NamedObject<'_>],
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    let name_of = |position: usize| (named[position].table_id, &named[position].name);
    let repeat = first_repeat(named.len(), &|one, other| name_of(one).cmp(&name_of(other)));

    repeat.map_or(Ok(()), |(one, other)| {
        let in_the_way = other_than_changed(previous, named[one].key(), named[other].key());
        Err(ObjectRefusal::NameTaken(in_the_way))
    })
}
