//! Time intelligence in a model pivot, checked against Excel's own data
//! model: each expected value is what Microsoft 365 Excel 16.0.20625 on
//! Windows returned through COM for the same model and measure, months
//! down and years across. A dates table holds every day of 2025 and 2026,
//! related to sales by date.

use super::dax_measure_tests::{install_table, settled};
use super::pivot_tests::{ModelSource, PivotPayload};
use super::CellStore;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::value::types::FormulaError;
use crate::value::types::Value;

/// The serial of 2025-01-01, the dates table's first day.
const FIRST_DAY: f64 = 45_658.0;
/// Days in 2025 and 2026.
const DAYS: usize = 730;
/// A sale's year, month, day and amount.
type Sale = (i64, i64, i64, f64);

/// Sales: year, month, day and amount.
const SALES: [Sale; 11] = [
    (2025, 1, 5, 10.0),
    (2025, 1, 20, 5.0),
    (2025, 2, 3, 7.0),
    (2025, 3, 31, 2.0),
    (2025, 4, 1, 9.0),
    (2025, 7, 15, 4.0),
    (2025, 12, 31, 1.0),
    (2026, 1, 5, 20.0),
    (2026, 2, 10, 3.0),
    (2026, 3, 1, 6.0),
    (2026, 7, 1, 8.0),
];

/// Excel's values for a month across both years.
#[derive(Clone, Copy)]
enum MonthTotals {
    Values([Option<f64>; 12]),
    /// Excel refuses dates that are not one run, such as January of two
    /// years; the cell shows `#VALUE!`.
    NotContiguous,
}

/// How sales relate to the dates table, and whether it is a date table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DateLink {
    /// By `Date`, a column of dates: the dates table is a date table
    /// without being marked.
    Date,
    /// By the whole number `DateKey`, the table not marked.
    Key,
    /// By `DateKey`, the table marked as a date table with `Date`.
    KeyMarked,
}

/// A measure and Excel's values: by month and year (2025, 2026), by year,
/// by month across years, and in total (`None` for BLANK).
#[derive(Clone, Copy)]
struct ExcelMeasure {
    name: &'static str,
    formula: &'static str,
    months: [[Option<f64>; 2]; 12],
    years: [Option<f64>; 2],
    month_totals: MonthTotals,
    total: Option<f64>,
}

const MEASURES: [ExcelMeasure; 10] = [
    ExcelMeasure {
        name: "Sales",
        formula: "=SUM(Sales[Amount])",
        months: [
            [Some(15.0), Some(20.0)],
            [Some(7.0), Some(3.0)],
            [Some(2.0), Some(6.0)],
            [Some(9.0), None],
            [None, None],
            [None, None],
            [Some(4.0), Some(8.0)],
            [None, None],
            [None, None],
            [None, None],
            [None, None],
            [Some(1.0), None],
        ],
        years: [Some(38.0), Some(37.0)],
        month_totals: MonthTotals::Values([
            Some(35.0),
            Some(10.0),
            Some(8.0),
            Some(9.0),
            None,
            None,
            Some(12.0),
            None,
            None,
            None,
            None,
            Some(1.0),
        ]),
        total: Some(75.0),
    },
    ExcelMeasure {
        name: "YTD",
        formula: "=TOTALYTD([Sales], Dates[Date])",
        months: [
            [Some(15.0), Some(20.0)],
            [Some(22.0), Some(23.0)],
            [Some(24.0), Some(29.0)],
            [Some(33.0), Some(29.0)],
            [Some(33.0), Some(29.0)],
            [Some(33.0), Some(29.0)],
            [Some(37.0), Some(37.0)],
            [Some(37.0), Some(37.0)],
            [Some(37.0), Some(37.0)],
            [Some(37.0), Some(37.0)],
            [Some(37.0), Some(37.0)],
            [Some(38.0), Some(37.0)],
        ],
        years: [Some(38.0), Some(37.0)],
        month_totals: MonthTotals::Values([
            Some(20.0),
            Some(23.0),
            Some(29.0),
            Some(29.0),
            Some(29.0),
            Some(29.0),
            Some(37.0),
            Some(37.0),
            Some(37.0),
            Some(37.0),
            Some(37.0),
            Some(37.0),
        ]),
        total: Some(37.0),
    },
    ExcelMeasure {
        name: "MTD",
        formula: "=TOTALMTD([Sales], Dates[Date])",
        months: [
            [Some(15.0), Some(20.0)],
            [Some(7.0), Some(3.0)],
            [Some(2.0), Some(6.0)],
            [Some(9.0), None],
            [None, None],
            [None, None],
            [Some(4.0), Some(8.0)],
            [None, None],
            [None, None],
            [None, None],
            [None, None],
            [Some(1.0), None],
        ],
        years: [Some(1.0), None],
        month_totals: MonthTotals::Values([
            Some(20.0),
            Some(3.0),
            Some(6.0),
            None,
            None,
            None,
            Some(8.0),
            None,
            None,
            None,
            None,
            None,
        ]),
        total: None,
    },
    ExcelMeasure {
        name: "QTD",
        formula: "=TOTALQTD([Sales], Dates[Date])",
        months: [
            [Some(15.0), Some(20.0)],
            [Some(22.0), Some(23.0)],
            [Some(24.0), Some(29.0)],
            [Some(9.0), None],
            [Some(9.0), None],
            [Some(9.0), None],
            [Some(4.0), Some(8.0)],
            [Some(4.0), Some(8.0)],
            [Some(4.0), Some(8.0)],
            [None, None],
            [None, None],
            [Some(1.0), None],
        ],
        years: [Some(1.0), None],
        month_totals: MonthTotals::Values([
            Some(20.0),
            Some(23.0),
            Some(29.0),
            None,
            None,
            None,
            Some(8.0),
            Some(8.0),
            Some(8.0),
            None,
            None,
            None,
        ]),
        total: None,
    },
    ExcelMeasure {
        name: "LY",
        formula: "=CALCULATE([Sales], SAMEPERIODLASTYEAR(Dates[Date]))",
        months: [
            [None, Some(15.0)],
            [None, Some(7.0)],
            [None, Some(2.0)],
            [None, Some(9.0)],
            [None, None],
            [None, None],
            [None, Some(4.0)],
            [None, None],
            [None, None],
            [None, None],
            [None, None],
            [None, Some(1.0)],
        ],
        years: [None, Some(38.0)],
        month_totals: MonthTotals::NotContiguous,
        total: Some(38.0),
    },
    ExcelMeasure {
        name: "Prev Month",
        formula: "=CALCULATE([Sales], PREVIOUSMONTH(Dates[Date]))",
        months: [
            [None, Some(1.0)],
            [Some(15.0), Some(20.0)],
            [Some(7.0), Some(3.0)],
            [Some(2.0), Some(6.0)],
            [Some(9.0), None],
            [None, None],
            [None, None],
            [Some(4.0), Some(8.0)],
            [None, None],
            [None, None],
            [None, None],
            [None, None],
        ],
        years: [None, Some(1.0)],
        month_totals: MonthTotals::Values([
            None,
            Some(15.0),
            Some(7.0),
            Some(2.0),
            Some(9.0),
            None,
            None,
            Some(4.0),
            None,
            None,
            None,
            None,
        ]),
        total: None,
    },
    ExcelMeasure {
        name: "Month Ago",
        formula: "=CALCULATE([Sales], DATEADD(Dates[Date], -1, MONTH))",
        months: [
            [None, Some(1.0)],
            [Some(15.0), Some(20.0)],
            [Some(7.0), Some(3.0)],
            [Some(2.0), Some(6.0)],
            [Some(9.0), None],
            [None, None],
            [None, None],
            [Some(4.0), Some(8.0)],
            [None, None],
            [None, None],
            [None, None],
            [None, None],
        ],
        years: [Some(37.0), Some(38.0)],
        month_totals: MonthTotals::NotContiguous,
        total: Some(75.0),
    },
    ExcelMeasure {
        name: "Fiscal YTD",
        formula: "=TOTALYTD([Sales], Dates[Date], \"6/30\")",
        months: [
            [Some(15.0), Some(25.0)],
            [Some(22.0), Some(28.0)],
            [Some(24.0), Some(34.0)],
            [Some(33.0), Some(34.0)],
            [Some(33.0), Some(34.0)],
            [Some(33.0), Some(34.0)],
            [Some(4.0), Some(8.0)],
            [Some(4.0), Some(8.0)],
            [Some(4.0), Some(8.0)],
            [Some(4.0), Some(8.0)],
            [Some(4.0), Some(8.0)],
            [Some(5.0), Some(8.0)],
        ],
        years: [Some(5.0), Some(8.0)],
        month_totals: MonthTotals::Values([
            Some(25.0),
            Some(28.0),
            Some(34.0),
            Some(34.0),
            Some(34.0),
            Some(34.0),
            Some(8.0),
            Some(8.0),
            Some(8.0),
            Some(8.0),
            Some(8.0),
            Some(8.0),
        ]),
        total: Some(8.0),
    },
    ExcelMeasure {
        name: "Quarter Ago",
        formula: "=CALCULATE([Sales], DATEADD(Dates[Date], -1, QUARTER))",
        months: [
            [None, None],
            [None, None],
            [None, Some(1.0)],
            [Some(15.0), Some(20.0)],
            [Some(7.0), Some(3.0)],
            [Some(2.0), Some(6.0)],
            [Some(9.0), None],
            [None, None],
            [None, None],
            [Some(4.0), Some(8.0)],
            [None, None],
            [None, None],
        ],
        years: [Some(37.0), Some(38.0)],
        month_totals: MonthTotals::NotContiguous,
        total: Some(75.0),
    },
    ExcelMeasure {
        name: "Prev Year",
        formula: "=CALCULATE([Sales], PREVIOUSYEAR(Dates[Date]))",
        months: [
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
            [None, Some(38.0)],
        ],
        years: [None, Some(38.0)],
        month_totals: MonthTotals::Values([
            None, None, None, None, None, None, None, None, None, None, None, None,
        ]),
        total: None,
    },
];

/// The serial of a date in the dates table's two years.
fn serial(year: i64, month: i64, day: i64) -> f64 {
    let cumulative = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let month_start = cumulative[usize::try_from(month - 1).unwrap_or(0)];
    FIRST_DAY + f64::from(i32::try_from((year - 2025) * 365 + month_start + day - 1).unwrap_or(0))
}

/// The whole number `yyyymmdd` of a date, as a date key column holds it.
fn date_key(year: i64, month: i64, day: i64) -> f64 {
    f64::from(i32::try_from(year * 10_000 + month * 100 + day).unwrap_or(0))
}

/// Every day of 2025 and 2026 on the `dates` sheet, one per row: date,
/// year, month number, month name and date key.
fn fill_dates(store: &mut CellStore, dates: u32) {
    let names = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut row = 1;
    for year in 2025..=2026 {
        for month in 1..=12 {
            let length = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
                [usize::try_from(month - 1).unwrap_or(0)];
            for day in 1..=length {
                store.set_number(dates, row, 0, serial(year, month, day), 0);
                store.set_number(
                    dates,
                    row,
                    1,
                    f64::from(i32::try_from(year).unwrap_or(0)),
                    0,
                );
                store.set_number(
                    dates,
                    row,
                    2,
                    f64::from(i32::try_from(month).unwrap_or(0)),
                    0,
                );
                store.set_string(
                    dates,
                    row,
                    3,
                    names[usize::try_from(month - 1).unwrap_or(0)],
                    0,
                );
                store.set_number(dates, row, 4, date_key(year, month, day), 0);
                row += 1;
            }
        }
    }
}

/// The dates table, sales and `measures`, with one pivot per measure,
/// months down and years across, on sheets after the tables. Sales relate
/// to the dates as `link` says. A date column record stands for what core
/// sends for a marked date table and for a relationship key of dates.
fn install_model(link: DateLink, measures: &[ExcelMeasure]) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let dates = store.add_sheet(5, DAYS + 1);
    let sales = store.add_sheet(3, SALES.len() + 1);
    let first_output = store.add_sheet(5, 20);
    for _ in 1..measures.len() {
        store.add_sheet(5, 20);
    }
    install_table(
        &mut store,
        dates,
        "Dates",
        &["Date", "Year", "MonthNo", "Month", "DateKey"],
        DAYS,
    );
    install_table(
        &mut store,
        sales,
        "Sales",
        &["Date", "Amount", "DateKey"],
        SALES.len(),
    );
    fill_dates(&mut store, dates);
    for (index, (year, month, day, amount)) in SALES.iter().enumerate() {
        store.set_number(sales, index + 1, 0, serial(*year, *month, *day), 0);
        store.set_number(sales, index + 1, 1, *amount, 0);
        store.set_number(sales, index + 1, 2, date_key(*year, *month, *day), 0);
    }
    let key = if link == DateLink::Date {
        "Date"
    } else {
        "DateKey"
    };
    let mut model: Vec<String> = ["r1", "Sales", key, "Dates", key]
        .map(String::from)
        .to_vec();
    if link != DateLink::Key {
        model.extend(["Dates", "Dates", "Date", "\u{1}", ""].map(String::from));
    }
    for (index, entry) in measures.iter().enumerate() {
        model.extend([
            format!("m{index}"),
            "Sales".into(),
            entry.formula.into(),
            String::new(),
            entry.name.into(),
        ]);
    }
    assert!(
        store.set_relationships(model, Vec::new()),
        "the model installs"
    );
    for index in 0..measures.len() {
        let strings = ["pivot", "Sales", "Dates", "MonthNo", "Year"]
            .map(String::from)
            .into_iter()
            .chain([format!("m{index}")])
            .collect();
        // Months down, years across, the measure as the value.
        let numbers = PivotPayload {
            model: Some(ModelSource {
                table: 1,
                fields: &[(2, 3), (2, 4)],
            }),
            rows: &[0],
            columns: &[1],
            measures: &[5],
            ..PivotPayload::default()
        }
        .numbers();
        assert!(
            store.set_pivots(first_output + u32_from_usize(index), &numbers, strings),
            "the pivot installs"
        );
    }
    store.recompute_changed();
    (store, first_output)
}

/// Excel's value at a pivot cell: `month_label` and `year_label` are the row
/// and column labels, `None` for a grand total.
fn excel_value(
    entry: &ExcelMeasure,
    month_label: Option<usize>,
    year_label: Option<usize>,
) -> Value {
    let found = match (month_label, year_label) {
        (Some(month), Some(year)) => entry.months[month - 1][year - 2025],
        (None, Some(year)) => entry.years[year - 2025],
        (Some(month), None) => match &entry.month_totals {
            MonthTotals::Values(values) => values[month - 1],
            MonthTotals::NotContiguous => return Value::Error(FormulaError::Value),
        },
        (None, None) => entry.total,
    };
    found.map_or(Value::Blank, Value::Number)
}

/// A pivot label as a month or year; `None` for a grand total.
fn label_number(label: &Value) -> Option<usize> {
    match label {
        Value::Number(number) => usize::try_from(crate::convert::excel_integer(*number).ok()?).ok(),
        Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => None,
    }
}

/// Every cell of each measure's pivot holds Excel's value, with sales
/// related to the dates as `link` says. Method: one pivot per measure, each
/// value cell against Excel's value for its month, year or total.
fn assert_matches_excel(link: DateLink, measures: &[ExcelMeasure]) {
    let (store, first_output) = install_model(link, measures);
    for (index, entry) in measures.iter().enumerate() {
        let output = first_output + u32_from_usize(index);
        let status = store.pivot_status(output);
        assert_eq!(status[0], 0, "{} shows output", entry.name);
        let (rows, columns) = (usize_from_u32(status[3]), usize_from_u32(status[4]));
        let header = usize_from_u32(status[5]) - 1;
        for row in header + 1..rows {
            let month = label_number(&settled(&store, output, row, 0));
            for column in 1..columns {
                let year = label_number(&settled(&store, output, header, column));
                let actual = settled(&store, output, row, column);
                let expected = excel_value(entry, month, year);
                let close = match (&actual, &expected) {
                    (Value::Number(got), Value::Number(wanted)) => (got - wanted).abs() < 1e-9,
                    _ => actual == expected,
                };
                assert!(
                    close,
                    "{} at {month:?}, {year:?}: {actual:?}, Excel {expected:?}",
                    entry.name
                );
            }
        }
        assert!(rows > header + 1, "{} lists months", entry.name);
    }
}

#[test]
fn time_intelligence_matches_excel() {
    assert_matches_excel(DateLink::Date, &MEASURES);
}

/// One value in every cell.
const fn everywhere(name: &'static str, formula: &'static str, value: f64) -> ExcelMeasure {
    ExcelMeasure {
        name,
        formula,
        months: [[Some(value); 2]; 12],
        years: [Some(value); 2],
        month_totals: MonthTotals::Values([Some(value); 12]),
        total: Some(value),
    }
}

const YTD_FORMULA: &str = "=TOTALYTD([Sales], Dates[Date])";
const JANUARY_5_FORMULA: &str = "=CALCULATE([Sales], Dates[Date] = DATE(2025, 1, 5))";
const ALL_DATES_FORMULA: &str = "=CALCULATE([Sales], ALL(Dates[Date]))";

/// A filter on the date column of a date table replaces every filter on
/// that table; on another column it joins them, and `ALL` of the date
/// column removes only that column's. Excel computed these
/// through COM with sales related by an unmarked whole-number key, by a
/// marked one and by a date (the third case's model is what core sends for
/// a relationship key of dates).
#[test]
fn date_tables_match_excel() {
    let sales = MEASURES[0];
    let all_dates = ExcelMeasure {
        name: "All dates",
        formula: ALL_DATES_FORMULA,
        ..sales
    };
    // The month and year filters stay, so each cell holds its own month;
    // the total is the year to date of the last date.
    let mut month_ytd = ExcelMeasure {
        name: "YTD",
        formula: YTD_FORMULA,
        total: Some(37.0),
        ..sales
    };
    month_ytd.month_totals = MonthTotals::Values([
        Some(20.0),
        Some(3.0),
        Some(6.0),
        None,
        None,
        None,
        Some(8.0),
        None,
        None,
        None,
        None,
        None,
    ]);
    let mut january_5 = ExcelMeasure {
        name: "January 5",
        formula: JANUARY_5_FORMULA,
        months: [[None; 2]; 12],
        years: [Some(10.0), None],
        month_totals: MonthTotals::Values([None; 12]),
        total: Some(10.0),
    };
    january_5.months[0][0] = Some(10.0);
    january_5.month_totals = MonthTotals::Values({
        let mut totals = [None; 12];
        totals[0] = Some(10.0);
        totals
    });
    assert_matches_excel(DateLink::Key, &[sales, month_ytd, january_5, all_dates]);

    let date_table = [
        sales,
        MEASURES[1],
        everywhere("January 5", JANUARY_5_FORMULA, 10.0),
        all_dates,
    ];
    assert_matches_excel(DateLink::KeyMarked, &date_table);
    assert_matches_excel(DateLink::Date, &date_table);
}
