use sheetwrite_base::Area;
use sheetwrite_document::{
    Color, Comparison, ComparisonJoin, ComparisonOperator, Comparisons, CustomList, DatePeriod,
    Day, Fill, FilterColor, FilterCondition, Font, Hour, ListEntry, ListedValues, Month, Operand,
    Sixtieth, SortBy, Style,
};

use crate::escaped_text::CellText;
use crate::formats::NewFormats;
use crate::xml::writer::{Element, OpenTag};

pub(crate) struct NewFilterColumn<'d> {
    /// Counted from the first column of the filter's area.
    pub(crate) place: u32,
    pub(crate) condition: Option<&'d FilterCondition>,
    pub(crate) hides_button: bool,
}

pub(crate) struct NewSort<'d> {
    pub(crate) area: Area,
    pub(crate) keys: Vec<NewSortKey<'d>>,
}

pub(crate) struct NewSortKey<'d> {
    /// The sorted cells of its column.
    pub(crate) cells: Area,
    pub(crate) by: &'d SortBy,
    pub(crate) is_descending: bool,
}

/// `area` begins with the row of the buttons, and `columns` go from left to right. Excel writes
/// the sort of a sheet inside its filter, and that of a table beside it.
pub(crate) fn write_filter(
    tag: OpenTag<'_>,
    area: Area,
    columns: &[NewFilterColumn<'_>],
    sort: Option<&NewSort<'_>>,
    formats: &mut NewFormats,
) {
    let mut filter = tag.attribute("ref", area).content();
    for column in columns {
        let mut element = filter
            .child("filterColumn")
            .attribute("colId", column.place)
            .optional_attribute("hiddenButton", column.hides_button.then_some(true))
            .content();
        if let Some(condition) = column.condition {
            write_condition(&mut element, condition, formats);
        }
    }
    if let Some(own) = sort {
        write_sort(filter.child("sortState"), own, formats);
    }
}

pub(crate) fn write_sort(
    tag: OpenTag<'_>,
    NewSort { area, keys }: &NewSort<'_>,
    formats: &mut NewFormats,
) {
    let mut orders = keys.iter().filter_map(|key| match key.by {
        SortBy::Value(order) => Some(order),
        SortBy::FillColor(_) | SortBy::FontColor(_) => None,
    });
    let is_case_sensitive = orders.any(|order| order.is_case_sensitive);

    let mut sort = tag
        .optional_attribute("caseSensitive", is_case_sensitive.then_some(true))
        .attribute("ref", *area)
        .content();
    for key in keys {
        let condition = sort
            .child("sortCondition")
            .optional_attribute("descending", key.is_descending.then_some(true));
        match key.by {
            SortBy::Value(order) => {
                let list = order.custom_list.as_ref().map(joined);
                condition
                    .attribute("ref", key.cells)
                    .optional_attribute("customList", list.as_deref().map(CellText));
            }
            SortBy::FillColor(color) => {
                condition
                    .attribute("sortBy", "cellColor")
                    .attribute("ref", key.cells)
                    .attribute("dxfId", formats.place_of_change(&filled_with(color)));
            }
            SortBy::FontColor(color) => {
                condition
                    .attribute("sortBy", "fontColor")
                    .attribute("ref", key.cells)
                    .attribute("dxfId", formats.place_of_change(&written_in(color)));
            }
        }
    }
}

fn joined(list: &CustomList) -> String {
    let entries: Vec<_> = list.as_slice().iter().map(ListEntry::as_str).collect();
    entries.join(",")
}

fn filled_with(wanted: &FilterColor) -> Style {
    Style {
        fill: Some(wanted.color.map_or(Fill::None, Fill::Solid)),
        ..Style::default()
    }
}

/// For a sort by the color of letters. A filter by it has the color in a fill.
fn written_in(wanted: &FilterColor) -> Style {
    Style {
        font: Font {
            color: Some(wanted.color.unwrap_or(Color::Automatic)),
            ..Font::default()
        },
        ..Style::default()
    }
}

fn write_condition(
    column: &mut Element<'_>,
    condition: &FilterCondition,
    formats: &mut NewFormats,
) {
    match condition {
        FilterCondition::Values(listed) => write_values(column, listed),
        FilterCondition::Compare(comparisons) => write_comparisons(column, comparisons),
        FilterCondition::Top(top) => {
            column
                .child("top10")
                .optional_attribute("top", top.takes_lowest.then_some(false))
                .optional_attribute("percent", top.counts_percent.then_some(true))
                .attribute("val", top.count.get());
        }
        FilterCondition::Dynamic(dynamic) => {
            column.child("dynamicFilter").attribute("type", *dynamic);
        }
        FilterCondition::FillColor(color) => {
            let place = formats.place_of_change(&filled_with(color));
            column.child("colorFilter").attribute("dxfId", place);
        }
        FilterCondition::FontColor(color) => {
            let letters = FilterColor {
                color: Some(color.color.unwrap_or(Color::Automatic)),
            };
            let place = formats.place_of_change(&filled_with(&letters));
            column
                .child("colorFilter")
                .attribute("dxfId", place)
                .attribute("cellColor", false);
        }
    }
}

fn write_values(column: &mut Element<'_>, listed: &ListedValues) {
    let mut filters = column
        .child("filters")
        .optional_attribute("blank", listed.includes_blanks.then_some(true))
        .content();
    for text in listed.texts.as_slice() {
        filters
            .child("filter")
            .attribute("val", CellText(text.as_str()));
    }
    for period in listed.periods.as_slice() {
        write_period(filters.child("dateGroupItem"), period);
    }
}

fn write_period(tag: OpenTag<'_>, period: &DatePeriod) {
    let parts = [
        ("month", period.month.map(Month::get)),
        ("day", period.day.map(Day::get)),
        ("hour", period.hour.map(Hour::get)),
        ("minute", period.minute.map(Sixtieth::get)),
        ("second", period.second.map(Sixtieth::get)),
    ];

    let mut item = tag.attribute("year", period.year.get());
    let mut smallest = "year";
    for (name, value) in parts {
        if let Some(number) = value {
            item = item.attribute(name, number);
            smallest = name;
        }
    }
    item.attribute("dateTimeGrouping", smallest);
}

fn write_comparisons(column: &mut Element<'_>, Comparisons { first, second }: &Comparisons) {
    let needs_both = second
        .as_ref()
        .is_some_and(|other| other.join == ComparisonJoin::And);
    let mut filters = column
        .child("customFilters")
        .optional_attribute("and", needs_both.then_some(true))
        .content();

    let others = second.iter().map(|other| &other.comparison);
    for Comparison { operator, operand } in std::iter::once(first).chain(others) {
        let is_equal = *operator == ComparisonOperator::Equal;
        let tag = filters
            .child("customFilter")
            .optional_attribute("operator", (!is_equal).then_some(*operator));
        match operand {
            Operand::Number(number) => tag.attribute("val", number.get()),
            // Excel writes "not blank" as `notEqual` with one space.
            Operand::Text(text) if text.as_str().is_empty() && !is_equal => {
                tag.attribute("val", " ")
            }
            Operand::Text(text) => tag.attribute("val", CellText(text.as_str())),
        };
    }
}
