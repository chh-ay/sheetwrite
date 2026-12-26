use crate::address::sheet_area::SheetArea;
use crate::edit::moved_cells::MovedCells;
use crate::record::short_text::ShortText;
use crate::record::{checked_list, one_of};
use crate::sheet::tabs::Tabs;

one_of! {
    /// The cells that an object reads, as the formula in the file gives them:
    /// `Data!A1:A3`, `(Data!A1:A3,Data!A5)` or a defined name.
    CellReference {
        Areas(ReferencedAreas) = "areas",
        /// As it was typed. It doesn't follow cells: the name itself does.
        Name(ShortText) = "name",
    }
}

const AREA_COUNT_MAX: usize = 1_024;

checked_list! {
    /// At least one, in the order they are read. One whose cells were deleted is
    /// `None`, which Excel shows as `#REF!`.
    ReferencedAreas of Option<SheetArea>,
    up to AREA_COUNT_MAX,
    if |areas: &[Option<SheetArea>]| !areas.is_empty()
}

impl CellReference {
    /// An area on a sheet that isn't among `tabs` is gone, as if deleted.
    #[must_use]
    pub(crate) fn without_missing_sheets(&self, tabs: &Tabs) -> Self {
        self.with_each_area(|area| tabs.tab(&area.sheet_id).map(|_| area.clone()))
    }

    #[must_use]
    pub(crate) fn after_move(&self, moved: &MovedCells<'_>) -> Self {
        self.with_each_area(|area| moved.follow_reference(area))
    }

    pub(crate) fn with_each_area(&self, change: impl Fn(&SheetArea) -> Option<SheetArea>) -> Self {
        match self {
            Self::Areas(areas) => {
                let changed = areas.0.iter().map(|area| change(area.as_ref()?));
                Self::Areas(ReferencedAreas(changed.collect()))
            }
            Self::Name(_) => self.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
