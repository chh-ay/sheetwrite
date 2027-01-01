//! What a dashboard sheet shows, in boxes on a grid of 12 columns.

use crate::data_model::ModelColumn;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::pivot::PivotItemChoice;
use crate::record::{one_of, record, Fields, Input, ObjectWriter, Record};
use crate::short_text::ShortText;
use crate::slicer::ItemsWithoutData;
use crate::style::FormatCode;
use crate::tabs::Tabs;

/// Which cells of the grid an item covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DashboardBox {
    column: u8,
    row: u16,
    column_count: u8,
    row_count: u8,
}

impl DashboardBox {
    pub const GRID_COLUMN_COUNT: u8 = 12;
    pub const ROW_COUNT_MAX: u8 = 64;
    /// As many as 64 of the highest items need.
    pub const GRID_ROW_COUNT: u16 = 4_096;

    /// `None` when it doesn't fit in the grid.
    #[must_use]
    pub fn new(column: u8, row: u16, column_count: u8, row_count: u8) -> Option<Self> {
        let is_in_grid = column.saturating_add(column_count) <= Self::GRID_COLUMN_COUNT
            && row.saturating_add(u16::from(row_count)) <= Self::GRID_ROW_COUNT;
        let is_valid = column_count > 0 && (1..=Self::ROW_COUNT_MAX).contains(&row_count);

        (is_in_grid && is_valid).then_some(Self {
            column,
            row,
            column_count,
            row_count,
        })
    }

    #[must_use]
    pub const fn column(self) -> u8 {
        self.column
    }

    #[must_use]
    pub const fn row(self) -> u16 {
        self.row
    }

    #[must_use]
    pub const fn column_count(self) -> u8 {
        self.column_count
    }

    #[must_use]
    pub const fn row_count(self) -> u8 {
        self.row_count
    }

    pub(crate) fn overlaps(self, other: Self) -> bool {
        self.column < other.column + other.column_count
            && other.column < self.column + self.column_count
            && self.row < other.row + u16::from(other.row_count)
            && other.row < self.row + u16::from(self.row_count)
    }
}

impl Record for DashboardBox {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["column", "row", "columnCount", "rowCount"]);
        let row: u32 = fields.field("row");
        let grid_box = u16::try_from(row).ok().and_then(|row_index| {
            Self::new(
                fields.field("column"),
                row_index,
                fields.field("columnCount"),
                fields.field("rowCount"),
            )
        });

        input.checked(grid_box, || Self {
            column: 0,
            row: 0,
            column_count: 1,
            row_count: 1,
        })
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("column", &self.column);
        object.field("row", &u32::from(self.row));
        object.field("columnCount", &self.column_count);
        object.field("rowCount", &self.row_count);
        object.close();
    }
}

record! {
    /// Filters every item that reads its table over relationships.
    DashboardSlicer {
        column: ModelColumn = "column",
        /// `None` keeps every value.
        kept_values: Option<PivotItemChoice> = "keptValues",
        /// `None` shows the name of the column.
        title: Option<ShortText> = "title",
        /// `None` shows them faded.
        items_without_data: Option<ItemsWithoutData> = "itemsWithoutData",
    }
}

record! {
    /// The value of a measure as one large number.
    DashboardMeasure {
        measure_id: ObjectId = "measureId",
        /// `None` shows the name of the measure.
        title: Option<ShortText> = "title",
        number_format: Option<FormatCode> = "numberFormat",
    }
}

one_of! {
    /// An id of an object that isn't there is allowed: the item says so.
    DashboardContent {
        Pivot(ObjectId) = "pivotId",
        /// A chart on the same sheet.
        Chart(ObjectId) = "chartId",
        Slicer(DashboardSlicer) = "slicer",
        Measure(DashboardMeasure) = "measure",
    }
}

record! {
    DashboardItem changed by field {
        id: ObjectId = "id",
        grid_box: DashboardBox = "box",
        content: DashboardContent = "content",
    }
}

impl FollowsCells for DashboardItem {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}

#[cfg(test)]
mod tests;
