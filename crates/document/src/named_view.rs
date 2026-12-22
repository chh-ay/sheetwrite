use sheetwrite_base::{Axis, Shift};

use crate::ids::{ObjectId, ObjectScope};
use crate::line_runs::{LineRuns, LineValue};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_list, record};
use crate::sheet_filter::SheetFilter;
use crate::short_text::ShortText;
use crate::tabs::Tabs;

const FILTERS_MAX: usize = 1_024;

record! {
    /// A way to look at a sheet that somebody saved by name, as a sheet view in
    /// Excel. Who uses it sorts, filters and hides rows without changing what
    /// others see; the cells are the same for everybody.
    NamedView {
        id: ObjectId = "id",
        name: ShortText = "name",
        filters: ViewFilters = "filters",
        hidden_rows: LineRuns<HiddenRow> = "hiddenRows",
    }
}

checked_list! {
    /// The sheet's own filter, and one for each table that the view filters.
    ViewFilters of SheetFilter, up to FILTERS_MAX, if are_apart
}

fn are_apart(filters: &[SheetFilter]) -> bool {
    filters.iter().enumerate().all(|(index, filter)| {
        let before = filters.iter().take(index);
        before
            .map(SheetFilter::area)
            .all(|area| !area.intersects(filter.area()))
    })
}

record! {
    #[derive(Default)]
    HiddenRow {
        is_hidden: bool = "isHidden",
    }
}

impl LineValue for HiddenRow {
    const AXIS: Axis = Axis::Row;
}

impl FollowsCells for NamedView {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let shift = match (scope, moved.shift_on_sheet()) {
            (ObjectScope::Sheet(own_sheet_id), Some((sheet_id, shift)))
                if own_sheet_id == sheet_id =>
            {
                shift
            }
            _ => return AfterMove::Same,
        };

        let after = self.after_shift(shift);
        if after == *self {
            return AfterMove::Same;
        }

        AfterMove::Changed {
            on_own_sheet: Some(after),
            on_target_sheet: None,
        }
    }
}

impl NamedView {
    fn after_shift(&self, shift: Shift) -> Self {
        let own_filters = self.filters.as_slice().iter();
        let filters = own_filters
            .filter_map(|filter| filter.after_shift(shift))
            .collect();

        let mut hidden_rows = self.hidden_rows.clone();
        if let Shift::Lines(lines) = shift {
            if lines.axis() == Axis::Row {
                hidden_rows.follow(lines);
            }
        }

        Self {
            filters: ViewFilters(filters),
            hidden_rows,
            ..self.clone()
        }
    }
}
