use super::field::{PivotFieldId, PivotItems};
use super::PivotCaption;
use crate::record::finite_number::FiniteNumber;
use crate::record::{checked_list, choice, decimal_number, one_of, record, whole_number};

const GROUP_COUNT_MAX: usize = 10_000;
const ITEM_COUNT_MAX: usize = 10_000;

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
    PivotNamedGroups of PivotNamedGroup, up to GROUP_COUNT_MAX, if |groups: &[PivotNamedGroup]| {
        let item_count: usize = groups.iter().map(|group| group.items.as_slice().len()).sum();

        item_count <= ITEM_COUNT_MAX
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
