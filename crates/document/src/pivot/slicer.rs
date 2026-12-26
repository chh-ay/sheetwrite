//! Floating objects that filter pivots. They keep no selection: what the
//! fields of their pivots keep is the selection.

use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::drawing::anchor::Anchor;
use crate::drawing::emu::Emu;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::pivot::PivotFieldId;
use crate::record::repeats::first_repeat;
use crate::record::short_text::ShortText;
use crate::record::{checked_list, choice, record, whole_number};
use crate::sheet::tabs::Tabs;

const CONNECTION_COUNT_MAX: usize = 1_000;

record! {
    SlicerConnection {
        pivot_id: ObjectId = "pivotId",
        /// The field of that pivot which is filtered.
        field_id: PivotFieldId = "fieldId",
    }
}

checked_list! {
    /// One of a pivot that was removed is skipped.
    SlicerConnections of SlicerConnection, up to CONNECTION_COUNT_MAX, if |connections: &[SlicerConnection]| {
        first_repeat(connections.len(), &|one, other| {
            connections[one].pivot_id.cmp(&connections[other].pivot_id)
        })
        .is_none()
    }
}

whole_number! {
    SlicerColumnCount(u16), 1..=20_000
}

choice! {
    /// For items that have no rows under the other filters.
    ItemsWithoutData {
        Hidden = "hidden",
        /// Like all others.
        Shown = "shown",
    }
}

record! {
    /// The items of a field as buttons.
    Slicer {
        id: ObjectId = "id",
        name: ShortText = "name",
        /// `None` shows the name of the field.
        caption: Option<ShortText> = "caption",
        hides_header: bool = "hidesHeader",
        anchor: Anchor = "anchor",
        connections: SlicerConnections = "connections",
        /// `None` is 1.
        column_count: Option<SlicerColumnCount> = "columnCount",
        /// `None` is Excel's.
        button_height: Option<Emu> = "buttonHeightInEmu",
        /// `None` fills the slicer.
        button_width: Option<Emu> = "buttonWidthInEmu",
        /// `None` is `SlicerStyleLight1`.
        style: Option<ShortText> = "style",
        is_descending: bool = "descending",
        /// `None` shows them faded, at the end.
        items_without_data: Option<ItemsWithoutData> = "itemsWithoutData",
    }
}

choice! {
    TimelineLevel {
        Years = "years",
        Quarters = "quarters",
        Months = "months",
        Days = "days",
    }
}

record! {
    /// The dates of a field as a band, of which a span is selected.
    Timeline {
        id: ObjectId = "id",
        name: ShortText = "name",
        /// `None` shows the name of the field.
        caption: Option<ShortText> = "caption",
        hides_header: bool = "hidesHeader",
        hides_selection_label: bool = "hidesSelectionLabel",
        hides_level: bool = "hidesLevel",
        hides_scrollbar: bool = "hidesScrollbar",
        anchor: Anchor = "anchor",
        connections: SlicerConnections = "connections",
        /// `None` is months.
        level: Option<TimelineLevel> = "level",
        /// `None` is `TimeSlicerStyleLight1`.
        style: Option<ShortText> = "style",
    }
}

impl FollowsCells for Slicer {
    fn anchor(&self) -> Option<&Anchor> {
        Some(&self.anchor)
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved.follow_anchor(scope, &self.anchor).map(|anchor| Self {
            anchor,
            ..self.clone()
        })
    }
}

impl FollowsCells for Timeline {
    fn anchor(&self) -> Option<&Anchor> {
        Some(&self.anchor)
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved.follow_anchor(scope, &self.anchor).map(|anchor| Self {
            anchor,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests;
