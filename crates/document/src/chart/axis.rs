use super::format::ChartText;
use crate::record::finite_number::FiniteNumber;
use crate::record::short_text::ShortText;
use crate::record::{choice, decimal_number, record, Fields, Input, ObjectWriter, Record};
use crate::style::FormatCode;

/// Of a value axis. The minimum is below the maximum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AxisBounds {
    minimum: Option<FiniteNumber>,
    maximum: Option<FiniteNumber>,
}

impl AxisBounds {
    #[must_use]
    pub fn new(minimum: Option<FiniteNumber>, maximum: Option<FiniteNumber>) -> Option<Self> {
        let is_ordered = match (minimum, maximum) {
            (Some(least), Some(most)) => least.get() < most.get(),
            _ => true,
        };

        is_ordered.then_some(Self { minimum, maximum })
    }

    #[must_use]
    pub const fn minimum(self) -> Option<FiniteNumber> {
        self.minimum
    }

    #[must_use]
    pub const fn maximum(self) -> Option<FiniteNumber> {
        self.maximum
    }
}

impl Record for AxisBounds {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return Self::default();
        }

        let fields = Fields::open(input, &["minimum", "maximum"]);
        let bounds = Self::new(fields.field("minimum"), fields.field("maximum"));
        input.checked(bounds, Self::default)
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("minimum", &self.minimum);
        object.field("maximum", &self.maximum);
        object.close();
    }

    fn is_left_out(&self) -> bool {
        *self == Self::default()
    }
}

decimal_number! {
    /// Between two labels of a value axis.
    MajorUnit, f64::MIN_POSITIVE..=f64::MAX
}

choice! {
    /// Without one, categories that are all dates make a date axis.
    CategoryAxisType {
        Text = "text",
        Date = "date",
    }
}

choice! {
    /// Without one, the labels are next to the axis.
    AxisLabelPosition {
        Low = "low",
        High = "high",
        None = "none",
    }
}

record! {
    ChartAxis {
        title: Option<ShortText> = "title",
        bounds: AxisBounds = "bounds",
        major_unit: Option<MajorUnit> = "majorUnit",
        number_format: Option<FormatCode> = "numberFormat",
        /// Without a choice, only the value axis has them.
        has_major_gridlines: Option<bool> = "majorGridlines",
        has_minor_gridlines: bool = "minorGridlines",
        is_reversed: bool = "reversed",
        /// Without a choice, only the secondary horizontal axis is hidden.
        is_hidden: Option<bool> = "hidden",
        /// Whether a line starts on the axis. Without a choice, an area does.
        starts_on_tick_mark: Option<bool> = "startOnTickMark",
        category_type: Option<CategoryAxisType> = "categoryType",
        label_position: Option<AxisLabelPosition> = "labelPosition",
        text: ChartText = "text",
    }
}

record! {
    /// By where they are drawn: a bar chart has its values on the horizontal one.
    ChartAxes {
        horizontal: ChartAxis = "horizontal",
        vertical: ChartAxis = "vertical",
        secondary_horizontal: ChartAxis = "secondaryHorizontal",
        secondary_vertical: ChartAxis = "secondaryVertical",
        /// Categories with several levels take one row of labels, not one each.
        are_levels_joined: bool = "joinLabelLevels",
    }
}
