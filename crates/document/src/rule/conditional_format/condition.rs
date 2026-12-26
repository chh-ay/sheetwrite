use super::icon_set::IconSet;
use super::threshold::Threshold;
use crate::cells::formula::Formula;
use crate::cells::formula::FormulaChange;
use crate::record::{
    checked_list, choice, decimal_number, one_of, record, whole_number, Input, Record,
};
use crate::record::{Fields, ObjectWriter};
use crate::rule::comparison::RuleComparison;
use crate::style::Color;

const COLOR_POINT_COUNT_MAX: usize = 3;

choice! {
    CellState {
        Blank = "blank",
        /// Neither blank nor only spaces.
        NotBlank = "notBlank",
        Error = "error",
        NotError = "notError",
        /// Its value occurs more than once in the areas, in any letter case.
        Duplicate = "duplicate",
        Unique = "unique",
    }
}

choice! {
    TextTest {
        Contains = "contains",
        NotContains = "notContains",
        BeginsWith = "beginsWith",
        EndsWith = "endsWith",
    }
}

record! {
    TextCondition {
        test: TextTest = "test",
        text: String = "text",
        matches_case: bool = "matchCase",
    }
}

choice! {
    /// Counted from today.
    RelativePeriod {
        Yesterday = "yesterday",
        Today = "today",
        Tomorrow = "tomorrow",
        LastSevenDays = "last7Days",
        LastWeek = "lastWeek",
        ThisWeek = "thisWeek",
        NextWeek = "nextWeek",
        LastMonth = "lastMonth",
        ThisMonth = "thisMonth",
        NextMonth = "nextMonth",
    }
}

whole_number!(
    /// As Excel offers it.
    RankCount(u16),
    1..=1_000
);

/// The greatest numbers of the areas, or the least. Ties of the last one count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopCondition {
    count: RankCount,
    is_percent: bool,
    pub takes_least: bool,
}

impl TopCondition {
    const PERCENT_MAX: u16 = 100;

    /// `None` for more than 100 percent.
    #[must_use]
    pub fn new(count: RankCount, is_percent: bool) -> Option<Self> {
        (!is_percent || count.get() <= Self::PERCENT_MAX).then_some(Self {
            count,
            is_percent,
            takes_least: false,
        })
    }

    #[must_use]
    pub const fn count(self) -> RankCount {
        self.count
    }

    /// Of the numbers in the areas.
    #[must_use]
    pub const fn is_percent(self) -> bool {
        self.is_percent
    }
}

impl Record for TopCondition {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["count", "percent", "least"]);
        let count = fields.field("count");
        let top = input.checked(Self::new(count, fields.field("percent")), || Self {
            count,
            is_percent: false,
            takes_least: false,
        });

        Self {
            takes_least: fields.field("least"),
            ..top
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("count", &self.count);
        object.field("percent", &self.is_percent);
        object.field("least", &self.takes_least);
        object.close();
    }
}

whole_number!(DeviationCount(u8), 1..=3);

record! {
    /// Numbers above the average of the areas.
    AverageCondition {
        is_below: bool = "below",
        includes_average: bool = "orEqual",
        /// Counted from so many standard deviations away from the average.
        deviations: Option<DeviationCount> = "deviations",
    }
}

record! {
    ColorPoint {
        threshold: Threshold = "at",
        color: Color = "color",
    }
}

checked_list! {
    /// Two or three points, the lowest first. A number between two points gets a
    /// colour between theirs.
    ColorScale of ColorPoint, up to COLOR_POINT_COUNT_MAX, if |points: &[ColorPoint]| points.len() >= 2
}

choice! {
    BarAxis {
        /// In the middle of the cell.
        Middle = "middle",
        /// Every bar starts at the edge of the cell.
        Hidden = "none",
    }
}

decimal_number!(
    /// Of the width of a cell.
    BarPercent,
    0.0..=100.0
);

/// The shortest and the longest bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarLengths {
    shortest: BarPercent,
    longest: BarPercent,
}

impl BarLengths {
    #[must_use]
    pub fn new(shortest: BarPercent, longest: BarPercent) -> Option<Self> {
        (shortest.get() <= longest.get()).then_some(Self { shortest, longest })
    }

    #[must_use]
    pub const fn shortest(self) -> BarPercent {
        self.shortest
    }

    #[must_use]
    pub const fn longest(self) -> BarPercent {
        self.longest
    }
}

impl Record for BarLengths {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["min", "max"]);
        let shortest: BarPercent = fields.field("min");
        let longest: BarPercent = fields.field("max");

        input.checked(Self::new(shortest, longest), || Self { shortest, longest })
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("min", &self.shortest);
        object.field("max", &self.longest);
        object.close();
    }
}

record! {
    DataBar {
        start: Threshold = "min",
        end: Threshold = "max",
        color: Color = "color",
        /// Otherwise the bar fades towards its end.
        is_solid: bool = "solid",
        border: Option<Color> = "border",
        /// `None` is Excel's red.
        negative_color: Option<Color> = "negativeColor",
        negative_border: Option<Color> = "negativeBorder",
        /// `None` is black.
        axis_color: Option<Color> = "axisColor",
        /// `None` puts it where the share of negative numbers does.
        axis: Option<BarAxis> = "axis",
        runs_right_to_left: bool = "rightToLeft",
        /// `None` is from nothing to the whole cell.
        lengths: Option<BarLengths> = "lengths",
        hides_value: bool = "hideValue",
    }
}

one_of! {
    FormatCondition {
        /// Applies where it is true, or a number other than 0.
        Formula(Formula) = "formula",
        /// As Excel compares: a text is greater than any number, and letter case
        /// doesn't count.
        CellValue(RuleComparison) = "cellValue",
        Text(TextCondition) = "text",
        Is(CellState) = "is",
        Date(RelativePeriod) = "date",
        Top(TopCondition) = "top",
        Average(AverageCondition) = "average",
        ColorScale(ColorScale) = "colorScale",
        DataBar(Box<DataBar>) = "dataBar",
        IconSet(IconSet) = "iconSet",
    }
}

impl FormatCondition {
    pub(super) fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        match self {
            Self::Formula(formula) => Self::Formula(change(formula)),
            Self::CellValue(comparison) => Self::CellValue(comparison.with_formulas(change)),
            Self::ColorScale(scale) => Self::ColorScale(scale.with_formulas(change)),
            Self::DataBar(data_bar) => Self::DataBar(Box::new(DataBar {
                start: data_bar.start.with_formula(change),
                end: data_bar.end.with_formula(change),
                ..(**data_bar).clone()
            })),
            Self::IconSet(icons) => Self::IconSet(icons.with_formulas(change)),
            Self::Text(_) | Self::Is(_) | Self::Date(_) | Self::Top(_) | Self::Average(_) => {
                self.clone()
            }
        }
    }
}

impl ColorScale {
    fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        let points = self.0.iter().map(|point| ColorPoint {
            threshold: point.threshold.with_formula(change),
            color: point.color,
        });

        Self(points.collect())
    }
}
