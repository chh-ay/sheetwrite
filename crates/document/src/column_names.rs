//! Names that a program gives columns, so that it finds them again wherever they move.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, Col, Cut, Lines, Shift};

use crate::column_id::ColumnName;
use crate::record::{by_id, record};
use crate::sort_keys::column_after_shift;

/// A change that gives every column a new name also removes as many old ones.
const CHANGES_MAX: usize = 2 * usize_from_u32(Axis::Column.length());

record! {
    NamedColumn {
        name: ColumnName = "name",
        column: Col = "column",
    }
}

by_id! {
    /// A name stands on a sheet once, and a column has at most one.
    ColumnNames of NamedColumn, by name: ColumnName, up to CHANGES_MAX,
    left out if empty,
    if have_different_columns,
    changed by ColumnNameChange in ColumnNamePatch
}

fn have_different_columns(names: &[NamedColumn]) -> bool {
    let mut columns = BTreeSet::new();
    names.iter().all(|named| columns.insert(named.column))
}

impl ColumnNames {
    #[must_use]
    pub fn name_of(&self, column: Col) -> Option<&ColumnName> {
        let mut names = self.as_slice().iter();
        names
            .find(|named| named.column == column)
            .map(|named| &named.name)
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the change would change nothing.
    pub(crate) fn has(&self, patch: &ColumnNamePatch) -> bool {
        patch.as_slice().iter().all(|change| match change {
            ColumnNameChange::Put(named) => self.get(&named.name) == Some(named),
            ColumnNameChange::Remove(name) => self.get(name).is_none(),
        })
    }

    /// A new name replaces the one that its column has, also when two people named it at
    /// the same time: the later one stays. Returns the patch that undoes it.
    pub(crate) fn change(&mut self, patch: &ColumnNamePatch) -> Option<ColumnNamePatch> {
        let whole = self.with_replaced_names(patch)?;
        self.apply(&whole)
    }

    fn with_replaced_names(&self, patch: &ColumnNamePatch) -> Option<ColumnNamePatch> {
        // Of two names for one column, the last one stays.
        let new_names: BTreeMap<Col, &ColumnName> = patch
            .new_columns()
            .map(|named| (named.column, &named.name))
            .collect();
        let is_replaced = |named: &NamedColumn| {
            let new_name = new_names.get(&named.column);
            new_name.is_some_and(|name| **name != named.name)
        };

        let given = patch.as_slice().iter().map(|change| match change {
            ColumnNameChange::Put(named) if is_replaced(named) => {
                ColumnNameChange::Remove(named.name.clone())
            }
            ColumnNameChange::Put(_) | ColumnNameChange::Remove(_) => change.clone(),
        });
        let before = self.as_slice().iter();
        let replaced = before
            .filter(|named| is_replaced(named) && !patch.is_about(&named.name))
            .map(|named| ColumnNameChange::Remove(named.name.clone()));

        ColumnNamePatch::new(given.chain(replaced).collect())
    }

    /// The names follow their columns. The second value brings back those that are lost, for
    /// after an undo has moved the columns back.
    pub(crate) fn after_shift(&self, shift: Shift) -> (Self, ColumnNamePatch) {
        let (mut after, mut lost) = (Vec::new(), Vec::new());
        for named in self.as_slice() {
            match column_after(named.column, shift) {
                Some(column) => after.push(NamedColumn {
                    column,
                    ..named.clone()
                }),
                None => lost.push(ColumnNameChange::Put(named.clone())),
            }
        }

        // Both keep the order of the names.
        (Self(after), ColumnNamePatch(lost))
    }

    /// Takes out the names of `columns`, which are cut to another sheet.
    pub(crate) fn cut(&mut self, columns: Lines) -> Self {
        let names = std::mem::take(&mut self.0).into_iter();
        let (cut, left) = names.partition(|named| columns.contains(named.column.index()));
        self.0 = left;

        Self(cut)
    }

    /// Puts in the names of columns cut from another sheet, except those that a column here
    /// already has. Returns what an undo has to change after it has cut the cells back.
    pub(crate) fn paste(&mut self, names: &Self, cut: Cut) -> ColumnNamePatch {
        let replaced = self.cut(cut.target().lines(Axis::Column));
        for named in &names.0 {
            let place = self.0.binary_search_by(|own| own.name.cmp(&named.name));
            if let (Err(free), Some(column)) = (place, column_after_cut(named.column, cut)) {
                let arrived = NamedColumn {
                    column,
                    ..named.clone()
                };
                self.0.insert(free, arrived);
            }
        }

        replaced.to_patch()
    }
}

impl ColumnNamePatch {
    pub(crate) fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }

    fn new_columns(&self) -> impl Iterator<Item = &NamedColumn> {
        self.as_slice().iter().filter_map(|change| match change {
            ColumnNameChange::Put(named) => Some(named),
            ColumnNameChange::Remove(_) => None,
        })
    }

    fn is_about(&self, name: &ColumnName) -> bool {
        let own = self.as_slice();
        own.binary_search_by(|change| change.key().cmp(name))
            .is_ok()
    }

    /// For the same columns after somebody else's edit of lines on the sheet. The second
    /// value says whether one of them is gone. Its name goes with it, also from the column
    /// that had it before.
    pub(crate) fn after_shift(&self, shift: Shift) -> (Self, bool) {
        let mut has_lost = false;
        let changes = self.as_slice().iter().map(|change| match change {
            ColumnNameChange::Put(named) => {
                let Some(column) = column_after(named.column, shift) else {
                    has_lost = true;
                    return ColumnNameChange::Remove(named.name.clone());
                };
                ColumnNameChange::Put(NamedColumn {
                    column,
                    ..named.clone()
                })
            }
            ColumnNameChange::Remove(_) => change.clone(),
        });

        let after = Self(changes.collect());
        (after, has_lost)
    }

    /// What somebody else named stays theirs, whether by its name or by its column.
    pub(crate) fn without_names_of(&self, others: &Self) -> Self {
        let their_columns: BTreeSet<Col> = others.new_columns().map(|named| named.column).collect();
        let changes = self.as_slice().iter().filter(|change| {
            let is_theirs = match change {
                ColumnNameChange::Put(named) => their_columns.contains(&named.column),
                ColumnNameChange::Remove(_) => false,
            };
            !is_theirs && !others.is_about(change.key())
        });

        Self(changes.cloned().collect())
    }
}

/// `None` for a column that is removed or that whole cut columns replace.
fn column_after(column: Col, shift: Shift) -> Option<Col> {
    match shift {
        Shift::Lines(lines) if lines.axis() == Axis::Column => {
            column_after_shift(column, lines, None)
        }
        Shift::Cut(cut) if cut.source().lines(Axis::Row).is_whole_sheet() => {
            column_after_cut(column, cut)
        }
        Shift::Lines(_) | Shift::Cut(_) | Shift::Part(_) => Some(column),
    }
}

fn column_after_cut(column: Col, cut: Cut) -> Option<Col> {
    let [source, target] = [cut.source(), cut.target()].map(|area| area.lines(Axis::Column));
    let index = column.index();
    if source.contains(index) {
        return Col::new(index - source.first() + target.first());
    }

    (!target.contains(index)).then_some(column)
}

#[cfg(test)]
mod tests;
