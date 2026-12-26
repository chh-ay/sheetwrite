//! The plan of a pivot in the document. Every `match` names all that a pivot can have, so
//! something new there doesn't compile before it is planned.

use std::collections::BTreeMap;

use sheetwrite_document::{
    FiniteNumber, Pivot, PivotAggregation, PivotAxis, PivotBaseItem, PivotCollapsedItems,
    PivotComparison, PivotDatePart, PivotField, PivotFieldId, PivotFieldSource,
    PivotFieldSubtotals, PivotForm, PivotGrouping, PivotItems, PivotNumberRange, PivotOwnText,
    PivotRank, PivotRankUnit, PivotShownAs, PivotSubtotals, PivotValueCondition, PivotValueId,
    PivotValueSource, ScalarValue,
};

use super::{
    Aggregation, PivotDefinition, PivotValue, ValueSort, CALC_FIELD_BASE, GROUP_FIELD_BASE,
};
use crate::pivot::calc::CalculatedField;
use crate::pivot::filters::{DateFilter, LabelFilter, PivotFilter};
use crate::pivot::grouping::{DatePart, FieldGroup, GroupBounds, GroupRule, ItemGroup};
use crate::pivot::layout::options::{
    Collapsed, Form, ItemName, ItemOrder, LevelOptions, OutputOptions,
};
use crate::pivot::show_as::{BaseItem, BaseLevel, BaseRef, ShowAs};
use crate::pivot::value_filters::{TopBy, ValueFilter, ValueRule};
use crate::types::{FormulaError, Value};

impl PivotDefinition {
    /// `number_of` gives the place of a column in the source. The plan leaves out a field whose
    /// column isn't there, and what stands on it.
    ///
    /// # Errors
    ///
    /// Only when there is no memory for a label filter.
    pub(crate) fn of(
        pivot: &Pivot,
        number_of: impl Fn(&PivotFieldSource) -> Option<usize>,
    ) -> Result<Self, FormulaError> {
        Planner::new(pivot, number_of).plan()
    }
}

struct Planner<'p> {
    pivot: &'p Pivot,
    /// Only of the fields that the source has.
    numbers: BTreeMap<&'p PivotFieldId, usize>,
    groups: Vec<FieldGroup>,
    calculated: Vec<CalculatedField>,
    rows: Vec<&'p PivotField>,
    columns: Vec<&'p PivotField>,
    /// Of the values that are planned.
    slots: BTreeMap<&'p PivotValueId, usize>,
}

impl<'p> Planner<'p> {
    fn new(pivot: &'p Pivot, number_of: impl Fn(&PivotFieldSource) -> Option<usize>) -> Self {
        let fields = pivot.fields.as_slice();
        let mut numbers = BTreeMap::new();
        let mut calculated = Vec::new();
        for field in fields {
            let place = match &field.source {
                PivotFieldSource::CellsColumn(_)
                | PivotFieldSource::TableColumn(_)
                | PivotFieldSource::ModelColumn(_) => number_of(&field.source),
                PivotFieldSource::Calculation(calculation) => {
                    calculated.push(CalculatedField {
                        name: calculation.name.as_str().to_owned(),
                        formula: calculation.formula.as_str().to_owned(),
                    });
                    Some(CALC_FIELD_BASE + calculated.len() - 1)
                }
                PivotFieldSource::MissingColumn(_) | PivotFieldSource::Group(_) => None,
            };

            numbers.extend(place.map(|number| (&field.id, number)));
        }

        // A group can stand before the column that it groups.
        let mut groups = Vec::new();
        for field in fields {
            let PivotFieldSource::Group(group) = &field.source else {
                continue;
            };
            let Some(&base) = numbers.get(&group.field_id) else {
                continue;
            };

            numbers.insert(&field.id, GROUP_FIELD_BASE + groups.len());
            // GETPIVOTDATA and "Sum of …" find a group by its own name, not by a caption.
            let name = field.caption.as_ref().map(|text| text.as_str().to_owned());
            groups.push(FieldGroup::new(base, name, group_rule(&group.grouping)));
        }

        let on_axis = |axis: &PivotAxis| {
            let ids = axis.as_slice().iter();
            let planned = ids.filter(|id| numbers.contains_key(id));
            planned.filter_map(|id| pivot.fields.get(id)).collect()
        };
        let (rows, columns) = (on_axis(&pivot.axes.rows), on_axis(&pivot.axes.columns));

        let is_planned = |source: &PivotValueSource| match source {
            PivotValueSource::Field(summary) => numbers.contains_key(&summary.field_id),
            PivotValueSource::Measure(_) => true,
        };
        let values = pivot.values.as_slice().iter();
        let slots = values
            .filter(|value| is_planned(&value.source))
            .zip(0..)
            .map(|(value, slot)| (&value.id, slot))
            .collect();

        Self {
            pivot,
            numbers,
            groups,
            calculated,
            rows,
            columns,
            slots,
        }
    }

    fn plan(self) -> Result<PivotDefinition, FormulaError> {
        let filters = self.pivot.filters.as_slice();
        let planned = || {
            let numbered = |id| self.numbers.get(id).copied();
            filters
                .iter()
                .filter_map(move |filter| Some((numbered(&filter.field_id)?, filter)))
        };
        // They filter items, which only a field on an axis has.
        let on_axes = || planned().filter(|(_, filter)| self.level_of(&filter.field_id).is_some());

        let label_filters = on_axes()
            .filter_map(|(field, filter)| Some(LabelFilter::new(field, filter.by_label.as_ref()?)));
        let value_filters = on_axes().filter_map(|(field, filter)| {
            let by_value = filter.by_value.as_ref()?;
            Some(ValueFilter {
                field,
                slot: *self.slots.get(&by_value.value_id)?,
                rule: value_rule(&by_value.condition),
            })
        });

        let value_sorts = self.value_sorts();

        Ok(PivotDefinition {
            rows: self.numbers_of(&self.rows),
            columns: self.numbers_of(&self.columns),
            values: self.values(),
            filters: planned()
                .filter_map(|(field, filter)| {
                    let kept = filter.kept_items.as_ref()?;
                    Some(PivotFilter::new(field, items(kept)))
                })
                .collect(),
            date_filters: planned()
                .filter_map(|(field, filter)| {
                    let span = filter.kept_dates.as_ref()?;
                    Some(DateFilter {
                        field,
                        start: f64::from(span.first.get()),
                        end: f64::from(span.last.get()),
                    })
                })
                .collect(),
            label_filters: label_filters.collect::<Result<_, _>>()?,
            value_filters: value_filters.collect(),
            row_descending: self.rows.iter().map(|field| is_descending(field)).collect(),
            column_descending: self
                .columns
                .iter()
                .map(|field| is_descending(field))
                .collect(),
            row_totals: !self.pivot.hides_grand_total_row,
            column_totals: !self.pivot.hides_grand_total_column,
            options: self.options(),
            groups: self.groups,
            calculated: self.calculated,
            value_sorts,
        })
    }

    fn numbers_of(&self, fields: &[&PivotField]) -> Vec<usize> {
        fields.iter().map(|field| self.numbers[&field.id]).collect()
    }

    fn level_of(&self, id: &PivotFieldId) -> Option<BaseLevel> {
        [(true, &self.rows), (false, &self.columns)]
            .into_iter()
            .find_map(|(on_rows, fields)| {
                let mut levels = (1..).zip(fields);
                let (level, _) = levels.find(|(_, field)| field.id == *id)?;
                Some(BaseLevel { on_rows, level })
            })
    }

    fn values(&self) -> Vec<PivotValue> {
        let values = self.pivot.values.as_slice().iter();
        values.filter_map(|value| self.value(value)).collect()
    }

    fn value(&self, value: &sheetwrite_document::PivotValue) -> Option<PivotValue> {
        let name = value.caption.as_ref().map(|text| text.as_str().to_owned());
        let summary = match &value.source {
            PivotValueSource::Field(summary) => summary,
            PivotValueSource::Measure(id) => {
                return Some(PivotValue {
                    field: 0,
                    aggregation: Aggregation::Count,
                    name,
                    measure: Some(id.as_str().to_owned()),
                    show_as: None,
                })
            }
        };

        let field = *self.numbers.get(&summary.field_id)?;
        let aggregation = if field >= CALC_FIELD_BASE {
            Aggregation::Sum
        } else {
            aggregation_of(summary.aggregation)
        };
        let shown_as = summary.shown_as.as_ref();

        Some(PivotValue {
            field,
            aggregation,
            name,
            measure: None,
            show_as: shown_as.map(|shown| Box::new(self.show_as(shown))),
        })
    }

    fn show_as(&self, shown: &PivotShownAs) -> ShowAs {
        let compared = |base: &PivotBaseItem| BaseRef {
            base: self.level_of(&base.field_id),
            item: match &base.item {
                PivotComparison::Item(item) => BaseItem::Item(value_of(&item.value)),
                PivotComparison::Previous(_) => BaseItem::Previous,
                PivotComparison::Next(_) => BaseItem::Next,
            },
        };

        match shown {
            PivotShownAs::PercentOfGrandTotal(_) => ShowAs::PercentOfTotal,
            PivotShownAs::PercentOfColumnTotal(_) => ShowAs::PercentOfColumn,
            PivotShownAs::PercentOfRowTotal(_) => ShowAs::PercentOfRow,
            PivotShownAs::PercentOfParentRowTotal(_) => ShowAs::PercentOfParentRow,
            PivotShownAs::PercentOfParentColumnTotal(_) => ShowAs::PercentOfParentColumn,
            PivotShownAs::Index(_) => ShowAs::Index,
            PivotShownAs::PercentOfParentTotal(id) => ShowAs::PercentOfParent(self.level_of(id)),
            PivotShownAs::RunningTotal(id) => ShowAs::RunningTotal(self.level_of(id)),
            PivotShownAs::PercentRunningTotal(id) => {
                ShowAs::PercentOfRunningTotal(self.level_of(id))
            }
            PivotShownAs::RankFromSmallest(id) => ShowAs::RankAscending(self.level_of(id)),
            PivotShownAs::RankFromLargest(id) => ShowAs::RankDescending(self.level_of(id)),
            PivotShownAs::PercentOf(base) => ShowAs::Percent(compared(base)),
            PivotShownAs::DifferenceFrom(base) => ShowAs::Difference(compared(base)),
            PivotShownAs::PercentDifferenceFrom(base) => ShowAs::PercentDifference(compared(base)),
        }
    }

    fn value_sorts(&self) -> Vec<ValueSort> {
        let axes = [(true, &self.rows), (false, &self.columns)];
        axes.into_iter()
            .flat_map(|(on_rows, fields)| {
                fields.iter().enumerate().filter_map(move |(level, field)| {
                    let sort = field.sort.as_ref()?;
                    let by_value = sort.by_value.as_ref()?;

                    Some(ValueSort {
                        on_rows,
                        level,
                        slot: *self.slots.get(&by_value.value_id)?,
                        path: by_value
                            .other_axis_item
                            .as_ref()
                            .map(items)
                            .unwrap_or_default(),
                        descending: sort.is_descending,
                    })
                })
            })
            .collect()
    }

    fn options(&self) -> OutputOptions {
        let pivot = self.pivot;
        let text = |own: &Option<PivotOwnText>| own.as_ref().map(|text| text.as_str().to_owned());
        let report_filters = pivot.axes.report_filters.as_slice().iter();

        let mut options = OutputOptions {
            row_levels: self.levels(&self.rows),
            column_levels: self.levels(&self.columns),
            values_on_rows: pivot.has_values_on_rows,
            values_position: self.values_position(),
            values_form: form(pivot.form),
            field_headers: !pivot.hides_field_headers,
            report_filters: report_filters
                .filter_map(|id| self.numbers.get(id).copied())
                .collect(),
            empty_text: text(&pivot.empty_text),
            error_text: text(&pivot.error_text),
            row_caption: text(&pivot.row_header),
            column_caption: text(&pivot.column_header),
            field_names: Vec::new(),
            item_names: Vec::new(),
            collapsed: Vec::new(),
            item_orders: Vec::new(),
        };

        for field in pivot.fields.as_slice() {
            // A calculated field is only a value, which has a caption of its own.
            match self.numbers.get(&field.id) {
                Some(&number) if number < CALC_FIELD_BASE => {
                    add_field_options(&mut options, field, number);
                }
                Some(_) | None => {}
            }
        }

        options
    }

    /// The document counts fields that the plan leaves out.
    fn values_position(&self) -> usize {
        let (axis, planned) = if self.pivot.has_values_on_rows {
            (&self.pivot.axes.rows, &self.rows)
        } else {
            (&self.pivot.axes.columns, &self.columns)
        };

        self.pivot
            .values_position
            .map_or(planned.len(), |position| {
                let outside = axis.as_slice().iter().take(usize::from(position.get()));
                outside.filter(|id| self.numbers.contains_key(id)).count()
            })
    }

    fn levels(&self, fields: &[&PivotField]) -> Vec<LevelOptions> {
        let innermost = fields.len().checked_sub(1);
        let levels = fields.iter().enumerate();
        levels
            .map(|(level, field)| {
                let mut options = self.level(field);
                if Some(level) == innermost {
                    // It has none, so a change of them changes nothing.
                    options.subtotal = true;
                    options.subtotal_top = true;
                }
                options
            })
            .collect()
    }

    fn level(&self, field: &PivotField) -> LevelOptions {
        let (pivot, own) = (self.pivot, &field.layout);
        let (subtotal, subtotal_top) = match own.subtotals {
            None => match pivot.subtotals {
                None | Some(PivotSubtotals::Top) => (true, true),
                Some(PivotSubtotals::Bottom) => (true, false),
                Some(PivotSubtotals::None) => (false, true),
            },
            Some(PivotFieldSubtotals::Automatic | PivotFieldSubtotals::Top) => (true, true),
            Some(PivotFieldSubtotals::Bottom) => (true, false),
            Some(PivotFieldSubtotals::None) => (false, true),
        };

        LevelOptions {
            form: form(own.form.or(pivot.form)),
            subtotal,
            subtotal_top,
            repeat_labels: own.repeats_labels.unwrap_or(pivot.repeats_labels),
            blank_after: own
                .has_blank_line_after_items
                .unwrap_or(pivot.has_blank_line_after_items),
        }
    }
}

fn add_field_options(options: &mut OutputOptions, field: &PivotField, number: usize) {
    if let Some(caption) = &field.caption {
        let named = (number, caption.as_str().to_owned());
        options.field_names.push(named);
    }

    let item_names = field.item_names.iter().flat_map(|names| names.as_slice());
    options.item_names.extend(item_names.map(|named| ItemName {
        field: number,
        item: value_of(&named.item),
        name: named.name.as_str().to_owned(),
    }));

    let collapsed_items = field.collapsed_items.as_ref();
    options.collapsed.extend(collapsed_items.map(|collapsed| {
        let (all, named) = match collapsed {
            PivotCollapsedItems::Only(named) => (false, named),
            PivotCollapsedItems::AllBut(named) => (true, named),
        };
        Collapsed {
            field: number,
            all,
            items: items(named),
        }
    }));

    if field.sort.is_none() {
        let item_order = field.item_order.as_ref();
        options
            .item_orders
            .extend(item_order.map(|order| ItemOrder {
                field: number,
                items: items(order),
            }));
    }
}

fn is_descending(field: &PivotField) -> bool {
    field.sort.as_ref().is_some_and(|sort| sort.is_descending)
}

const fn form(form: Option<PivotForm>) -> Form {
    match form {
        None | Some(PivotForm::Compact) => Form::Compact,
        Some(PivotForm::Outline) => Form::Outline,
        Some(PivotForm::Tabular) => Form::Tabular,
    }
}

fn value_of(value: &ScalarValue) -> Value {
    match value {
        ScalarValue::Null => Value::Blank,
        ScalarValue::Logical(logical) => Value::Bool(*logical),
        ScalarValue::Number(number) => Value::number(number.get()),
        ScalarValue::Text(text) => Value::text(text.as_str()),
    }
}

fn items(items: &PivotItems) -> Vec<Value> {
    items.as_slice().iter().map(value_of).collect()
}

const fn aggregation_of(aggregation: PivotAggregation) -> Aggregation {
    match aggregation {
        PivotAggregation::Sum => Aggregation::Sum,
        // The engine names these two as the worksheet functions are named.
        PivotAggregation::Count => Aggregation::CountA,
        PivotAggregation::CountNumbers => Aggregation::Count,
        PivotAggregation::CountDistinct => Aggregation::DistinctCount,
        PivotAggregation::Average => Aggregation::Average,
        PivotAggregation::Min => Aggregation::Min,
        PivotAggregation::Max => Aggregation::Max,
        PivotAggregation::Product => Aggregation::Product,
        PivotAggregation::StandardDeviation => Aggregation::StdDev,
        PivotAggregation::PopulationStandardDeviation => Aggregation::StdDevP,
        PivotAggregation::Variance => Aggregation::Var,
        PivotAggregation::PopulationVariance => Aggregation::VarP,
    }
}

fn group_rule(grouping: &PivotGrouping) -> GroupRule {
    let bounds = |start: Option<FiniteNumber>, end: Option<FiniteNumber>| GroupBounds {
        start: start.map(FiniteNumber::get),
        end: end.map(FiniteNumber::get),
    };

    match grouping {
        PivotGrouping::Dates(dates) => GroupRule::Dates {
            part: match dates.part {
                PivotDatePart::Year => DatePart::Years,
                PivotDatePart::Quarter => DatePart::Quarters,
                PivotDatePart::Month => DatePart::Months,
                PivotDatePart::Day => DatePart::Days,
                PivotDatePart::Hour => DatePart::Hours,
                PivotDatePart::Minute => DatePart::Minutes,
                PivotDatePart::Second => DatePart::Seconds,
            },
            days: dates.day_count.map_or(1, |count| u32::from(count.get())),
            bounds: bounds(dates.start, dates.end),
        },
        PivotGrouping::Numbers(numbers) => GroupRule::Numbers {
            by: numbers.width.get(),
            bounds: bounds(numbers.start, numbers.end),
        },
        PivotGrouping::Items(named) => {
            let groups = named.as_slice().iter();
            GroupRule::Items(
                groups
                    .map(|group| ItemGroup {
                        name: group.name.as_str().into(),
                        items: items(&group.items),
                    })
                    .collect(),
            )
        }
    }
}

fn value_rule(condition: &PivotValueCondition) -> ValueRule {
    // Excel takes the two ends in any order.
    let ends = |range: &PivotNumberRange| {
        let (from, to) = (range.from.get(), range.to.get());
        (from.min(to), from.max(to))
    };
    let top = |bottom: bool, rank: &PivotRank| ValueRule::Top {
        bottom,
        by: match rank.unit {
            PivotRankUnit::Item => TopBy::Items,
            PivotRankUnit::Percent => TopBy::Percent,
            PivotRankUnit::Sum => TopBy::Sum,
        },
        count: rank.amount.get(),
    };

    match condition {
        PivotValueCondition::Equal(number) => ValueRule::Equal(number.get()),
        PivotValueCondition::NotEqual(number) => ValueRule::NotEqual(number.get()),
        PivotValueCondition::Greater(number) => ValueRule::Greater(number.get()),
        PivotValueCondition::GreaterOrEqual(number) => ValueRule::GreaterOrEqual(number.get()),
        PivotValueCondition::Less(number) => ValueRule::Less(number.get()),
        PivotValueCondition::LessOrEqual(number) => ValueRule::LessOrEqual(number.get()),
        PivotValueCondition::Between(range) => {
            let (low, high) = ends(range);
            ValueRule::Between(low, high)
        }
        PivotValueCondition::NotBetween(range) => {
            let (low, high) = ends(range);
            ValueRule::NotBetween(low, high)
        }
        PivotValueCondition::Largest(rank) => top(false, rank),
        PivotValueCondition::Smallest(rank) => top(true, rank),
    }
}

#[cfg(test)]
mod tests;
