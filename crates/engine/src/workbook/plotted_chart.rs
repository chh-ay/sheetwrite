//! What a chart draws. Whoever draws it needs nothing else of the workbook.

use sheetwrite_document::{NumberFormat, PivotSeriesKey, ScalarValue, SeriesFormat};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoChartData {
    NoSuchChart,
    /// The pivot has the data, not the cells.
    OverPivot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlottedChart {
    /// Series with the same categories share them.
    pub categories: Vec<Categories>,
    /// A chart over cells has one for each of its own, in their order, also when the cells are
    /// lost: the automatic colors count them.
    pub series: Vec<PlottedSeries>,
    /// More than there are in `series` when a pivot has more than a chart draws.
    pub series_count: usize,
    pub formats: Vec<NumberFormat>,
}

/// A place in [`PlottedChart::formats`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatPlace(pub usize);

/// A place in [`PlottedChart::categories`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CategoriesPlace(pub usize);

#[derive(Clone, Debug, PartialEq)]
pub struct PlottedSeries {
    /// For a chart over a pivot: under which key its format is saved.
    pub of_pivot: Option<PivotSeriesKey>,
    /// `None` when the chart gives no name: "Series 1" is a text in the reader's language. Several
    /// cells, or column fields of a pivot, give several parts, and an empty cell gives none.
    pub name: Option<Vec<Label>>,
    pub look: SeriesFormat,
    /// `None` is a gap: an empty cell or `#N/A`. As in Excel, a text or another error is 0, but
    /// over a pivot every error is a gap.
    pub values: Vec<Option<f64>>,
    /// One for each value.
    pub value_formats: Vec<FormatPlace>,
    /// Of the first column with values. `None` for the reader's own.
    pub number_locale: Option<String>,
    pub categories: Option<CategoriesPlace>,
    /// More than there are in `values` when the reader asked for fewer. Rows and columns after
    /// the sheet's last stored ones don't count.
    pub point_count: u64,
    /// The worst one. Of two equal ones, that of the values, then that of the categories.
    pub source_problem: Option<SourceProblem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceProblem {
    /// The cells were deleted.
    Gone,
    /// This name doesn't exist or stands for no cells.
    NoArea(String),
    /// A name whose formula calculates the cells, such as `OFFSET`. Nobody calculates it yet.
    NotCalculated,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Categories {
    /// The outermost first. The last one labels each point.
    pub levels: Vec<Vec<Option<Label>>>,
    /// More than there are in a level when the reader asked for fewer.
    pub label_count: u64,
    /// Of the first column with labels, which can differ from that of the values.
    pub number_locale: Option<String>,
}

/// Where there is none, a level has `None`: on an outer level the label before goes on. So
/// `value` is never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub value: ScalarValue,
    pub format: FormatPlace,
}
