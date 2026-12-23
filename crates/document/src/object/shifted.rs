use sheetwrite_base::Area;

use crate::areas::Areas;
use crate::defined_name::NameTarget;
use crate::ids::ObjectScope;
use crate::link::LinkTarget;
use crate::merge::MergeArea;
use crate::moved_cells::LineEdit;
use crate::object::DocumentObject;
use crate::sheet_area::SheetArea;

/// Where inserted or removed lines take an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shifted {
    Same,
    To(Places),
    /// The edit back doesn't restore it, or it is on more than one area.
    NeedsRecord,
}

/// The area that the object is on, and the one that it points to. `None` for one
/// that the edit doesn't concern.
type Places = [Option<Area>; 2];

impl DocumentObject {
    /// `None` when it is on several areas or points to cells.
    pub(crate) fn only_place(&self) -> Option<Area> {
        match self {
            Self::Link(link) if matches!(link.target, LinkTarget::Cells(_)) => None,
            Self::Note(_)
            | Self::Merge(_)
            | Self::Link(_)
            | Self::ProtectedRange(_)
            | Self::SpillHolder(_) => self.own_area(),
            Self::DefinedName(_) | Self::OnDemand(_) => None,
        }
    }

    fn own_area(&self) -> Option<Area> {
        match self {
            Self::Note(note) => Some(Area::new(note.cell, note.cell)),
            Self::Merge(merge) => Some(merge.area.area()),
            Self::Link(link) => only_area(&link.areas),
            Self::ProtectedRange(range) => only_area(&range.areas),
            Self::SpillHolder(holder) => Some(Area::new(holder.cell, holder.cell)),
            Self::DefinedName(_) | Self::OnDemand(_) => None,
        }
    }

    /// The cells that it points to.
    fn target(&self) -> Option<&SheetArea> {
        match self {
            Self::Link(link) => match &link.target {
                LinkTarget::Cells(cells) => Some(cells),
                _ => None,
            },
            Self::DefinedName(name) => match &name.target {
                NameTarget::Cells(cells) => Some(cells),
                NameTarget::Formula(_) => None,
            },
            _ => None,
        }
    }

    fn target_mut(&mut self) -> Option<&mut SheetArea> {
        match self {
            Self::Link(link) => match &mut link.target {
                LinkTarget::Cells(cells) => Some(cells),
                _ => None,
            },
            Self::DefinedName(name) => match &mut name.target {
                NameTarget::Cells(cells) => Some(cells),
                NameTarget::Formula(_) => None,
            },
            _ => None,
        }
    }

    /// Costs no memory, unlike [`Self::after_move`].
    pub(crate) fn shifted(&self, scope: &ObjectScope, edit: &LineEdit) -> Shifted {
        let is_here = matches!(scope, ObjectScope::Sheet(sheet_id) if edit.is_on(sheet_id));
        let own = self.own_area();
        // A name is on no cells of its sheet.
        let is_on_several_areas = own.is_none() && !matches!(self, Self::DefinedName(_));
        if self.follows_on_demand() || (is_here && is_on_several_areas) {
            return Shifted::NeedsRecord;
        }

        let target = self
            .target()
            .filter(|cells| edit.is_on(&cells.sheet_id))
            .map(|cells| cells.area);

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
                Self::DefinedName(_) | Self::OnDemand(_) => {}
            }
        }

        if let (Some(cells), Some(area)) = (self.target_mut(), target) {
            cells.area = area;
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
