use super::format::{ChartShape, Marker};
use super::labels::DataLabels;
use super::Grouping;
use crate::cell_reference::CellReference;
use crate::finite_number::FiniteNumber;
use crate::ids::ObjectId;
use crate::record::{checked_list, choice, one_of, record};
use crate::short_text::ShortText;

one_of! {
    SeriesName {
        Text(ShortText) = "text",
        Cells(CellReference) = "cells",
    }
}

one_of! {
    SeriesValue {
        Number(FiniteNumber) = "number",
        Text(ShortText) = "text",
    }
}

/// As many as a chart draws points.
const VALUE_COUNT_MAX: usize = 10_000;

checked_list! {
    /// Values typed into the chart itself. `None` is a gap.
    SeriesValues of Option<SeriesValue>, up to VALUE_COUNT_MAX
}

one_of! {
    SeriesSource {
        Values(SeriesValues) = "values",
        Cells(CellReference) = "cells",
    }
}

choice! {
    PlotType {
        Column = "column",
        Line = "line",
        Area = "area",
    }
}

record! {
    /// How a series of a combined chart is drawn.
    OwnPlot {
        plot_type: PlotType = "plotType",
        grouping: Option<Grouping> = "grouping",
    }
}

record! {
    ChartSeries {
        name: Option<SeriesName> = "name",
        values: SeriesSource = "values",
        /// Several columns or rows give several levels of labels.
        categories: Option<SeriesSource> = "categories",
        shape: ChartShape = "shape",
        marker: Marker = "marker",
        is_smooth: bool = "smooth",
        /// In place of the chart's.
        data_labels: Option<DataLabels> = "dataLabels",
        own_plot: Option<OwnPlot> = "ownPlot",
        is_on_secondary_axis: bool = "secondaryAxis",
    }
}

/// As many as Excel draws.
const SERIES_COUNT_MAX: usize = 255;

checked_list! {
    /// In the order they are drawn.
    SeriesList of ChartSeries, up to SERIES_COUNT_MAX
}

checked_list! {
    /// The places of the pivot's value fields, each once.
    ValueFields of u32,
    up to SERIES_COUNT_MAX,
    if |fields: &[u32]| {
        fields.iter().enumerate().all(|(place, field)| !fields[..place].contains(field))
    }
}

record! {
    /// A chart keeps the pivot's id when the pivot is removed, and shows no data
    /// until it is back.
    PivotChartData {
        pivot_id: ObjectId = "pivotId",
        /// Without them, all value fields are shown.
        value_fields: Option<ValueFields> = "valueFields",
    }
}

/// Such as following a move.
type ReferenceChange<'c> = &'c dyn Fn(&CellReference) -> CellReference;

impl SeriesSource {
    fn with_reference(&self, change: ReferenceChange<'_>) -> Self {
        match self {
            Self::Cells(cells) => Self::Cells(change(cells)),
            Self::Values(_) => self.clone(),
        }
    }
}

impl SeriesList {
    pub(super) fn with_references(&self, change: ReferenceChange<'_>) -> Self {
        let changed = self.0.iter().map(|series| ChartSeries {
            name: series.name.as_ref().map(|name| match name {
                SeriesName::Cells(cells) => SeriesName::Cells(change(cells)),
                SeriesName::Text(_) => name.clone(),
            }),
            values: series.values.with_reference(change),
            categories: series
                .categories
                .as_ref()
                .map(|categories| categories.with_reference(change)),
            ..series.clone()
        });

        Self(changed.collect())
    }
}
