use super::field::{PivotFieldId, PivotItems};
use super::PivotCaption;
use crate::finite_number::FiniteNumber;
use crate::record::{checked_list, choice, decimal_number, one_of, record, whole_number};

choice! {
    PivotDatePart {
        Year = "year",
        Quarter = "quarter",
        Month = "month",
        Day = "day",
        Hour = "hour",
        Minute = "minute",
        Second = "second",
    }
}

impl PivotDatePart {
    /// How the caption of a group starts that has none of its own: "Months" in "Months (Date)".
    #[must_use]
    pub const fn caption(self) -> &'static str {
        match self {
            Self::Year => "Years",
            Self::Quarter => "Quarters",
            Self::Month => "Months",
            Self::Day => "Days",
            Self::Hour => "Hours",
            Self::Minute => "Minutes",
            Self::Second => "Seconds",
        }
    }
}

whole_number! {
    GroupedDayCount(u16), 1..=32_767
}

record! {
    PivotDateGroups {
        part: PivotDatePart = "part",
        /// Groups runs of this many days from `start`.
        day_count: Option<GroupedDayCount> = "dayCount",
        /// `None` is the first date of the field.
        start: Option<FiniteNumber> = "start",
        end: Option<FiniteNumber> = "end",
    }
}

decimal_number!(PivotGroupWidth, f64::MIN_POSITIVE..=f64::MAX);

record! {
    PivotNumberGroups {
        width: PivotGroupWidth = "width",
        /// `None` is the smallest number of the field.
        start: Option<FiniteNumber> = "start",
        end: Option<FiniteNumber> = "end",
    }
}

record! {
    PivotNamedGroup {
        name: PivotCaption = "name",
        items: PivotItems = "items",
    }
}

checked_list! {
    /// An item in none of them stays by itself.
    PivotNamedGroups of PivotNamedGroup, up to PivotItems::COUNT_MAX, if |groups: &[PivotNamedGroup]| {
        let item_count: usize = groups.iter().map(|group| group.items.as_slice().len()).sum();

        item_count <= PivotItems::COUNT_MAX
    }
}

one_of! {
    PivotGrouping {
        Dates(PivotDateGroups) = "dates",
        Numbers(PivotNumberGroups) = "numbers",
        Items(PivotNamedGroups) = "items",
    }
}

record! {
    PivotGroup {
        /// The field that is grouped.
        field_id: PivotFieldId = "fieldId",
        grouping: PivotGrouping = "grouping",
    }
}
