use sheetwrite_base::{Area, Col};
use sheetwrite_document::{
    Comparison, ComparisonJoin, ComparisonOperator, Comparisons, CustomList, DatePeriod,
    DatePeriods, Day, DynamicFilter, FileProblems, Fill, FilterColor, FilterCondition,
    FiniteNumber, Hour, ListEntry, ListedValues, Month, Operand, OperandText, SecondComparison,
    ShownText, ShownTexts, Sixtieth, SortBy, Style, TopCount, TopValues, ValueOrder, Year,
};

use crate::address::parse_area;
use crate::error::Result;
use crate::escaped_text::decode_escapes;
use crate::file_words::FileWord;
use crate::input::Input;
use crate::number::{parse_index, parse_number};
use crate::problem::{FILTER_SETTING, SORT_SETTING};
use crate::spreadsheet::{flag_or, has_flag};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

#[derive(Default)]
pub(crate) struct FileFilter {
    pub(crate) columns: Vec<FilteredColumn>,
    /// Whether it hides rows, also by a condition that can't be read here.
    pub(crate) is_active: bool,
    /// The sort that was made with the filter's buttons.
    pub(crate) sort: Option<FileSort>,
}

pub(crate) struct FileSort {
    pub(crate) area: Option<Area>,
    /// None when one of them can't be read: the others alone would claim an order that the rows
    /// don't have.
    pub(crate) keys: Vec<SortedColumn>,
}

/// What the start tag of a sort says.
#[derive(Clone, Copy)]
pub(crate) struct SortTag {
    area: Option<Area>,
    is_case_sensitive: bool,
    sorts_columns: bool,
}

pub(crate) struct FilteredColumn {
    /// Counted from the first column of the filter's area.
    pub(crate) place: u32,
    pub(crate) condition: Option<FilterCondition>,
    pub(crate) hides_button: bool,
}

pub(crate) struct SortedColumn {
    pub(crate) column: Col,
    pub(crate) by: SortBy,
    pub(crate) is_descending: bool,
}

/// Reads the open `<autoFilter>` up to its end tag. A condition that can't be read here is
/// reported, and its column is without one. `changes` are the formats that hold the colors.
pub(crate) fn read_filter(
    xml: &mut XmlReader<impl Input>,
    changes: &[Style],
    problems: &mut FileProblems,
) -> Result<FileFilter> {
    let mut filter = FileFilter::default();
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"filterColumn" => {
                let written_place = small(tag, b"colId");
                let hides_button =
                    has_flag(tag, b"hiddenButton") || !flag_or(tag, b"showButton", true);

                let found = read_condition(xml, changes)?;
                filter.is_active |= found != Found::Nothing;
                let Some(place) = written_place.filter(|_| found != Found::Unreadable) else {
                    problems.report(FILTER_SETTING, None);
                    continue;
                };

                filter.columns.push(FilteredColumn {
                    place,
                    condition: match found {
                        Found::Condition(condition) => Some(condition),
                        Found::Nothing | Found::Unreadable => None,
                    },
                    hides_button,
                });
            }
            Token::Start(tag) if tag.local_name() == b"sortState" => {
                let sort = SortTag::parse(tag);
                filter.sort = Some(read_sort(xml, sort, changes, problems)?);
            }
            Token::Start(_) => xml.skip_element()?,
            Token::End | Token::Finish => return Ok(filter),
            Token::Text(_) => {}
        }
    }
}

impl SortTag {
    pub(crate) fn parse(tag: StartTag<'_>) -> Self {
        Self {
            area: written_area(tag),
            is_case_sensitive: has_flag(tag, b"caseSensitive"),
            sorts_columns: has_flag(tag, b"columnSort"),
        }
    }
}

/// The cells of a filter or a sort.
pub(crate) fn written_area(tag: StartTag<'_>) -> Option<Area> {
    parse_area(tag.attribute(b"ref")?.bytes())
}

/// Reads the open `<sortState>` up to its end tag, and reports keys that can't be read.
pub(crate) fn read_sort(
    xml: &mut XmlReader<impl Input>,
    sort: SortTag,
    changes: &[Style],
    problems: &mut FileProblems,
) -> Result<FileSort> {
    let mut keys = (!sort.sorts_columns).then(Vec::new);
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"sortCondition" => {
                let key = SortedColumn::parse(tag, sort.is_case_sensitive, changes);
                push_or_forget(&mut keys, key);
                xml.skip_element()?;
            }
            Token::Start(_) => xml.skip_element()?,
            Token::End | Token::Finish => break,
            Token::Text(_) => {}
        }
    }

    if keys.is_none() {
        problems.report(SORT_SETTING, None);
    }
    Ok(FileSort {
        area: sort.area,
        keys: keys.unwrap_or_default(),
    })
}

impl SortedColumn {
    fn parse(tag: StartTag<'_>, is_case_sensitive: bool, changes: &[Style]) -> Option<Self> {
        let area = written_area(tag)?;
        let by = match tag.attribute(b"sortBy").map(|word| word.bytes()) {
            None | Some(b"value") => SortBy::Value(ValueOrder {
                custom_list: match text(tag, b"customList") {
                    Some(list) => Some(custom_list(&list)?),
                    None => None,
                },
                is_case_sensitive,
            }),
            Some(b"cellColor") => SortBy::FillColor(fill_color(tag, changes)?),
            Some(b"fontColor") => SortBy::FontColor(font_color(tag, changes)?),
            Some(_) => return None,
        };

        Some(Self {
            column: area.first().col,
            by,
            is_descending: has_flag(tag, b"descending"),
        })
    }
}

fn custom_list(written: &str) -> Option<CustomList> {
    let entries: Option<Vec<_>> = written.split(',').map(ListEntry::new).collect();
    CustomList::new(entries?)
}

#[derive(PartialEq)]
enum Found {
    Nothing,
    Condition(FilterCondition),
    Unreadable,
}

impl From<Option<FilterCondition>> for Found {
    fn from(condition: Option<FilterCondition>) -> Self {
        condition.map_or(Self::Unreadable, Self::Condition)
    }
}

/// Reads the open `<filterColumn>` up to its end tag.
fn read_condition(xml: &mut XmlReader<impl Input>, changes: &[Style]) -> Result<Found> {
    let mut found = Found::Nothing;
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"filters" => {
                let includes_blanks = has_flag(tag, b"blank");
                found = read_values(xml, includes_blanks)?.into();
            }
            Token::Start(tag) if tag.local_name() == b"customFilters" => {
                let needs_both = has_flag(tag, b"and");
                found = read_comparisons(xml, needs_both)?.into();
            }
            Token::Start(tag) if tag.local_name() != b"extLst" => {
                found = parse_condition(tag, changes).into();
                xml.skip_element()?;
            }
            // Newer versions of Excel have conditions of their own here, such as one by date.
            Token::Start(_) => {
                if found == Found::Nothing {
                    found = Found::Unreadable;
                }
                xml.skip_element()?;
            }
            Token::End | Token::Finish => return Ok(found),
            Token::Text(_) => {}
        }
    }
}

/// The conditions that are one element.
fn parse_condition(tag: StartTag<'_>, changes: &[Style]) -> Option<FilterCondition> {
    Some(match tag.local_name() {
        b"top10" => FilterCondition::Top(TopValues {
            count: TopCount::new(small(tag, b"val")?)?,
            counts_percent: has_flag(tag, b"percent"),
            takes_lowest: !flag_or(tag, b"top", true),
        }),
        b"dynamicFilter" => {
            FilterCondition::Dynamic(DynamicFilter::from_word(tag.attribute(b"type")?.bytes())?)
        }
        b"colorFilter" if flag_or(tag, b"cellColor", true) => {
            FilterCondition::FillColor(fill_color(tag, changes)?)
        }
        b"colorFilter" => FilterCondition::FontColor(font_color(tag, changes)?),
        _ => return None,
    })
}

fn read_values(
    xml: &mut XmlReader<impl Input>,
    includes_blanks: bool,
) -> Result<Option<FilterCondition>> {
    let mut texts = Some(Vec::new());
    let mut periods = Some(Vec::new());
    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                match tag.local_name() {
                    b"filter" => {
                        let shown = text(tag, b"val").and_then(|written| ShownText::new(&written));
                        push_or_forget(&mut texts, shown);
                    }
                    b"dateGroupItem" => push_or_forget(&mut periods, parse_period(tag)),
                    _ => {}
                }
                xml.skip_element()?;
            }
            Token::End | Token::Finish => break,
            Token::Text(_) => {}
        }
    }

    let complete = texts
        .and_then(ShownTexts::new)
        .zip(periods.and_then(DatePeriods::new));
    Ok(complete.map(|(shown, dates)| {
        FilterCondition::Values(ListedValues {
            texts: shown,
            includes_blanks,
            periods: dates,
        })
    }))
}

/// A list without one of its items would hide rows that the file shows.
fn push_or_forget<T>(items: &mut Option<Vec<T>>, item: Option<T>) {
    match (items.as_mut(), item) {
        (Some(known), Some(new)) => known.push(new),
        (_, None) => *items = None,
        (None, Some(_)) => {}
    }
}

/// `dateTimeGrouping` names the smallest part that counts; the file may write more of them.
fn parse_period(tag: StartTag<'_>) -> Option<DatePeriod> {
    const PARTS: [&[u8]; 6] = [b"year", b"month", b"day", b"hour", b"minute", b"second"];
    let smallest = tag.attribute(b"dateTimeGrouping")?;
    let count = PARTS.iter().position(|part| *part == smallest.bytes())?;
    let has = |place: usize| place <= count;

    Some(DatePeriod {
        year: Year::new(small(tag, b"year")?)?,
        month: part(has(1), || Month::new(small(tag, b"month")?))?,
        day: part(has(2), || Day::new(small(tag, b"day")?))?,
        hour: part(has(3), || Hour::new(small(tag, b"hour")?))?,
        minute: part(has(4), || Sixtieth::new(small(tag, b"minute")?))?,
        second: part(has(5), || Sixtieth::new(small(tag, b"second")?))?,
    })
}

/// `None` when a part that counts is missing.
#[expect(clippy::option_option, reason = "a part can be missing or not count")]
fn part<T>(counts: bool, read: impl FnOnce() -> Option<T>) -> Option<Option<T>> {
    if counts {
        read().map(Some)
    } else {
        Some(None)
    }
}

fn read_comparisons(
    xml: &mut XmlReader<impl Input>,
    needs_both: bool,
) -> Result<Option<FilterCondition>> {
    let mut comparisons = Some(Vec::new());
    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                push_or_forget(&mut comparisons, parse_comparison(tag));
                xml.skip_element()?;
            }
            Token::End | Token::Finish => break,
            Token::Text(_) => {}
        }
    }

    let join = if needs_both {
        ComparisonJoin::And
    } else {
        ComparisonJoin::Or
    };
    let mut read = comparisons.unwrap_or_default().into_iter();
    let (Some(first), second, None) = (read.next(), read.next(), read.next()) else {
        return Ok(None);
    };

    Ok(Some(FilterCondition::Compare(Comparisons {
        first,
        second: second.map(|comparison| SecondComparison { join, comparison }),
    })))
}

fn parse_comparison(tag: StartTag<'_>) -> Option<Comparison> {
    let operator = match tag.attribute(b"operator") {
        Some(word) => ComparisonOperator::from_word(word.bytes())?,
        None => ComparisonOperator::Equal,
    };

    Some(Comparison {
        operator,
        operand: operand(&text(tag, b"val").unwrap_or_default())?,
    })
}

fn operand(written: &str) -> Option<Operand> {
    if let Some(number) = parse_number(written.as_bytes()) {
        return FiniteNumber::new(number).map(Operand::Number);
    }

    // Excel writes "not blank" as `notEqual` with one space.
    let shown = if written == " " { "" } else { written };
    OperandText::new(shown).map(Operand::Text)
}

/// A format without the property stands for the cells without a color of their own.
fn fill_color(tag: StartTag<'_>, changes: &[Style]) -> Option<FilterColor> {
    let color = match change_of(tag, changes)?.fill.as_ref() {
        None | Some(Fill::None) => None,
        Some(Fill::Solid(color)) => Some(*color),
        Some(Fill::Pattern(_) | Fill::Gradient(_)) => return None,
    };

    Some(FilterColor { color })
}

fn font_color(tag: StartTag<'_>, changes: &[Style]) -> Option<FilterColor> {
    Some(FilterColor {
        color: change_of(tag, changes)?.font.color,
    })
}

fn change_of<'s>(tag: StartTag<'_>, changes: &'s [Style]) -> Option<&'s Style> {
    changes.get(usize::from(small::<u16>(tag, b"dxfId")?))
}

fn small<N: TryFrom<u32>>(tag: StartTag<'_>, name: &[u8]) -> Option<N> {
    parse_index(tag.attribute(name)?.bytes())?.try_into().ok()
}

fn text(tag: StartTag<'_>, name: &[u8]) -> Option<String> {
    let mut decoded = tag.attribute(name)?.decode().into_owned();
    decode_escapes(&mut decoded, 0);
    Some(decoded)
}

#[cfg(test)]
mod tests;
