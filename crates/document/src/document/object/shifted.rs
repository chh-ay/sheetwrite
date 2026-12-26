use sheetwrite_base::place::Area;

use crate::address::areas::Areas;
use crate::cells::merge::MergeArea;
use crate::document::defined_name::NameTarget;
use crate::document::ids::ObjectScope;
use crate::document::object::DocumentObject;
use crate::edit::moved_cells::LineEdit;

/// Where inserted or removed lines take an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shifted {
    Same,
    To(Area),
    /// The edit back doesn't restore it, or it is on more than one area.
    NeedsRecord,
}

impl DocumentObject {
    /// `None` when it is on several areas or on none, and for a table: formulas read
    /// its cells, so the engine has to know which tables moved.
    #[must_use]
    pub fn only_place(&self) -> Option<Area> {
        match self {
            Self::Note(note) => Some(Area::new(note.cell, note.cell)),
            Self::Merge(merge) => Some(merge.area.area()),
            Self::Link(link) => only_area(&link.areas),
            Self::ProtectedRange(range) => only_area(&range.areas),
            Self::SpillHolder(holder) => Some(Area::new(holder.cell, holder.cell)),
            Self::DefinedName(_) | Self::Table(_) | Self::OnDemand(_) => None,
        }
    }

    /// Costs no memory, unlike [`Self::after_move`].
    pub(crate) fn shifted(&self, scope: &ObjectScope, edit: &LineEdit) -> Shifted {
        if self.follows_on_demand() {
            return Shifted::NeedsRecord;
        }

        // Formulas read a name's cells, so the engine has to know which names moved.
        if let Self::DefinedName(name) = self {
            let moves =
                matches!(&name.target, NameTarget::Cells(cells) if edit.is_on(&cells.sheet_id));
            return if moves {
                Shifted::NeedsRecord
            } else {
                Shifted::Same
            };
        }
        if !matches!(scope, ObjectScope::Sheet(sheet_id) if edit.is_on(sheet_id)) {
            return Shifted::Same;
        }

        let before = self.only_place();
        match before.and_then(|area| edit.carry(area)) {
            None => Shifted::NeedsRecord,
            after if after == before => Shifted::Same,
            Some(area) => Shifted::To(area),
        }
    }

    pub(crate) fn shift_to(&mut self, area: Area) {
        match self {
            Self::Note(note) => note.cell = area.first(),
            Self::Merge(merge) => merge.area = MergeArea::new(area).unwrap_or(merge.area),
            Self::Link(link) => link.areas.move_only(area),
            Self::ProtectedRange(range) => range.areas.move_only(area),
            Self::SpillHolder(holder) => holder.cell = area.first(),
            Self::DefinedName(_) | Self::Table(_) | Self::OnDemand(_) => {}
        }
    }
}

fn only_area(areas: &Areas) -> Option<Area> {
    if let [area] = areas.as_slice() {
        Some(*area)
    } else {
        None
    }
}
