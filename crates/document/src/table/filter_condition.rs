use crate::cells::scalar_value::CellText;
use crate::record::finite_number::FiniteNumber;
use crate::record::text_length::is_within;
use crate::record::{checked_list, checked_text, choice, one_of, record, whole_number};
use crate::style::Color;

/// As many as Excel's list of a column's values shows.
const VALUES_MAX: usize = 10_000;

one_of! {
    /// Which rows a filtered column leaves visible.
    FilterCondition {
        Values(ListedValues) = "values",
        Compare(Comparisons) = "compare",
        Top(TopValues) = "top",
        Dynamic(DynamicFilter) = "dynamic",
        FillColor(FilterColor) = "fillColor",
        FontColor(FilterColor) = "fontColor",
    }
}

record! {
    ListedValues {
        /// As the cells show them, without regard to case.
        texts: ShownTexts = "texts",
        includes_blanks: bool = "includesBlanks",
        periods: DatePeriods = "periods",
    }
}

checked_list! {
    ShownTexts of ShownText, up to VALUES_MAX
}

checked_list! {
    DatePeriods of DatePeriod, up to VALUES_MAX, if are_periods
}

checked_text! {
    ShownText: |text: &str| is_within(text, CellText::UNITS_MAX)
}

record! {
    /// A year, or a part of it: every part needs the one before it.
    DatePeriod {
        year: Year = "year",
        month: Option<Month> = "month",
        day: Option<Day> = "day",
        hour: Option<Hour> = "hour",
        minute: Option<Sixtieth> = "minute",
        second: Option<Sixtieth> = "second",
    }
}

fn are_periods(periods: &[DatePeriod]) -> bool {
    periods.iter().all(|period| {
        let has_part = [
            period.month.is_some(),
            period.day.is_some(),
            period.hour.is_some(),
            period.minute.is_some(),
            period.second.is_some(),
        ];
        has_part.is_sorted_by(|before, after| before >= after)
    })
}

whole_number! {
    Year(u16), 1900..=9999
}

whole_number! {
    Month(u8), 1..=12
}

whole_number! {
    Day(u8), 1..=31
}

whole_number! {
    Hour(u8), 0..=23
}

whole_number! {
    Sixtieth(u8), 0..=59
}

record! {
    Comparisons {
        first: Comparison = "first",
        second: Option<SecondComparison> = "second",
    }
}

record! {
    SecondComparison {
        join: ComparisonJoin = "join",
        comparison: Comparison = "comparison",
    }
}

choice! {
    ComparisonJoin {
        And = "and",
        Or = "or",
    }
}

record! {
    Comparison {
        operator: ComparisonOperator = "operator",
        operand: Operand = "operand",
    }
}

choice! {
    ComparisonOperator {
        Equal = "equal",
        NotEqual = "notEqual",
        Greater = "greater",
        GreaterOrEqual = "greaterOrEqual",
        Less = "less",
        LessOrEqual = "lessOrEqual",
    }
}

one_of! {
    Operand {
        Number(FiniteNumber) = "number",
        /// `*` and `?` are wildcards, and `~` before one makes it a character.
        Text(OperandText) = "text",
    }
}

checked_text! {
    /// An empty one stands for blank cells.
    OperandText: fits_in_a_criterion
}

fn fits_in_a_criterion(text: &str) -> bool {
    is_within(text, 255)
}

record! {
    TopValues {
        count: TopCount = "count",
        counts_percent: bool = "countsPercent",
        takes_lowest: bool = "takesLowest",
    }
}

whole_number! {
    TopCount(u16), 1..=500
}

record! {
    FilterColor {
        /// Left out for the cells without a colour of their own.
        color: Option<Color> = "color",
    }
}

choice! {
    /// Compared with today or with the column's average whenever the filter is
    /// applied. The names are those of the file format.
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

#[cfg(test)]
mod tests;
