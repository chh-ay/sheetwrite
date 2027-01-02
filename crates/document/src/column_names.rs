//! Names that a program gives columns, so that it finds them again wherever they move.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, Col, Cut, Lines, Shift};

use crate::column_id::ColumnName;
use crate::record::{record, ById, ByIdChange, ByIdPatch, Input, Keyed, Record};
use crate::sort_keys::column_after_shift;

record! {
    NamedColumn {
        name: ColumnName = "name",
        column: Col = "column",
    }
}

impl Keyed for NamedColumn {
    type Key = ColumnName;

    /// A change that gives every column a new name also removes as many old ones.
    const COUNT_MAX: usize = 2 * usize_from_u32(Axis::Column.length());

    fn key(&self) -> &ColumnName {
        &self.name
    }
}

pub type ColumnNameChange = ByIdChange<NamedColumn>;
pub type ColumnNamePatch = ByIdPatch<NamedColumn>;

/// A name stands on a sheet once, and a column has at most one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnNames(ById<NamedColumn>);

impl ColumnNames {
    /// `None` for two entries with the same name or the same column.
    #[must_use]
    pub fn new(columns: Vec<NamedColumn>) -> Option<Self> {
        ById::new(columns).and_then(Self::of_different_columns)
    }

    fn of_different_columns(names: ById<NamedColumn>) -> Option<Self> {
        let mut columns = BTreeSet::new();
        let mut all = names.as_slice().iter();
        let are_different = all.all(|named| columns.insert(named.column));

        are_different.then_some(Self(names))
    }

    #[must_use]
    pub const fn as_slice(&self) -> &[NamedColumn] {
        self.0.as_slice()
    }

    #[must_use]
    pub fn name_of(&self, column: Col) -> Option<&ColumnName> {
        let mut names = self.as_slice().iter();
        names
            .find(|named| named.column == column)
            .map(|named| &named.name)
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.0.as_slice().is_empty()
    }

    pub(crate) fn to_patch(&self) -> ColumnNamePatch {
        self.0.to_patch()
    }

    /// Whether the change would change nothing.
    pub(crate) fn has(&self, patch: &ColumnNamePatch) -> bool {
        patch.as_slice().iter().all(|change| match change {
            ColumnNameChange::Put(named) => self.0.get(&named.name) == Some(named),
            ColumnNameChange::Remove(name) => self.0.get(name).is_none(),
        })
    }

    /// A new name replaces the one that its column has, also when two people named it at
    /// the same time: the later one stays. Returns the patch that undoes it.
    pub(crate) fn change(&mut self, patch: &ColumnNamePatch) -> Option<ColumnNamePatch> {
        let whole = self.with_replaced_names(patch)?;
        self.0.apply(&whole)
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
        let after = self.0.with_each(|named| named.after(shift));
        let lost = self.to_patch().with_each(|change| match change {
            ColumnNameChange::Put(named) if named.after(shift).is_none() => Some(change.clone()),
            ColumnNameChange::Put(_) | ColumnNameChange::Remove(_) => None,
        });

        (Self(after), lost)
    }

    /// Takes out the names of `columns`, which are cut to another sheet.
    pub(crate) fn cut(&mut self, columns: Lines) -> Self {
        let is_cut = |named: &NamedColumn| columns.contains(named.column.index());
        let taken = self
            .0
            .with_each(|named| is_cut(named).then(|| named.clone()));
        self.0 = self
            .0
            .with_each(|named| (!is_cut(named)).then(|| named.clone()));

        Self(taken)
    }

    /// Puts in the names of columns cut from another sheet, except those that a column here
    /// already has. Returns what an undo has to change after it has cut the cells back.
    pub(crate) fn paste(&mut self, names: &Self, cut: Cut) -> ColumnNamePatch {
        let replaced = self.cut(cut.target().lines(Axis::Column));
        let arriving = names.to_patch().with_each(|change| match change {
            ColumnNameChange::Put(named) if self.0.get(&named.name).is_none() => {
                named.after(Shift::Cut(cut)).map(ColumnNameChange::Put)
            }
            ColumnNameChange::Put(_) | ColumnNameChange::Remove(_) => None,
        });
        self.0.apply(&arriving);

        replaced.to_patch()
    }
}

impl NamedColumn {
    /// `None` for a column that is removed or that whole cut columns replace.
    fn after(&self, shift: Shift) -> Option<Self> {
        let column = match shift {
            Shift::Lines(lines) if lines.axis() == Axis::Column => {
                column_after_shift(self.column, lines, None)?
            }
            Shift::Cut(cut) if cut.source().lines(Axis::Row).is_whole_sheet() => {
                column_after_cut(self.column, cut)?
            }
            Shift::Lines(_) | Shift::Cut(_) | Shift::Part(_) => self.column,
        };

        Some(Self {
            column,
            ..self.clone()
        })
    }
}

impl ColumnNamePatch {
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
        let after = self.with_each(|change| {
            let ColumnNameChange::Put(named) = change else {
                return Some(change.clone());
            };
            let moved = named.after(shift);
            has_lost |= moved.is_none();
            Some(moved.map_or_else(
                || ColumnNameChange::Remove(named.name.clone()),
                ColumnNameChange::Put,
            ))
        });
        (after, has_lost)
    }

    /// What somebody else named stays theirs, whether by its name or by its column.
    pub(crate) fn without_names_of(&self, others: &Self) -> Self {
        let their_columns: BTreeSet<Col> = others.new_columns().map(|named| named.column).collect();
        self.with_each(|change| {
            let is_theirs = match change {
                ColumnNameChange::Put(named) => their_columns.contains(&named.column),
                ColumnNameChange::Remove(_) => false,
            };
            (!is_theirs && !others.is_about(change.key())).then(|| change.clone())
        })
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

impl Record for ColumnNames {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return Self::default();
        }

        let names = ById::read(input);
        input.checked(Self::of_different_columns(names), Self::default)
    }

    fn write(&self, out: &mut String) {
        self.0.write(out);
    }

    fn is_left_out(&self) -> bool {
        self.is_empty()
    }
}

#[cfg(test)]
mod tests;
