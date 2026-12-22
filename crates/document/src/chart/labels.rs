use super::format::ChartText;
use crate::record::{checked_list, choice, record};
use crate::style::FormatCode;

choice! {
    LegendPosition {
        None = "none",
        Top = "top",
        Right = "right",
        Bottom = "bottom",
        Left = "left",
        TopRight = "topRight",
    }
}

/// As many as a chart draws points.
const ENTRY_COUNT_MAX: usize = 10_000;

checked_list! {
    /// The places of series, or of slices in a pie, in ascending order.
    DeletedEntries of u32,
    up to ENTRY_COUNT_MAX,
    if |entries: &[u32]| entries.is_sorted_by(|one, next| one < next)
}

record! {
    ChartLegend {
        position: Option<LegendPosition> = "position",
        /// It covers a part of the plot, which keeps its full size.
        is_over_plot: bool = "overPlot",
        deleted_entries: Option<DeletedEntries> = "deletedEntries",
        text: ChartText = "text",
    }
}

choice! {
    DataLabelPosition {
        Center = "center",
        InsideEnd = "insideEnd",
        InsideBase = "insideBase",
        OutsideEnd = "outsideEnd",
        Left = "left",
        Right = "right",
        Above = "above",
        Below = "below",
        BestFit = "bestFit",
    }
}

record! {
    DataLabels {
        has_value: bool = "value",
        has_category: bool = "category",
        has_series_name: bool = "seriesName",
        /// Of a pie or a doughnut.
        has_percentage: bool = "percentage",
        position: Option<DataLabelPosition> = "position",
        number_format: Option<FormatCode> = "numberFormat",
        text: ChartText = "text",
    }
}

record! {
    /// The values in a table under the plot. All its borders are drawn unless
    /// they are hidden.
    DataTable {
        has_legend_keys: bool = "legendKeys",
        hides_horizontal_borders: bool = "hideHorizontalBorders",
        hides_vertical_borders: bool = "hideVerticalBorders",
        hides_outline: bool = "hideOutline",
    }
}
