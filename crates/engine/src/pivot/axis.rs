//! The groups of the rows or of the columns, as a tree.

use std::hash::{Hash, Hasher};

use rustc_hash::{FxHashMap, FxHasher};

use super::source::PivotSource;
use crate::eval::analysis::grouping::{key_part, same_group_value, KeyPart, TOTAL_LABEL};
use crate::types::Value;

/// This marks a row that is filtered out, or has an error in a key field.
pub(super) const NO_GROUP: u32 = u32::MAX;

/// Group 0 of each axis is the grand total.
pub(super) const ROOT: u32 = 0;

pub(super) const GRAND_TOTAL_LABEL: &str = "Grand Total";

pub(super) struct AxisGroup {
    /// This is the key of the group's first source row, as `PIVOTBY` shows it.
    pub(super) label: Value,
    /// The source row that `label` came from.
    donor: u32,
    pub(super) parent: u32,
    pub(super) depth: u32,
    /// A group without rows is removed.
    pub(super) rows: u32,
    next_same_hash: u32,
}

/// A tree whose level `n` groups rows by the first `n` axis fields, with the grand total at the
/// root.
pub(super) struct Axis {
    pub(super) width: usize,
    pub(super) groups: Vec<AxisGroup>,
    by_hash: FxHashMap<u64, u32>,
    free: Vec<u32>,
    pub(super) live: usize,
}

pub(super) fn key_hash(parent: u32, part: &KeyPart) -> u64 {
    let mut hasher = FxHasher::default();
    parent.hash(&mut hasher);
    part.hash(&mut hasher);
    hasher.finish()
}

impl Axis {
    pub(super) fn new(width: usize) -> Self {
        Self {
            width,
            groups: vec![AxisGroup {
                label: Value::Blank,
                donor: NO_GROUP,
                parent: NO_GROUP,
                depth: 0,
                rows: 0,
                next_same_hash: NO_GROUP,
            }],
            by_hash: FxHashMap::default(),
            free: Vec::new(),
            live: 0,
        }
    }

    /// Counts source `row` in its group at every level, creating missing groups. A row before a
    /// group's donor, or the donor itself, sets its label. The caller checked that no key is an
    /// error. Returns the leaf group and whether a group was created or relabeled.
    pub(super) fn enter(&mut self, keys: &[Value], row: u32) -> (u32, bool) {
        self.groups[ROOT as usize].rows += 1;
        let mut parent = ROOT;
        let mut changed = false;
        for (level, value) in keys.iter().enumerate() {
            // The caller reported key errors before grouping, so no key here is one.
            let part = key_part(value).unwrap_or(KeyPart::Blank);
            let hash = key_hash(parent, &part);
            let group = if let Some(group) = self.find(parent, hash, value) {
                changed |= self.offer_label(group, value, row);
                group
            } else {
                changed = true;
                let group = AxisGroup {
                    label: value.clone(),
                    donor: row,
                    parent,
                    depth: level as u32 + 1,
                    rows: 0,
                    next_same_hash: NO_GROUP,
                };
                self.insert(hash, group)
            };
            self.groups[group as usize].rows += 1;
            parent = group;
        }

        (parent, changed)
    }

    /// Lets source `row`, a member of `group` with key `value`, name the group when it comes first.
    /// Returns whether the label changed.
    #[inline]
    fn offer_label(&mut self, group: u32, value: &Value, row: u32) -> bool {
        let entry = &mut self.groups[group as usize];
        let relabel = row <= entry.donor && entry.label != *value;
        if relabel {
            // Equal keys keep one hash, so relabeling keeps the group in
            // its chain.
            entry.label = value.clone();
        }
        entry.donor = entry.donor.min(row);
        relabel
    }

    pub(super) fn find(&self, parent: u32, hash: u64, value: &Value) -> Option<u32> {
        let mut group = *self.by_hash.get(&hash)?;
        while group != NO_GROUP {
            let candidate = &self.groups[group as usize];
            if candidate.parent == parent && same_group_value(&candidate.label, value) {
                return Some(group);
            }
            group = candidate.next_same_hash;
        }
        None
    }

    /// The new group goes to the head of the chain of groups whose keys share its hash.
    fn insert(&mut self, hash: u64, mut group: AxisGroup) -> u32 {
        group.next_same_hash = self.by_hash.get(&hash).copied().unwrap_or(NO_GROUP);

        let index = if let Some(index) = self.free.pop() {
            self.groups[index as usize] = group;
            index
        } else {
            self.groups.push(group);
            (self.groups.len() - 1) as u32
        };

        self.by_hash.insert(hash, index);
        self.live += 1;
        index
    }

    /// Uncounts source `row` from `leaf` up to the root. `kept` is the leaf the row entered again,
    /// if any; groups on its path still hold the row. Pushes each surviving group that lost its
    /// label row to `orphans`, with that row. Returns whether a group was removed.
    pub(super) fn leave(
        &mut self,
        leaf: u32,
        row: u32,
        kept: u32,
        orphans: &mut Vec<(u32, u32)>,
    ) -> bool {
        let mut group = leaf;
        let mut removed = false;
        loop {
            let still_holds_row = kept != NO_GROUP
                && group != ROOT
                && self.ancestor(kept, self.groups[group as usize].depth) == group;
            let entry = &mut self.groups[group as usize];
            entry.rows -= 1;
            if group == ROOT {
                return removed;
            }

            let parent = entry.parent;
            if entry.rows == 0 {
                self.remove(group);
                removed = true;
            } else if entry.donor == row && !still_holds_row {
                orphans.push((group, row));
            }
            group = parent;
        }
    }

    /// Gives each orphaned group its first remaining member as label row, as `PIVOTBY` labels a
    /// group by its first row. Every row has its final group by now. All members follow the old
    /// label row, so the walk reads only `leaves` up to the next member. Returns whether a label
    /// changed.
    pub(super) fn adopt_donors(
        &mut self,
        orphans: &[(u32, u32)],
        leaves: &[u32],
        fields: &[usize],
        source: &impl PivotSource,
    ) -> bool {
        let mut relabeled = false;
        for &(group, old_donor) in orphans {
            // A later leave emptied the group (its slot may since hold a new group with another
            // label row), or a lower row entered and named it.
            let entry = &self.groups[group as usize];
            if entry.rows == 0 || entry.donor != old_donor {
                continue;
            }
            let depth = entry.depth;
            let start = old_donor as usize + 1;
            // A surviving group has a member after its old label row.
            let Some(donor) = self.first_member_from(leaves, start, group, depth) else {
                continue;
            };

            // The donor is a member, so its key equals the group's and the group keeps its hash
            // chain.
            let label = source.value(donor, fields[depth as usize - 1]);
            let entry = &mut self.groups[group as usize];
            entry.donor = donor as u32;
            if entry.label != label {
                entry.label = label;
                relabeled = true;
            }
        }
        relabeled
    }

    fn first_member_from(
        &self,
        leaves: &[u32],
        start: usize,
        group: u32,
        depth: u32,
    ) -> Option<usize> {
        if depth as usize == self.width {
            // A leaf group's members are the rows whose leaf it is: one comparison per row instead
            // of a walk up each row's ancestors. This is the longest scan.
            return leaves
                .get(start..)
                .and_then(|rest| rest.iter().position(|&leaf| leaf == group))
                .map(|offset| start + offset);
        }
        (start..leaves.len())
            .find(|&row| leaves[row] != NO_GROUP && self.ancestor(leaves[row], depth) == group)
    }

    fn remove(&mut self, group: u32) {
        let entry = &self.groups[group as usize];
        // A group's label is one of its rows' keys, never an error.
        let part = key_part(&entry.label).unwrap_or(KeyPart::Blank);
        let hash = key_hash(entry.parent, &part);
        let next = entry.next_same_hash;

        if self.by_hash.get(&hash) == Some(&group) {
            if next == NO_GROUP {
                self.by_hash.remove(&hash);
            } else {
                self.by_hash.insert(hash, next);
            }
        } else if let Some(&head) = self.by_hash.get(&hash) {
            let mut previous = head;
            while self.groups[previous as usize].next_same_hash != group {
                previous = self.groups[previous as usize].next_same_hash;
            }
            self.groups[previous as usize].next_same_hash = next;
        }

        let entry = &mut self.groups[group as usize];
        entry.label = Value::Blank;
        entry.parent = NO_GROUP;
        entry.next_same_hash = NO_GROUP;
        self.free.push(group);
        self.live -= 1;
    }

    /// Whether entering `row` again under `keys` would change nothing: they still select `leaf` and
    /// its ancestors and leave each label as it is.
    pub(super) fn selects(&self, leaf: u32, keys: &[Value], row: u32) -> bool {
        let mut group = leaf;
        for key in keys.iter().rev() {
            let entry = &self.groups[group as usize];
            let same = if entry.donor == row {
                entry.label == *key
            } else {
                same_group_value(key, &entry.label)
            };
            if !same {
                return false;
            }
            group = entry.parent;
        }
        true
    }

    pub(super) fn path(&self, mut group: u32, path: &mut Vec<u32>) {
        path.clear();
        loop {
            path.push(group);
            if group == ROOT {
                return;
            }
            group = self.groups[group as usize].parent;
        }
    }

    pub(super) fn ancestor(&self, mut group: u32, depth: u32) -> u32 {
        while self.groups[group as usize].depth > depth {
            group = self.groups[group as usize].parent;
        }
        group
    }

    /// Gives the group's own key or an ancestor's, `Total` just below a subtotal, `Grand Total` for
    /// the root, or blank.
    pub(super) fn level_label(&self, group: u32, level: usize) -> Value {
        let depth = self.groups[group as usize].depth as usize;
        if level < depth {
            self.groups[self.ancestor(group, level as u32 + 1) as usize]
                .label
                .clone()
        } else if level == depth {
            Value::text(if depth == 0 {
                GRAND_TOTAL_LABEL
            } else {
                TOTAL_LABEL
            })
        } else {
            Value::Blank
        }
    }

    pub(super) fn hides(&self, mut group: u32, hidden: &[bool]) -> bool {
        while group != ROOT && group != NO_GROUP {
            if hidden[group as usize] {
                return true;
            }
            group = self.groups[group as usize].parent;
        }
        false
    }

    pub(super) fn retained_bytes(&self) -> usize {
        self.groups.capacity() * size_of::<AxisGroup>()
            + self.by_hash.capacity() * (size_of::<u64>() + size_of::<u32>() + 1)
            + self.free.capacity() * size_of::<u32>()
            + self
                .groups
                .iter()
                .map(|group| match &group.label {
                    Value::Text(text) => text.len(),
                    Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
                })
                .sum::<usize>()
    }
}
