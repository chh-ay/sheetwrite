use super::format::{ChartShape, Marker};
use super::labels::DataLabels;
use super::Grouping;
use crate::cell_reference::CellReference;
use crate::finite_number::FiniteNumber;
use crate::ids::ObjectId;
use crate::pivot::AXIS_FIELD_COUNT_MAX;
use crate::record::{checked_list, choice, one_of, record, whole_number};
use crate::repeats::first_repeat;
use crate::scalar_value::ScalarValue;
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
    /// How a series looks, apart from what it shows.
    SeriesFormat {
        shape: ChartShape = "shape",
        marker: Marker = "marker",
        is_smooth: bool = "smooth",
        /// In place of the chart's.
        data_labels: Option<DataLabels> = "dataLabels",
        own_plot: Option<OwnPlot> = "ownPlot",
        is_on_secondary_axis: bool = "secondaryAxis",
    }
}

record! {
    ChartSeries {
        name: Option<SeriesName> = "name",
        values: SeriesSource = "values",
        /// Several columns or rows give several levels of labels.
        categories: Option<SeriesSource> = "categories",
        format: SeriesFormat = "format",
    }
}

/// As many as Excel draws.
const SERIES_COUNT_MAX: usize = 255;

checked_list! {
    /// In the order they are drawn.
    SeriesList of ChartSeries, up to SERIES_COUNT_MAX
}

whole_number! {
    /// The place of a value field among those of its pivot.
    #[derive(PartialOrd, Ord)]
    ValueFieldPosition(u8), 0..=254
}

checked_list! {
    /// Each once.
    ValueFields of ValueFieldPosition,
    up to SERIES_COUNT_MAX,
    if |fields: &[ValueFieldPosition]| {
        fields.iter().enumerate().all(|(place, field)| !fields[..place].contains(field))
    }
}

checked_list! {
    /// One of each of the pivot's column fields, from the outside in.
    PivotSeriesItems of ScalarValue, up to AXIS_FIELD_COUNT_MAX
}

record! {
    /// Which series of a pivot it is. Its name doesn't say that: a renamed item changes it.
    PivotSeriesKey {
        /// A pivot without column fields has none.
        items: Option<PivotSeriesItems> = "items",
        value_field: ValueFieldPosition = "valueField",
    }
}

impl PivotSeriesKey {
    /// No items and an empty list are the same.
    fn parts(&self) -> (ValueFieldPosition, &[ScalarValue]) {
        let items = self.items.as_ref().map(PivotSeriesItems::as_slice);
        (self.value_field, items.unwrap_or_default())
    }
}

record! {
    PivotSeries {
        key: PivotSeriesKey = "key",
        format: SeriesFormat = "format",
    }
}

/// More than a chart draws, because items that aren't shown keep theirs.
const PIVOT_SERIES_COUNT_MAX: usize = 1_024;

checked_list! {
    /// Each series of the pivot once.
    PivotSeriesList of PivotSeries,
    up to PIVOT_SERIES_COUNT_MAX,
    if |list: &[PivotSeries]| {
        first_repeat(list.len(), &|one, other| {
            list[one].key.parts().cmp(&list[other].key.parts())
        })
        .is_none()
    }
}

record! {
    /// A chart keeps the pivot's id when the pivot is removed, and shows no data
    /// until it is back.
    PivotChartData {
        pivot_id: ObjectId = "pivotId",
        /// Without them, all value fields are shown.
        value_fields: Option<ValueFields> = "valueFields",
        /// A series that isn't shown now keeps its format.
        series: Option<PivotSeriesList> = "series",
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
