//! What a chart draws. Whoever draws it needs nothing else of the workbook.

use sheetwrite_document::{NumberFormat, PivotSeriesKey, ScalarValue, SeriesFormat, SheetArea};

/// Whoever takes an unfinished answer for a finished one doesn't compile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    Final(T),
    Unfinished { so_far: T, missing: Missing },
}

/// What an answer waits for, at least one area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    waiting: Vec<SheetArea>,
}

impl Missing {
    pub(crate) fn new(waiting: Vec<SheetArea>) -> Option<Self> {
        (!waiting.is_empty()).then_some(Self { waiting })
    }

    /// Each has a cell that isn't loaded, or a formula that waits for one or for its code.
    #[must_use]
    pub fn waiting(&self) -> &[SheetArea] {
        &self.waiting
    }
}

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
    /// Several for a pivot with several column fields. None at all when the chart gives no name:
    /// "Series 1" is a text in the reader's language.
    pub name: Vec<Label>,
    pub look: SeriesFormat,
    /// `None` is a gap: an empty cell, a text or an error.
    pub values: Vec<Option<f64>>,
    /// One for each value.
    pub value_formats: Vec<FormatPlace>,
    /// Of the first column with values. `None` for the reader's own.
    pub number_locale: Option<String>,
    pub categories: Option<CategoriesPlace>,
    /// More than there are in `values` when the reader asked for fewer. Rows and columns after
    /// the sheet's last stored ones don't count.
    pub point_count: u64,
    /// A source was deleted, or it is a name that isn't one range.
    pub has_lost_source: bool,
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
