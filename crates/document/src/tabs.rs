use std::rc::Rc;

use crate::ids::SheetId;
use crate::record::choice;
use crate::record::record;
use crate::record::whole_number;
use crate::record::write_list_with;
use crate::record::Input;
use crate::record::Record;
use crate::sheet_name::SheetName;
use crate::style::Color;
use crate::text_rules::is_within;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::SheetNameKey;

choice! {
    SheetVisibility {
        Visible = "visible",
        Hidden = "hidden",
        /// Excel's Unhide dialog doesn't list it.
        VeryHidden = "veryHidden",
    }
}

choice! {
    #[derive(Default)]
    SheetKind {
        #[default]
        Worksheet = "worksheet",
        /// Shows charts and dashboard items, and has no cells, rows or columns.
        Dashboard = "dashboard",
    }
}

record! {
    Tab {
        sheet_id: SheetId = "sheetId",
        name: SheetName = "name",
        visibility: SheetVisibility = "visibility",
        /// It never changes.
        kind: SheetKind = "kind",
        color: Option<Color> = "color",
    }
}

whole_number! {
    /// Where a tab stands among all tabs, hidden ones too, counted from 0.
    TabIndex(u32), 0..=9_999
}

impl TabIndex {
    pub(crate) const fn place(self) -> usize {
        usize_from_u32(self.get())
    }
}

/// The sheets of a workbook in the order of their tabs. Ids and names are each
/// used once, and a workbook that has sheets shows at least one.
///
/// The list is shared, as each undo step keeps the one of its time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::rc_buffer,
    reason = "a file adds thousands of sheets one by one, and a slice would be copied for each"
)]
pub struct Tabs(Rc<Vec<Tab>>);

/// `place` counts from 0, among all tabs, hidden ones too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabChange {
    Add {
        place: usize,
        tab: Tab,
    },
    Remove {
        sheet_id: SheetId,
    },
    Rename {
        sheet_id: SheetId,
        name: SheetName,
    },
    /// `place` is where the tab is afterwards.
    Move {
        sheet_id: SheetId,
        place: usize,
    },
    Show {
        sheet_id: SheetId,
        visibility: SheetVisibility,
    },
    Paint {
        sheet_id: SheetId,
        color: Option<Color>,
    },
}

impl TabChange {
    pub(crate) const fn added_tab(&self) -> Option<&Tab> {
        if let Self::Add { tab, .. } = self {
            Some(tab)
        } else {
            None
        }
    }

    pub(crate) const fn added_tab_mut(&mut self) -> Option<&mut Tab> {
        if let Self::Add { tab, .. } = self {
            Some(tab)
        } else {
            None
        }
    }

    pub(crate) const fn sheet_id(&self) -> &SheetId {
        match self {
            Self::Add { tab, .. } => &tab.sheet_id,
            Self::Remove { sheet_id }
            | Self::Rename { sheet_id, .. }
            | Self::Move { sheet_id, .. }
            | Self::Show { sheet_id, .. }
            | Self::Paint { sheet_id, .. } => sheet_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabRefusal {
    NotFound(SheetId),
    IdInUse(SheetId),
    /// The sheet that has the name.
    NameInUse(SheetId),
    /// There is no such place among the tabs.
    NoSuchPlace(usize),
    NoVisibleSheet,
    TooManySheets,
}

impl TabRefusal {
    pub(crate) const NOT_FOUND: &str = "sheet-not-found";

    /// The stable name of the reason, for programs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => Self::NOT_FOUND,
            Self::IdInUse(_) => "sheet-id-in-use",
            Self::NameInUse(_) => "sheet-name-in-use",
            Self::NoSuchPlace(_) => "no-such-place",
            Self::NoVisibleSheet => "no-visible-sheet",
            Self::TooManySheets => "too-many-sheets",
        }
    }

    /// The sheet that is missing or in the way.
    #[must_use]
    pub const fn sheet_id(&self) -> Option<&SheetId> {
        match self {
            Self::NotFound(sheet_id) | Self::IdInUse(sheet_id) | Self::NameInUse(sheet_id) => {
                Some(sheet_id)
            }
            Self::NoSuchPlace(_) | Self::NoVisibleSheet | Self::TooManySheets => None,
        }
    }
}

impl Tabs {
    /// Excel has no limit of its own, and nobody finds a tab among this many.
    pub const COUNT_MAX: usize = 10_000;

    /// Those of a workbook that exists. Only changes are checked.
    pub fn of_file(tabs: impl IntoIterator<Item = Tab>) -> Self {
        Self(Rc::new(tabs.into_iter().collect()))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Tab] {
        &self.0
    }

    #[must_use]
    pub fn tab(&self, sheet_id: &SheetId) -> Option<&Tab> {
        self.0.iter().find(|tab| tab.sheet_id == *sheet_id)
    }

    #[must_use]
    pub fn place(&self, sheet_id: &SheetId) -> Option<usize> {
        self.0.iter().position(|tab| tab.sheet_id == *sheet_id)
    }

    /// `key` is what `sheet_name_key` gives for a name.
    #[must_use]
    pub fn sheet_id_of_name_key(&self, key: &SheetNameKey) -> Option<&SheetId> {
        let named = self.0.iter().find(|tab| tab.name.key() == key);
        named.map(|tab| &tab.sheet_id)
    }

    /// Excel's name for a copy: `Plan` gives `Plan (2)`, and a number in brackets counts up,
    /// so `Plan(2)` gives `Plan(3)`. A name that would get too long loses characters before
    /// the number.
    #[must_use]
    pub(crate) fn free_name_like(&self, name: &SheetName) -> SheetName {
        let (start, space, mut number) = match numbered(name.as_str()) {
            Some((start, number)) => (start, "", number.saturating_add(1)),
            None => (name.as_str(), " ", 2),
        };

        loop {
            let suffix = format!("{space}({number})");
            let mut text = start.to_owned();
            while !is_within(&text, SheetName::UNITS_MAX.saturating_sub(suffix.len())) {
                text.pop();
            }
            let candidate = SheetName::kept(&(text + &suffix));
            if self.sheet_id_of_name_key(candidate.key()).is_none() {
                return candidate;
            }
            number = number.saturating_add(1);
        }
    }

    /// The tabs of `Sheet1:Sheet3!A1`, hidden ones too. The two sheets may come
    /// in either order. `None` when one of them isn't in the workbook.
    #[must_use]
    pub fn between(&self, one: &SheetId, other: &SheetId) -> Option<&[Tab]> {
        let (one_place, other_place) = (self.place(one)?, self.place(other)?);
        self.0
            .get(one_place.min(other_place)..=one_place.max(other_place))
    }

    /// Makes the changes in their order and returns those that undo them. The
    /// tabs only have to be valid after all of them, so two sheets can swap
    /// names. A refusal leaves everything as it was.
    pub fn change(&mut self, changes: Vec<TabChange>) -> Result<Vec<TabChange>, TabRefusal> {
        let mut undo = Vec::with_capacity(changes.len());
        let mut outcome = Ok(());
        for change in changes {
            if let Some(sheet_id) = added_again(&change, &undo) {
                outcome = Err(TabRefusal::IdInUse(sheet_id));
                break;
            }

            match self.apply(change) {
                Ok(previous) => undo.push(previous),
                Err(refusal) => {
                    outcome = Err(refusal);
                    break;
                }
            }
        }

        undo.reverse();
        match outcome.and_then(|()| self.check(&undo)) {
            Ok(()) => Ok(undo),
            Err(refusal) => {
                self.take_back(undo);
                Err(refusal)
            }
        }
    }

    fn take_back(&mut self, undo: Vec<TabChange>) {
        for change in undo {
            let taken_back = self.apply(change);
            debug_assert!(taken_back.is_ok(), "the undo of a change that was made");
        }
    }

    /// Checks only what the change itself needs, and leaves the names alone. Returns the
    /// change that undoes it.
    pub(crate) fn apply(&mut self, change: TabChange) -> Result<TabChange, TabRefusal> {
        match change {
            TabChange::Add { place, tab } => {
                // Before the search, which takes long among so many.
                if self.0.len() >= Self::COUNT_MAX {
                    return Err(TabRefusal::TooManySheets);
                }

                if self.tab(&tab.sheet_id).is_some() {
                    return Err(TabRefusal::IdInUse(tab.sheet_id));
                }

                if place > self.0.len() {
                    return Err(TabRefusal::NoSuchPlace(place));
                }

                let sheet_id = tab.sheet_id.clone();
                self.own_list().insert(place, tab);
                Ok(TabChange::Remove { sheet_id })
            }
            TabChange::Remove { sheet_id } => {
                let place = self.known_place(&sheet_id)?;
                let tab = self.own_list().remove(place);
                Ok(TabChange::Add { place, tab })
            }
            TabChange::Rename { sheet_id, name } => {
                let place = self.known_place(&sheet_id)?;
                let previous = std::mem::replace(&mut self.own_list()[place].name, name);
                Ok(TabChange::Rename {
                    sheet_id,
                    name: previous,
                })
            }
            TabChange::Move { sheet_id, place } => {
                let from = self.known_place(&sheet_id)?;
                if place >= self.0.len() {
                    return Err(TabRefusal::NoSuchPlace(place));
                }

                let tabs = self.own_list();
                let tab = tabs.remove(from);
                tabs.insert(place, tab);
                Ok(TabChange::Move {
                    sheet_id,
                    place: from,
                })
            }
            TabChange::Show {
                sheet_id,
                visibility,
            } => {
                let place = self.known_place(&sheet_id)?;
                let previous =
                    std::mem::replace(&mut self.own_list()[place].visibility, visibility);
                Ok(TabChange::Show {
                    sheet_id,
                    visibility: previous,
                })
            }
            TabChange::Paint { sheet_id, color } => {
                let place = self.known_place(&sheet_id)?;
                let previous = std::mem::replace(&mut self.own_list()[place].color, color);
                Ok(TabChange::Paint {
                    sheet_id,
                    color: previous,
                })
            }
        }
    }

    /// Copies the list when an undo step still has it.
    fn own_list(&mut self) -> &mut Vec<Tab> {
        Rc::make_mut(&mut self.0)
    }

    fn known_place(&self, sheet_id: &SheetId) -> Result<usize, TabRefusal> {
        self.place(sheet_id)
            .ok_or_else(|| TabRefusal::NotFound(sheet_id.clone()))
    }

    /// `undo` takes back the changes that led here.
    fn check(&self, undo: &[TabChange]) -> Result<(), TabRefusal> {
        let is_visible = |tab: &Tab| tab.visibility == SheetVisibility::Visible;
        if !self.0.is_empty() && !self.0.iter().any(is_visible) {
            return Err(TabRefusal::NoVisibleSheet);
        }

        if !self.has_name_twice() {
            return Ok(());
        }

        // Only a new name can be another sheet's.
        let newly_named = undo.iter().filter_map(|change| match change {
            TabChange::Remove { sheet_id } | TabChange::Rename { sheet_id, .. } => {
                self.tab(sheet_id)
            }
            TabChange::Add { .. }
            | TabChange::Move { .. }
            | TabChange::Show { .. }
            | TabChange::Paint { .. } => None,
        });
        for tab in newly_named {
            let mut others = self.0.iter().filter(|other| other.sheet_id != tab.sheet_id);
            if let Some(other) = others.find(|other| other.name.key() == tab.name.key()) {
                return Err(TabRefusal::NameInUse(other.sheet_id.clone()));
            }
        }

        Ok(())
    }

    /// Sorted, because a file can bring thousands of sheets in one change.
    fn has_name_twice(&self) -> bool {
        let mut keys: Vec<_> = self.0.iter().map(|tab| tab.name.key()).collect();
        keys.sort_unstable();
        keys.windows(2).any(|pair| pair[0] == pair[1])
    }
}

/// As one instance of the engine gives them to another. Nothing is checked again.
impl Record for Tabs {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self(Rc::new(input.list(Self::COUNT_MAX)))
    }

    fn write(&self, out: &mut String) {
        write_list_with(out, self.0.iter(), Tab::write);
    }
}

/// `Plan (7)` as `Plan ` and 7.
fn numbered(name: &str) -> Option<(&str, u32)> {
    let (start, digits) = name.strip_suffix(')')?.rsplit_once('(')?;
    let is_number = !digits.starts_with(['0', '+']);
    let number = digits.parse().ok().filter(|_| is_number)?;
    Some((start, number))
}

/// The sheet that `change` adds although the changes before it removed it: the
/// new sheet would get what was on the old one.
fn added_again(change: &TabChange, undo: &[TabChange]) -> Option<SheetId> {
    let TabChange::Add { tab: added, .. } = change else {
        return None;
    };

    let was_removed = undo.iter().any(
        |before| matches!(before, TabChange::Add { tab, .. } if tab.sheet_id == added.sheet_id),
    );
    was_removed.then(|| added.sheet_id.clone())
}

#[cfg(test)]
mod tests;
