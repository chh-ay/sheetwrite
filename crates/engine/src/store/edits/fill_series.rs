//! Excel's `AutoFill`: what comes after some cells, and before them.
//!
//! The source falls into runs of cells of one kind, and each run goes on by itself:
//! `1, x` is followed by `2, x`, and `1, 2, x, 5` by `3, 4, x, 6`.

use rustc_hash::FxHashMap;
use sheetwrite_base::number::number_conversion::f64_from_i64;
use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_document::cells::in_letters_of;
use sheetwrite_document::cells::BlockCell;
use sheetwrite_document::cells::CellOffset;
use sheetwrite_document::cells::CountedText;
use sheetwrite_document::cells::WORD_LISTS;
use sheetwrite_document::edit::CellInput;
use sheetwrite_document::edit::ChangeRefusal;
use sheetwrite_document::edit::CopiedCells;
use sheetwrite_document::edit::FillKind;
use sheetwrite_document::edit::FillLists;
use sheetwrite_document::edit::FillRule;
use sheetwrite_document::edit::SeriesCells;
use sheetwrite_document::style::NumberFormat;
use sheetwrite_document::style::StyleId;

use super::held_cells::cells_of;
use crate::calculate::day_count::Date;
use crate::calculate::day_count::MONTHS_PER_YEAR;
use crate::store::CellStore;
use sheetwrite_base::format_code::NumberForm;

const HOUR: f64 = 1.0 / 24.0;
const WORKING_DAYS: f64 = 5.0;
/// So that `0.1, 0.2, 0.3` has one step.
const STEP_TOLERANCE: f64 = 1e-9;

#[derive(Clone, Copy)]
struct ShownNumber {
    value: f64,
    form: NumberForm,
}

#[derive(Clone, Copy)]
enum FilledCell<'t> {
    Number(ShownNumber),
    Text(&'t str),
    /// It is copied, and a formula follows its cell.
    Other,
}

/// The lists of words that a fill goes on with, the built-in ones first.
struct WordLists<'t>(Vec<WordList<'t>>);

struct WordList<'t> {
    words: Vec<&'t str>,
    /// By the word in small letters.
    places: FxHashMap<String, i64>,
}

enum Steps<'t> {
    Copied,
    Line {
        first: f64,
        step: f64,
    },
    Months {
        first: Date,
        time: f64,
        step: i64,
        to_last_day: bool,
    },
    Weekdays {
        first: f64,
    },
    Words {
        list: &'t [&'t str],
        first: i64,
        step: i64,
        sample: &'t str,
    },
    Counted {
        text: CountedText<'t>,
        step: i64,
    },
}

struct Run<'t> {
    start: i64,
    count: i64,
    steps: Steps<'t>,
}

/// One row or column of the source.
struct Series<'t> {
    count: i64,
    runs: Vec<Run<'t>>,
}

impl<'t> Series<'t> {
    fn new(cells: &[FilledCell<'t>], kind: FillKind, lists: &'t WordLists<'t>) -> Self {
        let mut series = Self {
            count: length(cells),
            runs: Vec::new(),
        };
        let by_unit = cells.first().and_then(|first| unit_steps(*first, kind));
        if let Some(steps) = by_unit {
            series.add(cells.len(), steps);
            return series;
        }

        let is_copied = cells.len() == 1 && kind == FillKind::Auto;
        let mut rest = cells;
        while let Some(first) = rest.first() {
            let taken = match first {
                FilledCell::Number(_) => series.add_numbers(rest, is_copied),
                FilledCell::Text(_) => series.add_texts(rest, lists),
                FilledCell::Other => series.add(1, Steps::Copied),
            };
            rest = &rest[taken..];
        }

        series
    }

    /// After the runs that are there. Returns how many cells it has.
    fn add(&mut self, cell_count: usize, steps: Steps<'t>) -> usize {
        let start = self.runs.last().map_or(0, |last| last.start + last.count);
        self.runs.push(Run {
            start,
            count: i64::from(u32_from_usize(cell_count)),
            steps,
        });
        cell_count
    }

    fn add_numbers(&mut self, cells: &[FilledCell<'t>], is_copied: bool) -> usize {
        let numbers: Vec<_> = cells
            .iter()
            .map_while(|cell| match cell {
                FilledCell::Number(number) => Some(*number),
                FilledCell::Text(_) | FilledCell::Other => None,
            })
            .collect();

        self.add(numbers.len(), number_steps(&numbers, is_copied))
    }

    /// Words of one list, or texts that differ only in their number. With uneven steps, they
    /// are copied.
    fn add_texts(&mut self, cells: &[FilledCell<'t>], lists: &'t WordLists<'t>) -> usize {
        let texts = cells.iter().map_while(|cell| match cell {
            FilledCell::Text(text) => Some(*text),
            FilledCell::Number(_) | FilledCell::Other => None,
        });
        if let Some((count, steps)) = lists.first_run(texts.clone()) {
            return self.add(count, steps);
        }

        let mut alike: Vec<CountedText<'t>> = Vec::new();
        for own in texts.map_while(CountedText::new) {
            if alike.first().is_some_and(|first| !own.is_like(first)) {
                break;
            }
            alike.push(own);
        }
        let Some(&text) = alike.first() else {
            return self.add(1, Steps::Copied);
        };
        let numbers: Vec<_> = alike.iter().map(|own| own.number).collect();
        let steps =
            constant_step(&numbers).map_or(Steps::Copied, |step| Steps::Counted { text, step });
        self.add(alike.len(), steps)
    }

    /// `place` counts from the first cell of the source, and is negative before it.
    /// `None` for a copy.
    fn at(&self, place: i64) -> Result<Option<CellInput<'static>>, ChangeRefusal> {
        let within = place.rem_euclid(self.count);
        let begun = self.runs.partition_point(|run| run.start <= within);
        let run = self.runs[..begun]
            .last()
            .ok_or(ChangeRefusal::Fault("the runs of a series"))?;
        let step = place.div_euclid(self.count) * run.count + within - run.start;
        run.steps.at(step)
    }
}

impl Steps<'_> {
    /// `None` for a copy, also where the next number would be too large.
    fn at(&self, place: i64) -> Result<Option<CellInput<'static>>, ChangeRefusal> {
        let text = |shown: String| Some(CellInput::Text(shown.into()));
        let number = |value: f64| value.is_finite().then_some(CellInput::Number(value));

        Ok(match self {
            Self::Copied => None,
            Self::Line { first, step } => number(first + step * f64_from_i64(place)),
            Self::Months {
                first,
                time,
                step,
                to_last_day,
            } => number(first.add_months(step * place, *to_last_day).serial() + time),
            Self::Weekdays { first } => number(weekday_after(*first, place)),
            Self::Words {
                list,
                first,
                step,
                sample,
            } => {
                let position = (first + step * place).rem_euclid(length(list));
                let word = entry_at(list, position)
                    .ok_or(ChangeRefusal::Fault("the words of a series"))?;
                text(in_letters_of(word, sample))
            }
            Self::Counted { text: own, step } => text(own.with_number(own.number + step * place)),
        })
    }
}

fn entry_at<T>(list: &[T], position: i64) -> Option<&T> {
    list.get(usize::try_from(position).ok()?)
}

fn length<T>(list: &[T]) -> i64 {
    i64::from(u32_from_usize(list.len()))
}

/// For days, weekdays, months and years. They count from the first cell alone.
fn unit_steps<'t>(first: FilledCell<'_>, kind: FillKind) -> Option<Steps<'t>> {
    let FilledCell::Number(ShownNumber { value: serial, .. }) = first else {
        return None;
    };
    let months = |step| {
        Some(Steps::Months {
            first: Date::from_serial(serial).ok()?,
            time: serial - serial.floor(),
            step,
            to_last_day: false,
        })
    };

    match kind {
        FillKind::Copy | FillKind::Auto | FillKind::Series => None,
        FillKind::Days => Some(Steps::Line {
            first: serial,
            step: 1.0,
        }),
        FillKind::Weekdays => Some(Steps::Weekdays { first: serial }),
        FillKind::Months => months(1),
        FillKind::Years => months(MONTHS_PER_YEAR),
    }
}

/// A date alone counts days, a time hours, and a plain number stays when it `is_copied`.
fn number_steps<'t>(numbers: &[ShownNumber], is_copied: bool) -> Steps<'t> {
    let values: Vec<f64> = numbers.iter().map(|number| number.value).collect();
    if let [ShownNumber { value: first, form }] = *numbers {
        let step = match form {
            NumberForm::Time => HOUR,
            NumberForm::Decimal | NumberForm::Percent if is_copied => return Steps::Copied,
            NumberForm::Date | NumberForm::Decimal | NumberForm::Percent => 1.0,
        };
        return Steps::Line { first, step };
    }

    let are_dates = numbers
        .iter()
        .all(|number| number.form == NumberForm::Date && number.value.fract() == 0.0);
    let by_month = are_dates.then(|| month_steps(&values)).flatten();
    by_month.unwrap_or_else(|| line_through(&values))
}

/// Dates on the same day of their months, or each on the last one.
fn month_steps<'t>(values: &[f64]) -> Option<Steps<'t>> {
    let dates: Vec<Date> = values
        .iter()
        .map(|value| Date::from_serial(*value).ok())
        .collect::<Option<_>>()?;
    let first = *dates.first()?;
    let months: Vec<i64> = dates.iter().map(|date| first.months_until(*date)).collect();
    let step = constant_step(&months).filter(|step| *step != 0)?;

    let is_same_day = dates.iter().all(|date| date.day() == first.day());
    let are_last_days = dates.iter().all(|date| date.is_last_day_of_month());
    (is_same_day || are_last_days).then_some(Steps::Months {
        first,
        time: 0.0,
        step,
        to_last_day: !is_same_day,
    })
}

fn constant_step(places: &[i64]) -> Option<i64> {
    let [first, second, ..] = places else {
        return Some(1);
    };
    let step = second - first;
    let is_constant = places.windows(2).all(|pair| pair[1] - pair[0] == step);
    is_constant.then_some(step)
}

/// The numbers themselves when they have one step, and else the line nearest to them all.
fn line_through<'t>(values: &[f64]) -> Steps<'t> {
    let (Some(&first), Some(&second)) = (values.first(), values.get(1)) else {
        return Steps::Copied;
    };
    let step = second - first;
    let largest = values
        .iter()
        .fold(1.0_f64, |max, value| max.max(value.abs()));
    let is_even = |pair: &[f64]| (pair[1] - pair[0] - step).abs() <= STEP_TOLERANCE * largest;
    if values.windows(2).all(is_even) {
        return Steps::Line { first, step };
    }

    let places = || (0_i64..).map(f64_from_i64);
    let count = f64_from_i64(length(values));
    let middle = (count - 1.0) / 2.0;
    let mean = values.iter().map(|value| value / count).sum::<f64>();
    let covariance: f64 = places()
        .zip(values)
        .map(|(place, value)| (place - middle) * (value - mean))
        .sum();
    let variance: f64 = places()
        .take(values.len())
        .map(|place| (place - middle).powi(2))
        .sum();
    let slope = covariance / variance;
    Steps::Line {
        first: mean - slope * middle,
        step: slope,
    }
}

impl<'t> WordList<'t> {
    fn new(words: Vec<&'t str>) -> Self {
        let mut places = FxHashMap::default();
        for (place, word) in (0..).zip(&words) {
            places.entry(word.to_lowercase()).or_insert(place);
        }
        Self { words, places }
    }
}

impl<'t> WordLists<'t> {
    fn new(own: &'t FillLists) -> Self {
        let built_in = WORD_LISTS.iter().map(|list| WordList::new(list.to_vec()));
        let custom = own.as_slice().iter().map(|list| {
            let entries = list.as_slice().iter();
            WordList::new(entries.map(|entry| entry.as_str()).collect())
        });
        Self(built_in.chain(custom).collect())
    }

    /// How many of the texts are words of one list, and how they go on. `May` is in two
    /// lists, so the one with the most of them counts, and else the first.
    fn first_run(
        &'t self,
        texts: impl Iterator<Item = &'t str> + Clone,
    ) -> Option<(usize, Steps<'t>)> {
        let found = self.0.iter().rev().map(|list| {
            let place_of = |text: &str| list.places.get(&text.to_lowercase()).copied();
            let places: Vec<i64> = texts.clone().map_while(place_of).collect();
            (list, places)
        });
        let (list, places) = found.max_by_key(|(_, places)| places.len())?;
        let (&first, sample) = (places.first()?, texts.clone().next()?);

        let steps = constant_step(&places).map_or(Steps::Copied, |step| Steps::Words {
            list: &list.words,
            first,
            step,
            sample,
        });
        Some((places.len(), steps))
    }
}

/// Skips Saturday and Sunday. From a weekend, it counts from the weekday on the side that
/// the fill leaves.
fn weekday_after(first: f64, place: i64) -> f64 {
    if place == 0 {
        return first;
    }
    // Serial 2 is a Monday.
    let day = (first.floor() - 2.0).rem_euclid(7.0);
    let monday = first - day;
    let working_day = match (day >= WORKING_DAYS, place > 0) {
        (false, _) => day,
        (true, true) => WORKING_DAYS - 1.0,
        (true, false) => WORKING_DAYS,
    } + f64_from_i64(place);
    monday + 7.0 * (working_day / WORKING_DAYS).floor() + working_day.rem_euclid(WORKING_DAYS)
}

impl CellStore {
    pub(super) fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Result<SeriesCells, ChangeRefusal> {
        let content = copied
            .content
            .content()
            .ok_or(ChangeRefusal::Fault("the content of a copy"))?;
        let shown_styles: Vec<_> = copied.styles.styles().collect();
        let row_count = source.lines(Axis::Row).count();
        let cell_at = |row: u32, column: u32| -> Result<FilledCell<'_>, ChangeRefusal> {
            let cell = content
                .cell(CellOffset { row, column })
                .ok_or(ChangeRefusal::Fault("the source cell of a series"))?;
            Ok(match cell {
                BlockCell::Number(value) => {
                    let place = usize_from_u32(column * row_count + row);
                    let style = shown_styles.get(place).copied().flatten();
                    let form = self
                        .number_form(style.ok_or(ChangeRefusal::Fault("the format of a series"))?);
                    FilledCell::Number(ShownNumber { value, form })
                }
                BlockCell::Text(text) => FilledCell::Text(text),
                BlockCell::Blank
                | BlockCell::Bool(_)
                | BlockCell::Error(_)
                | BlockCell::Formula(_)
                | BlockCell::NotLoaded => FilledCell::Other,
            })
        };

        let is_down = target.lines(Axis::Column) == source.lines(Axis::Column);
        let (along, across) = if is_down {
            (Axis::Row, Axis::Column)
        } else {
            (Axis::Column, Axis::Row)
        };
        let words = WordLists::new(&rule.lists);
        let lines = 0..source.lines(across).count();
        let series: Vec<_> = lines
            .map(|line| {
                let places = 0..source.lines(along).count();
                let cells: Vec<_> = places
                    .map(|place| match along {
                        Axis::Row => cell_at(place, line),
                        Axis::Column => cell_at(line, place),
                    })
                    .collect::<Result<_, ChangeRefusal>>()?;
                Ok(Series::new(&cells, rule.kind, &words))
            })
            .collect::<Result<_, ChangeRefusal>>()?;

        let first = source.first();
        let filled = cells_of(target).map(|(row, column)| {
            let down = i64::from(row) - i64::from(first.row.index());
            let right = i64::from(column) - i64::from(first.col.index());
            let (place, line) = if is_down {
                (down, right)
            } else {
                (right, down)
            };
            let of_line = entry_at(&series, line);
            of_line
                .ok_or(ChangeRefusal::Fault("the line of a series"))?
                .at(place)
        });
        filled.collect()
    }

    fn number_form(&self, style: u32) -> NumberForm {
        let own = self.styles.get(StyleId::from_number(style));
        let format = own.and_then(|style| style.number_format.as_ref());
        let code = format.and_then(NumberFormat::shown_code);
        code.map_or(NumberForm::Decimal, NumberForm::of_code)
    }
}
