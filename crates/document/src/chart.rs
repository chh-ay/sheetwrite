//! A chart as the file has it. What is left out is automatic, as in Excel's
//! Format pane.

mod axis;
mod format;
mod labels;
mod series;

pub use axis::AxisBounds;
pub use axis::AxisLabelPosition;
pub use axis::CategoryAxisType;
pub use axis::ChartAxes;
pub use axis::ChartAxis;
pub use axis::MajorUnit;
pub use format::ChartLine;
pub use format::ChartPaint;
pub use format::ChartPalette;
pub use format::ChartShape;
pub use format::ChartText;
pub use format::LineCap;
pub use format::LineCompound;
pub use format::LineDash;
pub use format::LineJoin;
pub use format::Marker;
pub use format::MarkerSize;
pub use format::MarkerSymbol;
pub use labels::ChartLegend;
pub use labels::DataLabelPosition;
pub use labels::DataLabels;
pub use labels::DataTable;
pub use labels::DeletedEntries;
pub use labels::LegendPosition;
pub use series::ChartSeries;
pub use series::OwnPlot;
pub use series::PivotChartData;
pub use series::PivotSeries;
pub use series::PivotSeriesItems;
pub use series::PivotSeriesList;
pub use series::PlotType;
pub use series::SeriesFormat;
pub use series::SeriesList;
pub use series::SeriesName;
pub use series::SeriesSource;
pub use series::SeriesValue;
pub use series::SeriesValues;
pub use series::ValueFieldPosition;
pub use series::ValueFields;

use crate::anchor::Anchor;
use crate::formula::FormulaChange;
use crate::ids::{ObjectId, ObjectScope};
use crate::layer::Layer;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::picture::AltText;
use crate::record::{choice, one_of, record, whole_number};
use crate::short_text::ShortText;
use crate::tabs::Tabs;

choice! {
    ChartType {
        Column = "column",
        Bar = "bar",
        Line = "line",
        Area = "area",
        Pie = "pie",
        Doughnut = "doughnut",
        Scatter = "scatter",
        Radar = "radar",
    }
}

choice! {
    Grouping {
        Stacked = "stacked",
        PercentStacked = "percentStacked",
    }
}

one_of! {
    ChartData {
        Series(SeriesList) = "series",
        Pivot(PivotChartData) = "pivot",
    }
}

whole_number! {
    /// Between two groups of columns, in percent of a column's width.
    GapWidth(u16), 0..=500
}

whole_number! {
    /// Of the columns in one group, in percent of a column's width.
    Overlap(i8), -100..=100
}

whole_number! {
    /// Of a doughnut, in percent of its radius.
    HoleSize(u8), 1..=90
}

whole_number! {
    /// The number of a style in files from before Excel 2013.
    LegacyChartStyle(u8), 1..=48
}

record! {
    Chart changed by field {
        id: ObjectId = "id",
        anchor: Anchor = "anchor",
        layer: Layer = "layer",
        /// As in Excel's Selection Pane, such as "Chart 1".
        name: Option<ShortText> = "name",
        alt_text: Option<AltText> = "altText",
        chart_type: ChartType = "chartType",
        grouping: Option<Grouping> = "grouping",
        data: ChartData = "data",
        title: Option<ShortText> = "title",
        title_text: ChartText = "titleText",
        /// The font of all texts that have none of their own.
        text: ChartText = "text",
        axes: ChartAxes = "axes",
        legend: ChartLegend = "legend",
        data_labels: Option<DataLabels> = "dataLabels",
        data_table: Option<DataTable> = "dataTable",
        palette: Option<ChartPalette> = "palette",
        chart_area: ChartShape = "chartArea",
        plot_area: ChartShape = "plotArea",
        gap_width: Option<GapWidth> = "gapWidthPercent",
        overlap: Option<Overlap> = "overlapPercent",
        hole_size: Option<HoleSize> = "holeSizePercent",
        is_radar_filled: bool = "filledRadar",
        /// The number of an Office chart style, such as 201.
        style_number: Option<u32> = "styleNumber",
        legacy_style: Option<LegacyChartStyle> = "legacyStyle",
    }
}

impl FollowsCells for Chart {
    const PLACE_FIELDS: &'static [&'static str] = &["anchor"];

    fn anchor(&self) -> Option<&Anchor> {
        Some(&self.anchor)
    }

    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        let ChartData::Series(series) = &self.data else {
            return WithoutMissingSheets::Same;
        };

        let left = series.with_references(&mut |reference| reference.without_missing_sheets(tabs));
        if left == *series {
            return WithoutMissingSheets::Same;
        }

        WithoutMissingSheets::Changed(Self {
            data: ChartData::Series(left),
            ..self.clone()
        })
    }

    fn with_names(&self, change: &mut FormulaChange<'_>) -> Option<Self> {
        let ChartData::Series(series) = &self.data else {
            return None;
        };

        let mut has_names = false;
        let changed = series.with_references(&mut |reference| {
            let after = reference.with_name(change);
            has_names |= after.is_some();
            after.unwrap_or_else(|| reference.clone())
        });
        has_names.then(|| Self {
            data: ChartData::Series(changed),
            ..self.clone()
        })
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let followed = Self {
            data: match &self.data {
                ChartData::Series(series) => ChartData::Series(
                    series.with_references(&mut |reference| reference.after_move(moved)),
                ),
                ChartData::Pivot(_) => self.data.clone(),
            },
            ..self.clone()
        };

        match moved.follow_anchor(scope, &self.anchor) {
            AfterMove::Same if followed == *self => AfterMove::Same,
            AfterMove::Same => AfterMove::Changed {
                on_own_sheet: Some(followed),
                on_target_sheet: None,
            },
            changed @ (AfterMove::Changed { .. } | AfterMove::Refused(_)) => {
                changed.map(|anchor| Self {
                    anchor,
                    ..followed.clone()
                })
            }
        }
    }
}

#[cfg(test)]
mod tests;
