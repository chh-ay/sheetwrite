//! Grouped pivot fields: dates by year, quarter, month, day, hour, minute or
//! second, numbers in equal ranges, and selected items under one name
//! (Excel's Group Field and Group Selection).
//!
//! A grouping turns each value of its base field into the key of the item it
//! falls in, so the pivot cache groups, totals and sorts grouped fields as it
//! does source fields: a [`GroupedSource`] shows each grouping as one more
//! field after the source's own. Dates and number ranges key by a number that
//! sorts in Excel's item order (`Jan` before `Feb`, `<start` first, `>end`
//! last), and [`FieldGroup::label`] gives the item text Excel shows for it.
//!
//! References: Group or ungroup data in a `PivotTable`
//! (<https://support.microsoft.com/en-us/office/group-or-ungroup-data-in-a-pivottable-c9d1ddd0-6580-47d1-82bc-c84a5a340725>)
//! and the `fieldGroup`, `rangePr` and `groupItems` parts of ECMA-376 Part 1,
//! 18.10.1, whose example lists the items `<1/1/2002`, `Jan` .. `Dec`,
//! `>5/6/2006` and `<1`, `1-2`, `3-4`, `>5`.

use std::rc::Rc;

use rustc_hash::FxHashMap;

use crate::convert::{div_floor_nonnegative, rem_floor_nonnegative};
use crate::eval::analysis::grouping::{key_part, same_group_value, KeyPart};
use crate::eval::number_format::significant;
use crate::eval::{excel_date_parts, YearMonthDay};
use crate::float_text::NumberText;
use crate::pivot::{field_name, PivotSource};
use crate::types::Value;

/// The key of the item before a grouping's start, first in item order.
const BEFORE_START: f64 = f64::MIN;
/// The key of the item after a grouping's end, last in item order.
const AFTER_END: f64 = f64::MAX;

const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_PER_QUARTER: i64 = 3;
/// A day key is `month * DAY_KEY_MONTH + day`, so keys sort by date in year.
const DAY_KEY_MONTH: i64 = 100;
const SECONDS_PER_DAY: f64 = 86_400.0;
const SECONDS_PER_HOUR: i64 = 3_600;
const SECONDS_PER_MINUTE: i64 = 60;
const HOURS_PER_HALF_DAY: i64 = 12;

/// A part of a date or time that a grouped date field shows: one of the
/// "By" choices of Excel's Grouping dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DatePart {
    Seconds,
    Minutes,
    Hours,
    Days,
    Months,
    Quarters,
    Years,
}

impl DatePart {
    /// The wire code, in the order of ECMA-376's `ST_GroupBy` after `range`:
    /// seconds 0, minutes 1, hours 2, days 3, months 4, quarters 5, years 6.
    pub(crate) const fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::Seconds,
            1 => Self::Minutes,
            2 => Self::Hours,
            3 => Self::Days,
            4 => Self::Months,
            5 => Self::Quarters,
            6 => Self::Years,
            _ => return None,
        })
    }

    /// The wire code of this part; see [`Self::from_code`].
    pub(crate) const fn code(self) -> u32 {
        self as u32
    }

    /// The part's name in a grouped field's caption, "Months (Date)".
    const fn caption(self) -> &'static str {
        match self {
            Self::Seconds => "Seconds",
            Self::Minutes => "Minutes",
            Self::Hours => "Hours",
            Self::Days => "Days",
            Self::Months => "Months",
            Self::Quarters => "Quarters",
            Self::Years => "Years",
        }
    }
}

/// The date parts Excel adds when a date field goes to Rows or Columns
/// (automatic time grouping). Dates in two or more years group by years,
/// quarters and months; dates in two or more months of one year, a whole
/// year included, by months and days; dates in one month stay daily dates.
/// The field itself stays below the parts. `first` and `last` are the
/// field's smallest and largest serials (verified in Excel 16.0.20625).
pub(crate) fn automatic_date_parts(first: f64, last: f64) -> &'static [DatePart] {
    const YEAR_LEVELS: &[DatePart] = &[DatePart::Years, DatePart::Quarters, DatePart::Months];
    const MONTH_LEVELS: &[DatePart] = &[DatePart::Months, DatePart::Days];
    let (Some(start), Some(end)) = (excel_date_parts(first), excel_date_parts(last)) else {
        return &[];
    };
    if start.year != end.year {
        YEAR_LEVELS
    } else if start.month != end.month {
        MONTH_LEVELS
    } else {
        &[]
    }
}

/// How a grouped field turns its base field's values into item keys.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GroupRule {
    /// Dates by one part. `days` above 1 groups by runs of that many days
    /// from the start date instead (Days with "Number of days").
    Dates {
        part: DatePart,
        days: u32,
        bounds: GroupBounds,
    },
    /// Numbers in ranges `by` wide from the start.
    Numbers { by: f64, bounds: GroupBounds },
    /// Selected items under a group name each; other items stay themselves.
    Items(Vec<ItemGroup>),
}

/// The "Starting at" and "Ending at" of a date or number grouping. A missing
/// bound is Excel's checked "Auto" box: the base field's smallest or largest
/// number, read when the cache is built.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GroupBounds {
    pub(crate) start: Option<f64>,
    pub(crate) end: Option<f64>,
}

/// One named group of a Group Selection: the items it holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ItemGroup {
    pub(crate) name: Rc<str>,
    pub(crate) items: Vec<Value>,
}

/// Selected items by key bucket, each with the index of its item group.
type ItemBuckets = FxHashMap<KeyPart, Vec<(Value, u32)>>;

/// Each item of `groups` under its key, with the index of its group. An
/// error item has no key and joins no group.
fn item_buckets(groups: &[ItemGroup]) -> ItemBuckets {
    let mut members = ItemBuckets::default();
    for (group, items) in groups.iter().enumerate() {
        for item in &items.items {
            if let Ok(part) = key_part(item) {
                members
                    .entry(part)
                    .or_default()
                    .push((item.clone(), group as u32));
            }
        }
    }
    members
}

/// One grouped field: the source field it groups, how, and its caption.
#[derive(Clone, Debug)]
pub(crate) struct FieldGroup {
    base: usize,
    name: Option<String>,
    rule: GroupRule,
    /// The bounds in effect, auto bounds read from the base field.
    start: f64,
    end: f64,
    /// Whether every number of the base field is whole, which with whole
    /// bounds and width gives number ranges Excel's `0-9` labels.
    whole_values: bool,
    /// Item groups by the key bucket of each item, so keying a value is
    /// one lookup instead of a scan of every selected item.
    members: ItemBuckets,
}

/// The rule and caption decide equality; bounds and buckets derive from them.
impl PartialEq for FieldGroup {
    fn eq(&self, other: &Self) -> bool {
        self.base == other.base && self.name == other.name && self.rule == other.rule
    }
}

impl FieldGroup {
    /// A grouping of source field `base`, captioned `name` or by default:
    /// "Months (Date)" for a date part, the base name for number ranges and
    /// "Region2" for a Group Selection, as Excel names them.
    pub(crate) fn new(base: usize, name: Option<String>, rule: GroupRule) -> Self {
        let members = if let GroupRule::Items(groups) = &rule {
            item_buckets(groups)
        } else {
            ItemBuckets::default()
        };
        Self {
            base,
            name,
            rule,
            start: 0.0,
            end: 0.0,
            whole_values: true,
            members,
        }
    }

    pub(crate) const fn base(&self) -> usize {
        self.base
    }

    /// Whether keys depend on a bound read from the base field's values, so
    /// an edit of the source can move them and the cache must be built
    /// again: number ranges and day runs count from an auto start. A date
    /// part with an auto bound has no out-of-range items, as every date is
    /// within the field's own first and last date.
    pub(crate) const fn has_auto_bounds(&self) -> bool {
        match &self.rule {
            GroupRule::Numbers { bounds, .. } => bounds.start.is_none() || bounds.end.is_none(),
            GroupRule::Dates { days, bounds, .. } => *days > 1 && bounds.start.is_none(),
            GroupRule::Items(_) => false,
        }
    }

    /// Reads auto bounds from the numbers of the base field in `source`.
    /// Called once per build, before any key is read.
    pub(crate) fn bind(&mut self, source: &impl PivotSource) {
        let bounds = match &self.rule {
            GroupRule::Dates { bounds, .. } | GroupRule::Numbers { bounds, .. } => *bounds,
            GroupRule::Items(_) => return,
        };
        let (mut smallest, mut largest) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut whole_values = true;
        let numbers = matches!(self.rule, GroupRule::Numbers { .. });
        // Number ranges and auto bounds read every number of the base field.
        let scanned_rows = if numbers || bounds.start.is_none() || bounds.end.is_none() {
            source.rows()
        } else {
            0
        };
        for row in 0..scanned_rows {
            if let Value::Number(number) = source.value(row, self.base) {
                smallest = smallest.min(number);
                largest = largest.max(number);
                whole_values &= number.fract() == 0.0;
            }
        }
        self.whole_values = whole_values;
        if smallest > largest {
            // No numbers: nothing to key, any bounds do.
            (smallest, largest) = (0.0, 0.0);
        }
        // An auto date start is the first date's day, not its time.
        let auto_start = if matches!(self.rule, GroupRule::Dates { .. }) {
            smallest.floor()
        } else {
            smallest
        };
        self.start = bounds.start.unwrap_or(auto_start);
        self.end = bounds.end.unwrap_or(largest);
    }

    /// The field's caption, given the base field's header.
    pub(crate) fn caption(&self, base_header: &Value) -> String {
        if let Some(name) = &self.name {
            return name.clone();
        }
        let base = field_name(base_header, self.base);
        match &self.rule {
            GroupRule::Dates { part, .. } => format!("{} ({base})", part.caption()),
            GroupRule::Numbers { .. } => base,
            GroupRule::Items(_) => format!("{base}2"),
        }
    }

    /// The key of the item `value` falls in. A value the rule cannot group
    /// (text in a date field, an error) is its own key, as a blank is
    /// unless a date grouping has a start bound.
    pub(crate) fn key(&self, value: &Value) -> Value {
        match (&self.rule, value) {
            (GroupRule::Items(_), _) => self.item_key(value),
            (GroupRule::Numbers { by, .. }, Value::Number(number)) => {
                Value::Number(self.range_key(*number, *by))
            }
            (GroupRule::Dates { part, days, .. }, Value::Number(serial)) => {
                self.date_key(*serial, *part, *days)
            }
            // A blank date reads as serial 0, before any start date.
            (GroupRule::Dates { part, days, bounds }, Value::Blank) if bounds.start.is_some() => {
                self.date_key(0.0, *part, *days)
            }
            (
                GroupRule::Numbers { .. } | GroupRule::Dates { .. },
                Value::Blank | Value::Text(_) | Value::Bool(_) | Value::Error(_),
            ) => value.clone(),
        }
    }

    fn item_key(&self, value: &Value) -> Value {
        let GroupRule::Items(groups) = &self.rule else {
            return value.clone();
        };
        let Ok(part) = key_part(value) else {
            return value.clone();
        };
        self.members
            .get(&part)
            .and_then(|bucket| {
                bucket
                    .iter()
                    .find(|(item, _)| same_group_value(item, value))
            })
            .and_then(|&(_, group)| groups.get(group as usize))
            .map_or_else(
                || value.clone(),
                |group| Value::Text(Rc::clone(&group.name)),
            )
    }

    /// How many ranges `by` wide a number grouping has between its bounds:
    /// at least one, and the last one takes the end (verified in Excel
    /// 16.0.20625: 0 to 8 by 2 makes `0-1`, `2-3`, `4-5`, `6-8`).
    fn range_count(&self, by: f64) -> f64 {
        significant((self.end - self.start) / by).ceil().max(1.0)
    }

    /// The lower end of the range `number` falls in, or an out-of-range key.
    fn range_key(&self, number: f64, by: f64) -> f64 {
        if number < self.start {
            return BEFORE_START;
        }
        if number > self.end {
            return AFTER_END;
        }
        if by <= 0.0 {
            return self.start;
        }
        // The quotient can fall just below a boundary (0.3 / 0.1 is
        // 2.999..), so it is read at 15 significant digits, as FLOOR does.
        let index = significant((number - self.start) / by)
            .floor()
            .min(self.range_count(by) - 1.0);
        self.start + index * by
    }

    fn date_key(&self, serial: f64, part: DatePart, days: u32) -> Value {
        let GroupRule::Dates { bounds, .. } = &self.rule else {
            return Value::Number(serial);
        };
        if bounds.start.is_some() && serial < self.start {
            return Value::Number(BEFORE_START);
        }
        if bounds.end.is_some() && serial > self.end {
            return Value::Number(AFTER_END);
        }
        if part == DatePart::Days && days > 1 {
            let run = ((serial.floor() - self.start) / f64::from(days)).floor();
            return Value::Number(run);
        }
        let key = match part {
            DatePart::Seconds => rem_floor_nonnegative(second_of_day(serial), SECONDS_PER_MINUTE),
            DatePart::Minutes => rem_floor_nonnegative(
                div_floor_nonnegative(second_of_day(serial), SECONDS_PER_MINUTE),
                SECONDS_PER_MINUTE,
            ),
            DatePart::Hours => div_floor_nonnegative(second_of_day(serial), SECONDS_PER_HOUR),
            DatePart::Days | DatePart::Months | DatePart::Quarters | DatePart::Years => {
                match calendar_key(serial, part) {
                    Some(key) => key,
                    None => return Value::Number(serial),
                }
            }
        };
        Value::Number(key as f64)
    }

    /// The item text Excel shows for `key`: `2024`, `Qtr1`, `Jan`, `1-Jan`,
    /// `1/1/2024 - 1/7/2024`, `1 PM`, `:05`, `0-9`, `<1/1/2024`, `>100`. A
    /// key the rule did not make (text in a date field, a Group Selection's
    /// keys) shows as it is.
    pub(crate) fn label(&self, key: &Value) -> Value {
        let Value::Number(number) = *key else {
            return key.clone();
        };
        match &self.rule {
            GroupRule::Items(_) => key.clone(),
            GroupRule::Numbers { by, .. } => Value::text(self.range_label(number, *by)),
            GroupRule::Dates { part, days, .. } => {
                Value::text(self.date_label(number, *part, *days))
            }
        }
    }

    fn range_label(&self, low: f64, by: f64) -> String {
        if low == BEFORE_START {
            return format!("<{}", general(self.start));
        }
        let ranges = self.range_count(by);
        if low == AFTER_END {
            return format!(">{}", general(self.start + ranges * by));
        }
        // Over whole numbers with whole bounds and width, a range ends one
        // below the next (`0-9`, `10-19`) and the last one at the end
        // (`6-8`); other ranges end where the next starts (`0-2.5`), as
        // Excel labels them.
        let whole = self.whole_values
            && by.fract() == 0.0
            && self.start.fract() == 0.0
            && self.end.fract() == 0.0;
        let last = significant((low - self.start) / by) >= ranges - 1.0;
        let high = match (whole, last) {
            (true, true) => (low + by - 1.0).max(self.end),
            (true, false) => low + by - 1.0,
            (false, _) => low + by,
        };
        format!("{}-{}", general(low), general(high))
    }

    fn date_label(&self, key: f64, part: DatePart, days: u32) -> String {
        if key == BEFORE_START {
            return format!("<{}", short_date(self.start));
        }
        if key == AFTER_END {
            return format!(">{}", short_date(self.end));
        }
        let whole = key as i64;
        match part {
            DatePart::Days if days > 1 => {
                let first = self.start + key * f64::from(days);
                let last = first + f64::from(days - 1);
                format!("{} - {}", short_date(first), short_date(last))
            }
            DatePart::Days => {
                let month = div_floor_nonnegative(whole, DAY_KEY_MONTH);
                format!(
                    "{}-{}",
                    rem_floor_nonnegative(whole, DAY_KEY_MONTH),
                    month_name(month)
                )
            }
            DatePart::Years => whole.to_string(),
            DatePart::Quarters => format!("Qtr{whole}"),
            DatePart::Months => month_name(whole).to_owned(),
            DatePart::Hours => {
                let suffix = if whole < HOURS_PER_HALF_DAY {
                    "AM"
                } else {
                    "PM"
                };
                let hour = match rem_floor_nonnegative(whole, HOURS_PER_HALF_DAY) {
                    0 => HOURS_PER_HALF_DAY,
                    hour => hour,
                };
                format!("{hour} {suffix}")
            }
            DatePart::Minutes | DatePart::Seconds => format!(":{whole:02}"),
        }
    }
}

fn month_name(month: i64) -> &'static str {
    usize::try_from(month - 1)
        .ok()
        .and_then(|index| MONTH_NAMES.get(index))
        .copied()
        .unwrap_or_default()
}

/// The key of a calendar part: the year, quarter, month, or month and day
/// of a serial. `None` for a serial that is not a date.
fn calendar_key(serial: f64, part: DatePart) -> Option<i64> {
    let YearMonthDay { year, month, day } = excel_date_parts(serial)?;
    Some(match part {
        DatePart::Days => month * DAY_KEY_MONTH + day,
        DatePart::Months => month,
        DatePart::Quarters => div_floor_nonnegative(month - 1, MONTHS_PER_QUARTER) + 1,
        DatePart::Years | DatePart::Hours | DatePart::Minutes | DatePart::Seconds => year,
    })
}

/// The second of the day a serial's time is, rounded to the nearest
/// second as `SECOND` reads it.
fn second_of_day(serial: f64) -> i64 {
    let seconds = (serial.rem_euclid(1.0) * SECONDS_PER_DAY).round() as i64;
    rem_floor_nonnegative(seconds, SECONDS_PER_DAY as i64)
}

/// `m/d/yyyy`, the short date Excel writes in out-of-range items.
fn short_date(serial: f64) -> String {
    excel_date_parts(serial).map_or_else(
        || general(serial),
        |YearMonthDay { year, month, day }| format!("{month}/{day}/{year}"),
    )
}

/// A number in General format's 15 significant digits.
fn general(number: f64) -> String {
    NumberText::of(significant(number)).as_str().to_owned()
}

/// A pivot source with grouped fields after its own: field `width + i`
/// holds the keys of grouping `i` of its base field's values.
#[derive(Debug)]
pub(crate) struct GroupedSource<'a, S> {
    source: &'a S,
    /// The source's own width, read once: every value read compares with it.
    width: usize,
    groups: &'a [FieldGroup],
}

impl<'a, S: PivotSource> GroupedSource<'a, S> {
    /// `source` with the fields of `groups`, which [`FieldGroup::bind`] has
    /// bound to `source`.
    pub(crate) fn new(source: &'a S, groups: &'a [FieldGroup]) -> Self {
        Self {
            source,
            width: source.width(),
            groups,
        }
    }

    /// The key of grouped field `field` in `row`, blank past the groups.
    /// `#[inline(never)]` keeps grouping out of the source read that every
    /// pivot without groups runs per cell.
    #[inline(never)]
    fn grouped_value(&self, row: usize, field: usize) -> Value {
        match self.groups.get(field - self.width) {
            Some(group) => group.key(&self.source.value(row, group.base)),
            None => Value::Blank,
        }
    }
}

impl<S: PivotSource> PivotSource for GroupedSource<'_, S> {
    fn rows(&self) -> usize {
        self.source.rows()
    }

    fn width(&self) -> usize {
        self.width + self.groups.len()
    }

    fn header(&self, field: usize) -> Value {
        match field
            .checked_sub(self.width)
            .and_then(|index| self.groups.get(index))
        {
            Some(group) => Value::text(group.caption(&self.source.header(group.base))),
            None => self.source.header(field),
        }
    }

    #[inline]
    fn value(&self, row: usize, field: usize) -> Value {
        if field < self.width {
            self.source.value(row, field)
        } else {
            self.grouped_value(row, field)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serials of 1/1/2024 and 12/31/2025, in Excel's 1900 date system.
    const JAN_1_2024: f64 = 45_292.0;
    const DEC_31_2025: f64 = 46_022.0;

    struct Column(Vec<Value>);

    impl PivotSource for Column {
        fn rows(&self) -> usize {
            self.0.len()
        }
        fn width(&self) -> usize {
            1
        }
        fn header(&self, _field: usize) -> Value {
            Value::text("Date")
        }
        fn value(&self, row: usize, _field: usize) -> Value {
            self.0[row].clone()
        }
    }

    fn dates(part: DatePart, days: u32, start: Option<f64>, end: Option<f64>) -> FieldGroup {
        let bounds = GroupBounds { start, end };
        FieldGroup::new(0, None, GroupRule::Dates { part, days, bounds })
    }

    fn bound(mut group: FieldGroup, values: &[f64]) -> FieldGroup {
        group.bind(&Column(
            values.iter().map(|&value| Value::Number(value)).collect(),
        ));
        group
    }

    use crate::eval::analysis::grouping::compare_group_values;

    fn labels(group: &FieldGroup, values: &[f64]) -> Vec<String> {
        values
            .iter()
            .map(
                |&value| match group.label(&group.key(&Value::Number(value))) {
                    Value::Text(text) => text.to_string(),
                    other
                    @ (Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_)) => {
                        format!("{other:?}")
                    }
                },
            )
            .collect()
    }

    #[test]
    fn date_parts_label_items_as_excel_does() {
        // 3/15/2024 13:05:09, 11/2/2025 00:00:30.
        let afternoon = JAN_1_2024 + 74.0 + (13.0 * 3_600.0 + 5.0 * 60.0 + 9.0) / SECONDS_PER_DAY;
        let midnight = 45_963.0 + 30.0 / SECONDS_PER_DAY;
        let cases = [
            (DatePart::Years, ["2024", "2025"]),
            (DatePart::Quarters, ["Qtr1", "Qtr4"]),
            (DatePart::Months, ["Mar", "Nov"]),
            (DatePart::Days, ["15-Mar", "2-Nov"]),
            (DatePart::Hours, ["1 PM", "12 AM"]),
            (DatePart::Minutes, [":05", ":00"]),
            (DatePart::Seconds, [":09", ":30"]),
        ];
        for (part, expected) in cases {
            let group = bound(dates(part, 1, None, None), &[afternoon, midnight]);
            assert_eq!(labels(&group, &[afternoon, midnight]), expected, "{part:?}");
        }
    }

    #[test]
    fn date_keys_sort_in_calendar_order() {
        // Excel lists Jan before Feb, though "Feb" sorts first as text.
        let group = bound(dates(DatePart::Months, 1, None, None), &[JAN_1_2024]);
        let january = group.key(&Value::Number(JAN_1_2024));
        let february = group.key(&Value::Number(JAN_1_2024 + 31.0));
        assert!(compare_group_values(&january, &february).is_lt());
    }

    #[test]
    fn date_bounds_put_outside_dates_in_end_items() {
        // ECMA-376's example: months from 1/1/2002 to 5/6/2006 list
        // `<1/1/2002` first and `>5/6/2006` last.
        let (start, end) = (37_257.0, 38_843.0);
        let group = bound(dates(DatePart::Months, 1, Some(start), Some(end)), &[]);
        assert_eq!(
            labels(&group, &[start - 1.0, start, end + 1.0]),
            ["<1/1/2002", "Jan", ">5/6/2006"]
        );
        let before = group.key(&Value::Number(start - 1.0));
        let after = group.key(&Value::Number(end + 1.0));
        let january = group.key(&Value::Number(start));
        assert!(compare_group_values(&before, &january).is_lt());
        assert!(compare_group_values(&january, &after).is_lt());
        // A blank date is serial 0, before the start.
        assert_eq!(
            group.label(&group.key(&Value::Blank)),
            Value::text("<1/1/2002")
        );
    }

    #[test]
    fn day_runs_start_at_the_start_date() {
        // Days with Number of days 7 from an auto start of 1/1/2024.
        let group = bound(
            dates(DatePart::Days, 7, None, None),
            &[JAN_1_2024, JAN_1_2024 + 20.0],
        );
        assert_eq!(
            labels(&group, &[JAN_1_2024 + 6.5, JAN_1_2024 + 7.0]),
            ["1/1/2024 - 1/7/2024", "1/8/2024 - 1/14/2024"]
        );
        assert!(group.has_auto_bounds());
    }

    /// A number grouping's start, end and width, the base field's values,
    /// the values keyed and the labels Excel shows for them.
    type RangeCase<'a> = (f64, f64, f64, &'a [f64], &'a [f64], &'a [&'a str]);

    #[test]
    fn number_ranges_label_items_as_excel_does() {
        let numbers = |start, end, by, values: &[f64]| {
            let bounds = GroupBounds {
                start: Some(start),
                end: Some(end),
            };
            bound(
                FieldGroup::new(0, None, GroupRule::Numbers { by, bounds }),
                values,
            )
        };
        // ECMA-376's example: 1 to 4 by 2 gives `<1`, `1-2`, `3-4`, `>5`.
        assert_eq!(
            labels(&numbers(1.0, 4.0, 2.0, &[]), &[0.0, 2.0, 3.0, 4.5]),
            ["<1", "1-2", "3-4", ">5"]
        );
        // Whole numbers by 10 from 0: `0-9`, `10-19`; fractions end where
        // the next range starts, and 0.3 is in `0.3-0.4`, not `0.2-0.3`.
        assert_eq!(
            labels(&numbers(0.0, 100.0, 10.0, &[]), &[9.0, 10.0]),
            ["0-9", "10-19"]
        );
        assert_eq!(labels(&numbers(0.0, 1.0, 0.1, &[]), &[0.3]), ["0.3-0.4"]);
        // Read from Excel 16.0.20625's Group dialog: the last range takes
        // the end, the item after it starts at the next whole range, and a
        // fraction among the values gives every range the next one's start.
        let whole: &[f64] = &[2.0, 3.0, 7.0];
        let fraction: &[f64] = &[0.3, 3.0];
        let cases: [RangeCase<'_>; 7] = [
            (
                0.0,
                8.0,
                2.0,
                whole,
                &[-1.0, 1.0, 7.0, 8.0, 9.0],
                &["<0", "0-1", "6-8", "6-8", ">8"],
            ),
            (
                0.0,
                9.0,
                2.0,
                whole,
                &[7.0, 9.0, 10.0],
                &["6-7", "8-9", ">10"],
            ),
            (0.0, 7.0, 10.0, whole, &[7.0, 8.0], &["0-9", ">10"]),
            (0.0, 10.0, 5.0, whole, &[4.0, 10.0], &["0-4", "5-10"]),
            (0.0, 9.5, 2.0, whole, &[3.0, 9.0], &["2-4", "8-10"]),
            (
                0.0,
                8.0,
                2.0,
                fraction,
                &[2.0, 8.0, 8.5],
                &["2-4", "6-8", ">8"],
            ),
            (0.0, 8.0, 3.0, fraction, &[8.0, 8.5], &["6-9", ">9"]),
        ];
        for (start, end, by, values, keyed, expected) in cases {
            let group = numbers(start, end, by, values);
            assert_eq!(labels(&group, keyed), expected, "{start} to {end} by {by}");
        }
    }

    #[test]
    fn group_selection_names_selected_items_and_keeps_the_rest() {
        let rule = GroupRule::Items(vec![ItemGroup {
            name: "Group1".into(),
            items: vec![Value::text("Atlanta"), Value::text("Charlotte")],
        }]);
        let group = FieldGroup::new(0, None, rule);
        assert_eq!(group.key(&Value::text("ATLANTA")), Value::text("Group1"));
        assert_eq!(group.key(&Value::text("Boston")), Value::text("Boston"));
        assert_eq!(group.caption(&Value::text("Market")), "Market2");
    }

    #[test]
    fn grouped_source_appends_grouped_fields() {
        let column = Column(vec![Value::Number(JAN_1_2024), Value::Number(DEC_31_2025)]);
        let mut groups = vec![dates(DatePart::Years, 1, None, None)];
        groups[0].bind(&column);
        let source = GroupedSource::new(&column, &groups);
        assert_eq!(source.width(), 2);
        assert_eq!(source.header(1), Value::text("Years (Date)"));
        assert_eq!(source.value(1, 1), Value::Number(2025.0));
        assert_eq!(source.value(1, 0), Value::Number(DEC_31_2025));
    }

    #[test]
    fn automatic_grouping_follows_the_span_of_the_dates() {
        let years: &[DatePart] = &[DatePart::Years, DatePart::Quarters, DatePart::Months];
        let months: &[DatePart] = &[DatePart::Months, DatePart::Days];
        assert_eq!(automatic_date_parts(JAN_1_2024, DEC_31_2025), years);
        // Verified in Excel 16.0.20625: a whole year, and part of one, group
        // by months and days.
        assert_eq!(automatic_date_parts(JAN_1_2024, JAN_1_2024 + 365.0), months);
        assert_eq!(automatic_date_parts(JAN_1_2024, JAN_1_2024 + 40.0), months);
        assert_eq!(automatic_date_parts(JAN_1_2024, JAN_1_2024 + 20.0), []);
    }
}
