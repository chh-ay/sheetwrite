//! A list whose entries have a key, such as the filters of a table by column. Two people can
//! change different entries of it at the same time.

use std::cmp::Ordering;

use crate::sorted_positions::sorted_positions;

/// `by_id! { Name of Entry, by key_field: Key, up to COUNT_MAX, changed by Change in Patch }`
/// is a list whose order means nothing. It is kept sorted by key.
///
/// With `by key_field: Key, in order_field, up to …` the order counts. Each entry says with a
/// [`crate::record::ListOrder`] where it stands, so that somebody can move one entry while
/// somebody else changes another.
///
/// No two entries have the same key. `Patch` names whole entries: `{"put":{…}}` for a new or
/// changed one, `{"remove":key}` for one that goes. A patch of an object that has such a list
/// says the same in place of the list, and changes no other entry.
macro_rules! by_id {
    (
        $(#[$attribute:meta])*
        $list:ident of $entry:ident, by $field:ident: $key:ty, up to $count_max:expr,
        changed by $change:ident in $patch:ident $(,)?
    ) => {
        $crate::record::by_id! {
            @list $(#[$attribute])* $list of $entry, up to $count_max,
            |entries| $crate::record::sorted_by(entries, |one, other| one.$field.cmp(&other.$field)),
            by $field, $change in $patch
        }

        $crate::record::by_id! {
            @changes of $list of $entry, by $field: $key, up to $count_max, $change in $patch
        }

        impl $list {
            #[must_use]
            pub fn get(&self, key: &$key) -> Option<&$entry> {
                let found = self.0.binary_search_by(|entry| entry.$field.cmp(key));
                found.ok().and_then(|position| self.0.get(position))
            }

            fn by_key(&self) -> std::borrow::Cow<'_, [$entry]> {
                std::borrow::Cow::Borrowed(&self.0)
            }
        }
    };

    (
        $(#[$attribute:meta])*
        $list:ident of $entry:ident, by $field:ident: $key:ty, in $order:ident, up to $count_max:expr,
        changed by $change:ident in $patch:ident $(,)?
    ) => {
        $crate::record::by_id! {
            @list $(#[$attribute])* $list of $entry, up to $count_max,
            |entries| {
                let by_key = |one: &$entry, other: &$entry| one.$field.cmp(&other.$field);
                $crate::record::sorted_by(entries, by_key).and_then(|unique| {
                    $crate::record::sorted_by(unique, |one, other| {
                        one.$order.cmp(&other.$order).then_with(|| by_key(one, other))
                    })
                })
            },
            by $field, $change in $patch
        }

        $crate::record::by_id! {
            @changes of $list of $entry, by $field: $key, up to $count_max, $change in $patch
        }

        impl $list {
            #[must_use]
            pub fn get(&self, key: &$key) -> Option<&$entry> {
                self.0.iter().find(|entry| entry.$field == *key)
            }

            /// What puts the entry right after the one with this key, or first for `None`. The
            /// list can have the entry already. Others get a new number only when none is left
            /// between their neighbours. `None` when the list doesn't have the key.
            #[must_use]
            pub fn placed_after(&self, key: Option<&$key>, entry: $entry) -> Option<$patch> {
                let mut others = self.0.clone();
                others.retain(|other| other.$field != entry.$field);
                let position = match key {
                    Some(before) => others.iter().position(|other| other.$field == *before)? + 1,
                    None => 0,
                };

                let numbers: Vec<_> = others.iter().map(|other| other.$order).collect();
                let mut orders = $crate::record::orders_with_one_at(&numbers, position);
                let own = $entry { $order: orders.remove(position), ..entry };
                let moved = others.into_iter().zip(orders).filter_map(|(other, order)| {
                    let has_moved = other.$order != order;
                    has_moved.then_some($entry { $order: order, ..other })
                });

                $patch::new([own].into_iter().chain(moved).map($change::Put).collect())
            }

            fn by_key(&self) -> std::borrow::Cow<'_, [$entry]> {
                let compare = |one: usize, other: usize| self.0[one].$field.cmp(&self.0[other].$field);
                let positions = $crate::sorted_positions::sorted_positions(self.0.len(), &compare);
                let entries = positions.into_iter().map(|position| self.0[position].clone());
                std::borrow::Cow::Owned(entries.collect())
            }
        }
    };

    (
        @changes of $list:ident of $entry:ident, by $field:ident: $key:ty, up to $count_max:expr,
        $change:ident in $patch:ident
    ) => {
        $crate::record::one_of! {
            $change {
                Put($entry) = "put",
                Remove($key) = "remove",
            }
        }

        $crate::record::by_id! {
            @list
            /// Equal patches are equal JSON.
            $patch of $change, up to $count_max,
            |changes| $crate::record::sorted_by(changes, |one, other| one.key().cmp(other.key()))
        }

        impl $change {
            #[must_use]
            pub const fn key(&self) -> &$key {
                match self {
                    Self::Put(entry) => &entry.$field,
                    Self::Remove(key) => key,
                }
            }
        }

        impl $list {
            /// Returns the patch that undoes it, with only what really changed: an empty one
            /// says that nothing did. `None`, changing nothing, for too many entries.
            pub fn apply(&mut self, patch: &$patch) -> Option<$patch> {
                let mut undo = Vec::new();
                let after = $crate::record::merged(
                    &self.by_key(),
                    &patch.0,
                    |entry, change| entry.$field.cmp(change.key()),
                    |before, change| {
                        let after = match change {
                            $change::Put(entry) => Some(entry),
                            $change::Remove(_) => None,
                        };
                        if before != after {
                            undo.push(match before {
                                Some(entry) => $change::Put(entry.clone()),
                                None => $change::Remove(change.key().clone()),
                            });
                        }

                        after.cloned()
                    },
                );

                *self = Self::new(after)?;
                Some($patch(undo))
            }

            /// Every entry, for a list that had none before.
            #[must_use]
            pub fn to_patch(&self) -> $patch {
                $patch(self.by_key().iter().cloned().map($change::Put).collect())
            }

            /// Gives each entry the key it has after a move, or takes it out for `None`.
            /// Returns `None` when two entries would get the same key.
            #[must_use]
            pub fn with_new_keys(&self, new_key: impl Fn(&$key) -> Option<$key>) -> Option<Self> {
                let moved = self.0.iter().filter_map(|entry| {
                    let $field = new_key(&entry.$field)?;
                    Some($entry { $field, ..entry.clone() })
                });

                Self::new(moved.collect())
            }
        }
    };

    (
        @list $(#[$attribute:meta])*
        $list:ident of $item:ident, up to $count_max:expr, |$items:ident| $sorted:expr
        $(, by $field:ident, $change:ident in $patch:ident)?
    ) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        pub struct $list(Vec<$item>);

        impl $list {
            /// Takes them in any order. `None` for too many, or for two with the same key.
            #[must_use]
            pub fn new($items: Vec<$item>) -> Option<Self> {
                if $items.len() > $count_max {
                    return None;
                }

                $sorted.map(Self)
            }

            #[must_use]
            pub fn as_slice(&self) -> &[$item] {
                &self.0
            }
        }

        impl $crate::record::Record for $list {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let items = input.list($count_max);
                input.checked(Self::new(items), Self::default)
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_list(out, &self.0);
            }

            $(
                fn read_change(
                    &self,
                    input: &mut $crate::record::Input<'_, '_>,
                ) -> (Self, $crate::record::FieldChange) {
                    let patch = <$patch as $crate::record::Record>::read(input);
                    let mut after = self.clone();
                    // Only the entries that really change: somebody else can have changed one
                    // that the patch puts as it was.
                    let undo = input.checked(after.apply(&patch), $patch::default);
                    let keys = undo.0.iter().map(|back| match back {
                        $change::Remove(key) => (key, $crate::record::EntryChange::Adds),
                        $change::Put(entry) => {
                            (&entry.$field, $crate::record::EntryChange::Changes)
                        }
                    });
                    let changed = $crate::record::EntryKeys::new(keys);

                    (after, $crate::record::FieldChange::Entries(changed))
                }

                fn change_from(&self, other: &Self) -> $crate::record::FieldChange {
                    let own = self.0.iter().filter_map(|entry| match other.get(&entry.$field) {
                        None => Some((&entry.$field, $crate::record::EntryChange::Adds)),
                        Some(before) => (before != entry)
                            .then_some((&entry.$field, $crate::record::EntryChange::Changes)),
                    });
                    let gone = other.0.iter().filter(|entry| self.get(&entry.$field).is_none());
                    let removed =
                        gone.map(|entry| (&entry.$field, $crate::record::EntryChange::Changes));
                    let keys = own.chain(removed);

                    $crate::record::FieldChange::Entries($crate::record::EntryKeys::new(keys))
                }

                fn with_entries_of(
                    &self,
                    source: &Self,
                    keys: &$crate::record::EntryKeys,
                ) -> Option<Self> {
                    let kept = self.0.iter().filter(|entry| keys.change_of(&entry.$field).is_none());
                    let taken = source.0.iter().filter(|entry| match keys.change_of(&entry.$field) {
                        Some($crate::record::EntryChange::Adds) => true,
                        Some($crate::record::EntryChange::Changes) => {
                            self.get(&entry.$field).is_some()
                        }
                        None => false,
                    });

                    Self::new(kept.chain(taken).cloned().collect())
                }
            )?
        }
    };
}
pub(crate) use by_id;

/// `None` when two of them are equal.
pub(crate) fn sorted_by<T>(items: Vec<T>, compare: impl Fn(&T, &T) -> Ordering) -> Option<Vec<T>> {
    let order = sorted_positions(items.len(), &|one, other| {
        compare(&items[one], &items[other])
    });
    let mut neighbours = order.iter().zip(order.iter().skip(1));
    if neighbours.any(|(&one, &next)| compare(&items[one], &items[next]) == Ordering::Equal) {
        return None;
    }

    let mut waiting: Vec<_> = items.into_iter().map(Some).collect();
    order
        .into_iter()
        .map(|position| waiting[position].take())
        .collect()
}

/// `entries` with the changes, both sorted by key. `change` gets the entry with the key of
/// its change, if there is one, and says what stands there now.
pub(crate) fn merged<T: Clone, C>(
    entries: &[T],
    changes: &[C],
    compare: impl Fn(&T, &C) -> Ordering,
    mut change: impl FnMut(Option<&T>, &C) -> Option<T>,
) -> Vec<T> {
    let mut after = Vec::with_capacity(entries.len() + changes.len());
    let mut rest = entries;
    for own in changes {
        let is_before = |entry: &T| compare(entry, own) == Ordering::Less;
        let (same, at) = rest.split_at(rest.partition_point(is_before));
        after.extend_from_slice(same);

        let found = at
            .split_first()
            .filter(|(entry, _)| compare(entry, own) == Ordering::Equal);
        after.extend(change(found.map(|(entry, _)| entry), own));
        rest = found.map_or(at, |(_, later)| later);
    }

    after.extend_from_slice(rest);
    after
}

#[cfg(test)]
mod tests;
