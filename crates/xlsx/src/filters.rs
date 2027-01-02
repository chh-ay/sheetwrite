//! The filters and sort settings of tables and sheets, which have the same form.

mod read;
mod write;

pub(crate) use read::{
    read_filter, read_sort, written_area, FileFilter, FileSort, FilteredColumn, SortTag,
    SortedColumn,
};
use sheetwrite_document::{ComparisonOperator, DynamicFilter};
pub(crate) use write::{write_filter, write_sort, NewFilterColumn, NewSort, NewSortKey};

use crate::file_words::file_words;

file_words! {
    ComparisonOperator {
        Equal = "equal",
        NotEqual = "notEqual",
        Greater = "greaterThan",
        GreaterOrEqual = "greaterThanOrEqual",
        Less = "lessThan",
        LessOrEqual = "lessThanOrEqual",
    }

    DynamicFilter {
        AboveAverage = "aboveAverage",
        BelowAverage = "belowAverage",
        Tomorrow = "tomorrow",
        Today = "today",
        Yesterday = "yesterday",
        NextWeek = "nextWeek",
        ThisWeek = "thisWeek",
        LastWeek = "lastWeek",
        NextMonth = "nextMonth",
        ThisMonth = "thisMonth",
        LastMonth = "lastMonth",
        NextQuarter = "nextQuarter",
        ThisQuarter = "thisQuarter",
        LastQuarter = "lastQuarter",
        NextYear = "nextYear",
        ThisYear = "thisYear",
        LastYear = "lastYear",
        YearToDate = "yearToDate",
        Quarter1 = "Q1",
        Quarter2 = "Q2",
        Quarter3 = "Q3",
        Quarter4 = "Q4",
        January = "M1",
        February = "M2",
        March = "M3",
        April = "M4",
        May = "M5",
        June = "M6",
        July = "M7",
        August = "M8",
        September = "M9",
        October = "M10",
        November = "M11",
        December = "M12",
    }
}
