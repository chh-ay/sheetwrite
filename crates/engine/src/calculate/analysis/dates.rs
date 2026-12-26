use crate::convert::{div_floor_nonnegative, rem_floor_nonnegative};

use super::super::date::{date_parts, date_serial, iso_week_number, workdays_arg};
use super::super::functions::{require_arity, text_arg, FuncAccumulator};
use super::super::lift::ValueArgs;
use super::super::value::{number_from_text, number_from_value};
use super::arguments::integer_arg;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::FormulaResult;
use crate::value::types::Value;
use sheetwrite_base::calendar::YearMonthDay;

family_functions! {
    #[expect(
        non_camel_case_types,
        clippy::upper_case_acronyms,
        reason = "variants spell the Excel names, with `_` for `.`"
    )]
    DATEDIF,
    ISOWEEKNUM,
    NETWORKDAYS_INTL = "NETWORKDAYS.INTL",
    WORKDAY_INTL = "WORKDAY.INTL",
}

/// The arguments of `function` that take one value: every argument, except
/// the holidays of NETWORKDAYS.INTL and WORKDAY.INTL, which are a range.
/// Those two follow the Analysis ToolPak's WORKDAY and refuse a range, TRUE
/// and FALSE in a value argument, but not as the weekend.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::DATEDIF | Function::ISOWEEKNUM => ValueArgs::ALL,
        Function::NETWORKDAYS_INTL | Function::WORKDAY_INTL => {
            ValueArgs::at(&[0, 1, WEEKEND_ARGUMENT])
                .of_tool_pak()
                .lifting_ranges_at(WEEKEND_ARGUMENT)
                .taking_logicals_at(WEEKEND_ARGUMENT)
        }
    }
}

const WEEKEND_ARGUMENT: usize = 2;

const MAX_SERIAL: i64 = 2_958_465;
const DAYS_PER_WEEK: i64 = 7;
const MONTHS_PER_YEAR: i64 = 12;

const DAYS_COMMON_YEAR: i64 = 365;

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    calculate(function, values).map_or_else(Value::Error, |result| Value::number(result as f64))
}

fn serial_value(value: &Value) -> FormulaResult<i64> {
    let number = match value {
        Value::Text(text) => match year_first_date(text) {
            Some(serial) => serial,
            None => number_from_text(text)?,
        },
        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
            number_from_value(value)?
        }
    };
    if !number.is_finite() || !(0.0..=MAX_SERIAL as f64).contains(&number.trunc()) {
        return Err(FormulaError::Num);
    }
    Ok(number.trunc() as i64)
}

fn year_first_date(text: &str) -> Option<f64> {
    let mut parts = text.trim().split('/');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1900..=9999).contains(&year) {
        return None;
    }
    let serial = date_serial(year, month, day).ok()?;
    (date_parts(serial) == Some(YearMonthDay { year, month, day })).then_some(serial)
}

fn serial_arg(values: &FuncAccumulator, index: usize) -> FormulaResult<i64> {
    serial_value(values.arg_value(index).ok_or(FormulaError::Value)?)
}

fn calculate(function: Function, values: &FuncAccumulator) -> FormulaResult<i64> {
    match function {
        Function::DATEDIF => {
            require_arity(values, 3, 3)?;
            datedif(
                serial_arg(values, 0)?,
                serial_arg(values, 1)?,
                &text_arg(values, 2, None)?,
            )
        }
        Function::ISOWEEKNUM => {
            require_arity(values, 1, 1)?;
            iso_week_number(serial_arg(values, 0)?)
        }
        Function::NETWORKDAYS_INTL | Function::WORKDAY_INTL => {
            require_arity(values, 2, 4)?;
            let start = serial_arg(values, 0)?;
            let moved = if function == Function::WORKDAY_INTL {
                Some(workdays_arg(values)?)
            } else {
                None
            };
            if moved == Some(0) {
                return Ok(start);
            }

            let weekend = weekend_mask(values)?;
            let holidays = holidays(values, &weekend)?;
            if let Some(offset) = moved {
                workday_offset(start, offset, &weekend, &holidays)
            } else {
                let end = serial_arg(values, 1)?;
                if start <= end {
                    Ok(workday_count(start, end, &weekend, &holidays))
                } else {
                    Ok(-workday_count(end, start, &weekend, &holidays))
                }
            }
        }
    }
}

// The day of the week, 0 for Monday to 6 for Sunday, as weekend masks index it. It counts
// Excel serials, which include Excel's false 29 February 1900, so it agrees with Excel's
// WEEKDAY before March 1900 too.
const fn weekday(serial: i64) -> usize {
    (serial + 5).rem_euclid(DAYS_PER_WEEK) as usize
}

fn weekend_mask(values: &FuncAccumulator) -> Result<[bool; 7], FormulaError> {
    if let Some(Value::Text(mask)) = values.arg_value(2) {
        if mask.len() != DAYS_PER_WEEK as usize
            || !mask.bytes().all(|byte| byte == b'0' || byte == b'1')
        {
            return Err(FormulaError::Value);
        }
        let mut weekend = [false; 7];
        for (index, byte) in mask.bytes().enumerate() {
            weekend[index] = byte == b'1';
        }
        return Ok(weekend);
    }
    let code = integer_arg(values, 2, Some(1))?;
    let mut weekend = [false; 7];
    // The codes count days as serials do: code 1 starts the weekend on the
    // weekday of serial 0 (Saturday), and code 11 marks the weekday of serial 1.
    match code {
        1..=7 => {
            weekend[weekday(code - 1)] = true;
            weekend[weekday(code)] = true;
        }
        11..=17 => {
            weekend[weekday(code - 10)] = true;
        }
        _ => return Err(FormulaError::Num),
    }
    Ok(weekend)
}

fn holidays(values: &FuncAccumulator, weekend: &[bool; 7]) -> Result<Vec<i64>, FormulaError> {
    let entries = values.arg(3).unwrap_or_default();
    let mut working_holidays = Vec::new();
    working_holidays.try_reserve(entries.len())?;
    for entry in entries {
        let serial = match &entry.value {
            Value::Blank => continue,
            Value::Bool(_) => return Err(FormulaError::Value),
            value @ (Value::Number(_) | Value::Text(_) | Value::Error(_)) => serial_value(value)?,
        };
        if !weekend[weekday(serial)] {
            working_holidays.push(serial);
        }
    }
    let mut sorted = crate::value::sorting::sort_i64(working_holidays);
    sorted.dedup();
    Ok(sorted)
}

fn workday_count(start: i64, end: i64, weekend: &[bool; 7], holidays: &[i64]) -> i64 {
    let length = end - start + 1;
    let per_week = weekend.iter().filter(|&&is_weekend| !is_weekend).count() as i64;
    let mut count = div_floor_nonnegative(length, DAYS_PER_WEEK) * per_week;
    for offset in 0..rem_floor_nonnegative(length, DAYS_PER_WEEK) {
        count += i64::from(!weekend[weekday(start + offset)]);
    }
    // The holidays are sorted, deduplicated working days, so two binary searches count
    // those inside the interval.
    let first = holidays.partition_point(|&holiday| holiday < start);
    let last = holidays.partition_point(|&holiday| holiday <= end);
    count - (last - first) as i64
}

fn workday_offset(
    start: i64,
    offset: i64,
    weekend: &[bool; 7],
    holidays: &[i64],
) -> FormulaResult<i64> {
    if weekend.iter().all(|&is_weekend| is_weekend) {
        return Err(FormulaError::Value);
    }
    if offset == 0 {
        return Ok(start);
    }
    let direction = offset.signum();
    let remaining = offset.unsigned_abs();
    let mut low = 1;
    let mut high = if direction > 0 {
        MAX_SERIAL - start
    } else {
        start
    };
    let count = |distance| {
        if direction > 0 {
            workday_count(start + 1, start + distance, weekend, holidays)
        } else {
            workday_count(start - distance, start - 1, weekend, holidays)
        }
    };
    if high == 0 || remaining > count(high) as u64 {
        return Err(FormulaError::Num);
    }
    while low < high {
        let middle = low + div_floor_nonnegative(high - low, 2);
        if (count(middle) as u64) < remaining {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Ok(start + direction * low)
}

fn datedif(start: i64, end: i64, unit: &str) -> FormulaResult<i64> {
    if start > end {
        return Err(FormulaError::Num);
    }
    let YearMonthDay {
        year: start_year,
        month: start_month,
        day: start_day,
    } = date_parts(start as f64).ok_or(FormulaError::Num)?;
    let YearMonthDay {
        year: end_year,
        month: end_month,
        day: end_day,
    } = date_parts(end as f64).ok_or(FormulaError::Num)?;
    let months = (end_year - start_year) * MONTHS_PER_YEAR + end_month
        - start_month
        - i64::from(end_day < start_day);
    match unit {
        _ if unit.eq_ignore_ascii_case("D") => Ok(end - start),
        _ if unit.eq_ignore_ascii_case("M") => Ok(months),
        _ if unit.eq_ignore_ascii_case("Y") => Ok(div_floor_nonnegative(months, MONTHS_PER_YEAR)),
        _ if unit.eq_ignore_ascii_case("YM") => Ok(rem_floor_nonnegative(months, MONTHS_PER_YEAR)),
        _ if unit.eq_ignore_ascii_case("MD") => {
            if end_day >= start_day {
                return Ok(end_day - start_day);
            }
            let previous_last = date_serial(end_year, end_month, 1)? as i64 - 1;
            let previous_days = date_parts(previous_last as f64)
                .ok_or(FormulaError::Num)?
                .day;
            Ok(previous_days + end_day - start_day)
        }
        _ if unit.eq_ignore_ascii_case("YD") => {
            let anniversary_year =
                start_year + i64::from((end_month, end_day) < (start_month, start_day));
            let anniversary = if anniversary_year == 1899 {
                date_serial(1900, end_month, end_day)? as i64
                    - DAYS_COMMON_YEAR
                    - i64::from(end_month > 2)
            } else {
                date_serial(anniversary_year, end_month, end_day)? as i64
            };
            Ok(anniversary - start)
        }
        _ => Err(FormulaError::Num),
    }
}
