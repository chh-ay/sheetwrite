use sheetwrite_base::Area;

use crate::areas::Areas;
use crate::ids::ObjectScope;
use crate::link::LinkTarget;
use crate::merge::MergeArea;
use crate::moved_cells::LineEdit;
use crate::object::DocumentObject;

/// Where inserted or removed lines take an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shifted {
    Same,
    To(Places),
    /// The edit back doesn't restore it, it is on more than one area, or it has a
    /// formula.
    NeedsRecord,
}

/// The area that the object is on, and the one that it points to. `None` for one
/// that the edit doesn't concern.
type Places = [Option<Area>; 2];

impl DocumentObject {
    /// `None` when it is on several areas, or also points to cells or reads them.
    pub(crate) fn only_place(&self) -> Option<Area> {
        match self {
            Self::Link(link) if matches!(link.target, LinkTarget::Cells(_)) => None,
            Self::ProtectedRange(range) if range.locked_when.is_some() => None,
            Self::Note(_)
            | Self::Merge(_)
            | Self::Link(_)
            | Self::ProtectedRange(_)
            | Self::SpillHolder(_) => self.own_area(),
            Self::OnDemand(_) => None,
        }
    }

    fn own_area(&self) -> Option<Area> {
        match self {
            Self::Note(note) => Some(Area::new(note.cell, note.cell)),
            Self::Merge(merge) => Some(merge.area.area()),
            Self::Link(link) => only_area(&link.areas),
            Self::ProtectedRange(range) => only_area(&range.areas),
            Self::SpillHolder(holder) => Some(Area::new(holder.cell, holder.cell)),
            Self::OnDemand(_) => None,
        }
    }

    /// Costs no memory, unlike [`Self::after_move`].
    pub(crate) fn shifted(&self, scope: &ObjectScope, edit: &LineEdit) -> Shifted {
        let is_here = matches!(scope, ObjectScope::Sheet(sheet_id) if edit.is_on(sheet_id));
        let own = self.own_area();
        let has_formula = match self {
            Self::ProtectedRange(range) => range.locked_when.is_some(),
            Self::OnDemand(_) => true,
            Self::Note(_) | Self::Link(_) | Self::Merge(_) | Self::SpillHolder(_) => false,
        };
        if has_formula || (is_here && own.is_none()) {
            return Shifted::NeedsRecord;
        }

        let target = if let Self::Link(link) = self {
            target_area(&link.target, edit)
        } else {
            None
        };

        let before = [own.filter(|_| is_here), target];
        let after = before.map(|place| place.map(|area| edit.carry(area)));
        if after.contains(&Some(None)) {
            return Shifted::NeedsRecord;
        }

        let places = after.map(Option::flatten);
        if places == before {
            Shifted::Same
        } else {
            Shifted::To(places)
        }
    }

    pub(crate) fn shift_to(&mut self, [own, target]: Places) {
        if let Some(area) = own {
            match self {
                Self::Note(note) => note.cell = area.first(),
                Self::Merge(merge) => merge.area = MergeArea::new(area).unwrap_or(merge.area),
                Self::Link(link) => link.areas.move_only(area),
                Self::ProtectedRange(range) => range.areas.move_only(area),
                Self::SpillHolder(holder) => holder.cell = area.first(),
                Self::OnDemand(_) => {}
            }
        }

        if let (Self::Link(link), Some(area)) = (self, target) {
            if let LinkTarget::Cells(cells) = &mut link.target {
                cells.area = area;
            }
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

fn target_area(target: &LinkTarget, edit: &LineEdit) -> Option<Area> {
    if let LinkTarget::Cells(cells) = target {
        edit.is_on(&cells.sheet_id).then_some(cells.area)
    } else {
        None
    }
}
