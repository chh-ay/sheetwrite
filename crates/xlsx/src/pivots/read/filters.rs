//! The filters of a pivot: the chosen items of its fields, and conditions on labels, values and
//! dates.

use sheetwrite_document::{
    CellText, FiniteNumber, PivotDateSpan, PivotFieldFilter, PivotFieldId, PivotFilters,
    PivotItems, PivotLabel, PivotLabelFilter, PivotLabelRange, PivotNumberRange, PivotRank,
    PivotRankAmount, PivotRankUnit, PivotValueCondition, PivotValueFilter, PivotValues, WholeDate,
};

use super::fields::{items, AxisField, FilePivotFields};
use super::Read;
use crate::number::parse_number;
use crate::pivots::table::{ConditionFilter, FilterType};
use crate::pivots::{LabelTest, PivotObstacle, ValueTest};

pub(super) fn read_filters(
    fields: &FilePivotFields<'_>,
    values: &PivotValues,
) -> Read<PivotFilters> {
    let mut filters: Vec<PivotFieldFilter> = Vec::new();
    for field in fields.shown_fields()? {
        if let Some(kept) = kept_items(fields, &field)? {
            filter_of(&mut filters, field.id).kept_items = Some(kept);
        }
    }
    for condition in &fields.table.filters {
        let field = fields.on_axis(condition.field)?;
        condition.add_to(filter_of(&mut filters, field.id), values)?;
    }
    PivotFilters::new(filters).ok_or(PivotObstacle::TooLarge)
}

fn filter_of<'l>(
    filters: &'l mut Vec<PivotFieldFilter>,
    id: &PivotFieldId,
) -> &'l mut PivotFieldFilter {
    let known = filters.iter().position(|filter| filter.field_id == *id);
    let place = known.unwrap_or_else(|| {
        filters.push(PivotFieldFilter {
            field_id: id.clone(),
            kept_items: None,
            kept_dates: None,
            by_label: None,
            by_value: None,
        });
        filters.len() - 1
    });
    &mut filters[place]
}

/// `None` keeps every item, also one that comes later.
fn kept_items(fields: &FilePivotFields<'_>, field: &AxisField<'_>) -> Read<Option<PivotItems>> {
    let mut report_filters = fields.table.report_filters.iter();
    let chosen = report_filters.find_map(|filter| {
        let own = fields.on_axis(filter.field).ok()?;
        filter.item.filter(|_| own.id == field.id)
    });
    if let Some(place) = chosen {
        let listed = field.in_table.items.get(place);
        let item = listed.filter(|own| !own.is_total);
        let value = item.and_then(|own| field.value_of(own));
        let only = value.ok_or(PivotObstacle::UnknownItem)?;
        return items(vec![only.clone()]).map(Some);
    }

    if field.table_items().all(|item| !item.is_hidden) {
        return Ok(None);
    }
    let kept = field.values_of(field.table_items().filter(|item| !item.is_hidden))?;
    if kept.is_empty() {
        return Err(PivotObstacle::EverythingFiltered);
    }

    items(kept).map(Some)
}

impl ConditionFilter {
    fn add_to(&self, filter: &mut PivotFieldFilter, values: &PivotValues) -> Read<()> {
        let unknown = PivotObstacle::UnknownFilter;
        let condition = match self.filter_type.ok_or(unknown)? {
            FilterType::DateBetween => {
                filter.kept_dates = Some(self.dates().ok_or(unknown)?);
                return Ok(());
            }
            FilterType::Label(test) => {
                filter.by_label = Some(self.label_filter(test).ok_or(unknown)?);
                return Ok(());
            }
            FilterType::Value(test) => self.value_condition(test),
            FilterType::Rank(unit) => self.rank_condition(unit),
        };

        let value = values.as_slice().get(self.value).ok_or(unknown)?;
        filter.by_value = Some(PivotValueFilter {
            value_id: value.id.clone(),
            condition: condition.ok_or(unknown)?,
        });
        Ok(())
    }

    fn dates(&self) -> Option<PivotDateSpan> {
        let day = |place: usize| whole_date((*self.numbers.get(place)?)?);
        let (first, last) = (day(0)?, day(1)?);
        (first <= last).then_some(PivotDateSpan { first, last })
    }

    fn label_filter(&self, test: LabelTest) -> Option<PivotLabelFilter> {
        let label = label_of(self.first_text.as_deref().unwrap_or_default())?;
        let range = |from: PivotLabel| {
            let to = label_of(self.second_text.as_deref().unwrap_or_default())?;
            Some(PivotLabelRange { from, to })
        };
        Some(match test {
            LabelTest::Equal => PivotLabelFilter::Equal(label),
            LabelTest::NotEqual => PivotLabelFilter::NotEqual(label),
            LabelTest::StartsWith => PivotLabelFilter::StartsWith(label),
            LabelTest::NotStartsWith => PivotLabelFilter::NotStartsWith(label),
            LabelTest::EndsWith => PivotLabelFilter::EndsWith(label),
            LabelTest::NotEndsWith => PivotLabelFilter::NotEndsWith(label),
            LabelTest::Contains => PivotLabelFilter::Contains(label),
            LabelTest::NotContains => PivotLabelFilter::NotContains(label),
            LabelTest::Greater => PivotLabelFilter::Greater(label),
            LabelTest::GreaterOrEqual => PivotLabelFilter::GreaterOrEqual(label),
            LabelTest::Less => PivotLabelFilter::Less(label),
            LabelTest::LessOrEqual => PivotLabelFilter::LessOrEqual(label),
            LabelTest::Between => PivotLabelFilter::Between(range(label)?),
            LabelTest::NotBetween => PivotLabelFilter::NotBetween(range(label)?),
        })
    }

    fn value_condition(&self, test: ValueTest) -> Option<PivotValueCondition> {
        let number_at = |place: usize| FiniteNumber::new((*self.numbers.get(place)?)?);
        let number = number_at(0)?;
        let range = |from: FiniteNumber| {
            let to = number_at(1)?;
            Some(PivotNumberRange { from, to })
        };
        Some(match test {
            ValueTest::Equal => PivotValueCondition::Equal(number),
            ValueTest::NotEqual => PivotValueCondition::NotEqual(number),
            ValueTest::Greater => PivotValueCondition::Greater(number),
            ValueTest::GreaterOrEqual => PivotValueCondition::GreaterOrEqual(number),
            ValueTest::Less => PivotValueCondition::Less(number),
            ValueTest::LessOrEqual => PivotValueCondition::LessOrEqual(number),
            ValueTest::Between => PivotValueCondition::Between(range(number)?),
            ValueTest::NotBetween => PivotValueCondition::NotBetween(range(number)?),
        })
    }

    fn rank_condition(&self, unit: PivotRankUnit) -> Option<PivotValueCondition> {
        let written = self.rank?;
        let amount = PivotRankAmount::new(written.amount)?;
        let rank = PivotRank { amount, unit };
        Some(if written.is_from_bottom {
            PivotValueCondition::Smallest(rank)
        } else {
            PivotValueCondition::Largest(rank)
        })
    }
}

/// A text that is a number compares with numbers.
fn label_of(text: &str) -> Option<PivotLabel> {
    let number = parse_number(text.trim().as_bytes()).and_then(FiniteNumber::new);
    number
        .map(PivotLabel::Number)
        .or_else(|| CellText::new(text).map(PivotLabel::Text))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a number outside the dates is refused before"
)]
fn whole_date(number: f64) -> Option<WholeDate> {
    let day = number.floor();
    let is_date = (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&day);
    is_date.then(|| WholeDate::new(day as i32)).flatten()
}
