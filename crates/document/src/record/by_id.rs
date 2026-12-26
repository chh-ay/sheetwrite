//! A list whose order means nothing and whose entries have a key, such as the filters of
//! a table by column. Two people can change different entries of it at the same time.

use std::cmp::Ordering;

use crate::sorted_positions::sorted_positions;

/// `by_id! { Name of Entry, by key_field: Key, up to COUNT_MAX, changed by Change in Patch }`.
///
/// `Name` is kept sorted by key, and no two entries have the same one. `Patch` names whole
/// entries: `{"put":{…}}` for a new or changed one, `{"remove":key}` for one that goes.
///
/// Before `changed by` can stand `left out if empty`, for a field that JSON needn't have,
/// and `if rule`, for what has to be true of all entries together.
macro_rules! by_id {
    (
        $(#[$attribute:meta])*
        $list:ident of $entry:ident, by $field:ident: $key:ty, up to $count_max:expr,
        $(left out if $empty:ident,)?
        $(if $is_valid:ident,)?
        changed by $change:ident in $patch:ident $(,)?
    ) => {
        $crate::record::by_id! {
            @sorted $(#[$attribute])*
            $list of $entry, up to $count_max, [$($empty)?] [$($is_valid)?] |entry| &entry.$field
        }

        $crate::record::one_of! {
            $change {
                Put($entry) = "put",
                Remove($key) = "remove",
            }
        }

        $crate::record::by_id! {
            @sorted
            /// Equal patches are equal JSON.
            $patch of $change, up to $count_max, [] [] |change| change.key()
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
            #[must_use]
            pub fn get(&self, key: &$key) -> Option<&$entry> {
                let found = self.0.binary_search_by(|entry| entry.$field.cmp(key));
                found.ok().and_then(|position| self.0.get(position))
            }

            /// Returns the patch that undoes it, with only what really changed: an empty one
            /// says that nothing did. `None`, changing nothing, for too many entries.
            pub fn apply(&mut self, patch: &$patch) -> Option<$patch> {
                let mut undo = Vec::new();
                let after = $crate::record::merged(
                    &self.0,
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
                $patch(self.0.iter().cloned().map($change::Put).collect())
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
        @sorted $(#[$attribute:meta])*
        $list:ident of $item:ident, up to $count_max:expr,
        [$($empty:ident)?] [$($is_valid:ident)?] |$own:ident| $key:expr
    ) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        pub struct $list(Vec<$item>);

        impl $list {
            /// Takes them in any order. `None` for too many, for two with the same key, or
            /// when they break the rule of the list.
            #[must_use]
            pub fn new(items: Vec<$item>) -> Option<Self> {
                if items.len() > $count_max {
                    return None;
                }

                let sorted = $crate::record::sorted_by_key(items, |one, other| {
                    let key = |$own: &$item| $key.clone();
                    key(one).cmp(&key(other))
                })?;
                $(
                    if !$is_valid(&sorted) {
                        return None;
                    }
                )?

                Some(Self(sorted))
            }

            #[must_use]
            pub fn as_slice(&self) -> &[$item] {
                &self.0
            }
        }

        impl $crate::record::Record for $list {
            $crate::record::by_id! { @left_out $($empty)? }

            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                if Self::CAN_BE_LEFT_OUT && input.is_null() {
                    return Self::default();
                }

                let items = input.list($count_max);
                input.checked(Self::new(items), Self::default)
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_list(out, &self.0);
            }
        }
    };

    (@left_out) => {};

    (@left_out empty) => {
        const CAN_BE_LEFT_OUT: bool = true;

        fn is_left_out(&self) -> bool {
            self.0.is_empty()
        }
    };
}
pub(crate) use by_id;

/// `None` when two of them are equal.
pub(crate) fn sorted_by_key<T>(
    items: Vec<T>,
    compare: impl Fn(&T, &T) -> Ordering,
) -> Option<Vec<T>> {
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
