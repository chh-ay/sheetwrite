use crate::formula::{Formula, FormulaChange};
use crate::moved_cells::MovedCells;
use crate::record::{checked_list, checked_text, one_of};
use crate::sheet_area::SheetArea;
use crate::tabs::Tabs;
use crate::text_rules::is_within;

one_of! {
    /// The cells that an object reads, as the formula in the file gives them:
    /// `Data!A1:A3`, `(Data!A1:A3,Data!A5)` or a defined name.
    CellReference {
        Areas(ReferencedAreas) = "areas",
        /// It doesn't follow cells: the name itself does.
        Name(ReferenceName) = "name",
    }
}

checked_text! {
    /// A defined name as it was typed, such as `Rate` or `Data!Rate`: a formula with nothing else,
    /// without its `=`.
    ReferenceName: |name: &str| !name.is_empty() && is_within(name, Formula::UNITS_MAX - 1)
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

    /// With another spelling of the name; `None` for areas.
    pub(crate) fn with_name(&self, change: &mut FormulaChange<'_>) -> Option<Self> {
        let Self::Name(name) = self else {
            return None;
        };

        let after = change(&Formula::new(&format!("={}", name.as_str()))?);
        let spelling = after.as_str().strip_prefix('=')?;
        ReferenceName::new(spelling).map(Self::Name)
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
