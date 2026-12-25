//! What a pivot shows, in the form that its calculation reads: fields by number, items as keys.

use super::calc::CalculatedField;
use super::filters::{DateFilter, LabelFilter, PivotFilter};
use super::grouping::FieldGroup;
use super::layout::options::OutputOptions;
use super::show_as::ShowAs;
use super::value_filters::ValueFilter;
use crate::types::Value;

/// Grouped field `g` is `GROUP_FIELD_BASE + g` in a definition, past every source field (Excel's
/// 16,384 columns), so a column added to the source does not renumber it. The cache numbers it
/// after the source's own fields.
pub(crate) const GROUP_FIELD_BASE: usize = 16_384;
/// On the wire, value field `CALC_FIELD_BASE + c` shows calculated field `c`.
pub(crate) const CALC_FIELD_BASE: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Aggregation {
    Sum,
    Count,
    Average,
    Min,
    Max,
    CountA,
    DistinctCount,
    Product,
    StdDev,
    StdDevP,
    Var,
    VarP,
}

impl Aggregation {
    /// The wire codes are SUM 0, COUNT 1, AVERAGE 2, MIN 3, MAX 4, COUNTA 5, DISTINCTCOUNT 6,
    /// PRODUCT 8, STDEV 9, STDEVP 10, VAR 11 and VARP 12 (7 marks a measure).
    pub(crate) const fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::Sum,
            1 => Self::Count,
            2 => Self::Average,
            3 => Self::Min,
            4 => Self::Max,
            5 => Self::CountA,
            6 => Self::DistinctCount,
            8 => Self::Product,
            9 => Self::StdDev,
            10 => Self::StdDevP,
            11 => Self::Var,
            12 => Self::VarP,
            _ => return None,
        })
    }

    /// Excel heads a value field with this prefix: `StdDev` in "`StdDev` of Sales".
    pub(super) const fn caption(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count | Self::CountA => "Count",
            Self::Average => "Average",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::DistinctCount => "Distinct Count",
            Self::Product => "Product",
            Self::StdDev => "StdDev",
            Self::StdDevP => "StdDevp",
            Self::Var => "Var",
            Self::VarP => "Varp",
        }
    }

    /// COUNT skips errors and COUNTA counts them, as the worksheet functions
    /// do; every other aggregate shows the first error of its rows.
    pub(super) const fn shows_errors(self) -> bool {
        !matches!(self, Self::Count | Self::CountA)
    }

    /// PRODUCT and the deviations keep every number like MIN and MAX: removing a row then needs no
    /// division or cancellation that would drift from a fresh build.
    pub(super) const fn keeps_multiset(self) -> bool {
        matches!(
            self,
            Self::Min
                | Self::Max
                | Self::DistinctCount
                | Self::Product
                | Self::StdDev
                | Self::StdDevP
                | Self::Var
                | Self::VarP
        )
    }

    /// The deviations take their mean from the exact sum.
    pub(super) const fn keeps_sum(self) -> bool {
        matches!(
            self,
            Self::Sum | Self::Average | Self::StdDev | Self::StdDevP | Self::Var | Self::VarP
        )
    }
}

/// One value field of a pivot. An optional caption replaces the generated "Sum of Field".
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PivotValue {
    pub(crate) field: usize,
    pub(crate) aggregation: Aggregation,
    pub(crate) name: Option<String>,
    /// Measure values keep no row contributions.
    pub(crate) measure: Option<String>,
    /// `None` shows the aggregate as it is, and keeps the common value field small.
    pub(crate) show_as: Option<Box<ShowAs>>,
}

impl PivotValue {
    /// Calculated fields are numbered from `first`: [`CALC_FIELD_BASE`] in a saved definition,
    /// after the source's and grouped fields in a cache. They keep no row contributions.
    pub(crate) fn calculated(&self, first: usize) -> Option<usize> {
        self.measure
            .is_none()
            .then(|| self.field.checked_sub(first))
            .flatten()
    }
}

/// Orders the items of one axis level by value field `slot`'s aggregate in the item of the other
/// axis that `path` names (outer keys first; empty for the Grand Total), as Excel's Sort Smallest
/// to Largest on a value cell does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueSort {
    pub(crate) on_rows: bool,
    pub(crate) level: usize,
    pub(crate) slot: usize,
    pub(crate) path: Vec<Value>,
    pub(crate) descending: bool,
}

/// All the cache needs to group and aggregate. The source and anchor are the store's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PivotDefinition {
    pub(crate) rows: Vec<usize>,
    pub(crate) columns: Vec<usize>,
    pub(crate) values: Vec<PivotValue>,
    pub(crate) filters: Vec<PivotFilter>,
    pub(crate) date_filters: Vec<DateFilter>,
    pub(crate) label_filters: Vec<LabelFilter>,
    pub(crate) value_filters: Vec<ValueFilter>,
    pub(crate) row_descending: Vec<bool>,
    pub(crate) column_descending: Vec<bool>,
    pub(crate) row_totals: bool,
    pub(crate) column_totals: bool,
    pub(crate) options: OutputOptions,
    /// These are numbered from [`GROUP_FIELD_BASE`] in the lists above.
    pub(crate) groups: Vec<FieldGroup>,
    pub(crate) calculated: Vec<CalculatedField>,
    /// These levels sort by a value field instead of their labels.
    pub(crate) value_sorts: Vec<ValueSort>,
}

impl PivotDefinition {
    pub(super) fn filter_on(&self, field: usize) -> Option<&PivotFilter> {
        self.filters.iter().find(|filter| filter.field == field)
    }

    pub(super) const fn has_row_filters(&self) -> bool {
        !self.filters.is_empty() || !self.date_filters.is_empty() || !self.label_filters.is_empty()
    }

    /// The fields that grouped fields group count too, so a source narrower than this is invalid.
    pub(crate) fn max_field(&self) -> Option<usize> {
        self.rows
            .iter()
            .chain(&self.columns)
            .chain(
                self.values
                    .iter()
                    .filter(|value| value.calculated(CALC_FIELD_BASE).is_none())
                    .map(|value| &value.field),
            )
            .chain(self.filters.iter().map(|filter| &filter.field))
            .chain(&self.options.report_filters)
            .chain(self.date_filters.iter().map(|filter| &filter.field))
            .copied()
            .filter(|&field| field < GROUP_FIELD_BASE)
            .chain(self.groups.iter().map(FieldGroup::base))
            .max()
    }

    /// [`PivotCache::update`] takes new row filters alone.
    pub(crate) fn same_but_row_filters(&self, other: &Self) -> bool {
        // The fields are named one by one, so a new field must say which side it is on.
        let Self {
            rows,
            columns,
            values,
            filters: _,
            date_filters: _,
            label_filters: _,
            value_filters,
            row_descending,
            column_descending,
            row_totals,
            column_totals,
            options,
            groups,
            calculated,
            value_sorts,
        } = self;

        *rows == other.rows
            && *columns == other.columns
            && *values == other.values
            && *value_filters == other.value_filters
            && *row_descending == other.row_descending
            && *column_descending == other.column_descending
            && *row_totals == other.row_totals
            && *column_totals == other.column_totals
            && *options == other.options
            && *groups == other.groups
            && *calculated == other.calculated
            && *value_sorts == other.value_sorts
    }

    /// An automatic grouping bound moves every key, and a calculated field resolves its names
    /// against the headers, so such an edit rebuilds the cache.
    pub(crate) fn rebuilds_on_edit(&self, headers_changed: bool) -> bool {
        (headers_changed && !self.calculated.is_empty())
            || self.groups.iter().any(FieldGroup::has_auto_bounds)
    }

    /// Numbers grouped field `GROUP_FIELD_BASE + g` as `width + g`, after a source of `width`
    /// fields, as a [`GroupedSource`] reads it, and calculated fields after the grouped ones, where
    /// the cache keeps their names.
    pub(super) fn with_grouped_fields(&self, width: usize) -> Self {
        let renumber = |field: &mut usize| {
            if *field >= GROUP_FIELD_BASE {
                *field = *field - GROUP_FIELD_BASE + width;
            }
        };

        let mut definition = self.clone();
        definition.rows.iter_mut().for_each(&renumber);
        definition.columns.iter_mut().for_each(&renumber);
        for value in &mut definition.values {
            match value.calculated(CALC_FIELD_BASE) {
                Some(calculated) => value.field = width + self.groups.len() + calculated,
                None => renumber(&mut value.field),
            }
        }

        for filter in &mut definition.filters {
            renumber(&mut filter.field);
        }

        for filter in &mut definition.date_filters {
            renumber(&mut filter.field);
        }

        for filter in &mut definition.label_filters {
            renumber(&mut filter.field);
        }

        for filter in &mut definition.value_filters {
            renumber(&mut filter.field);
        }

        let options = &mut definition.options;
        options.report_filters.iter_mut().for_each(&renumber);
        for (field, _) in &mut options.field_names {
            renumber(field);
        }

        for name in &mut options.item_names {
            renumber(&mut name.field);
        }

        for collapsed in &mut options.collapsed {
            renumber(&mut collapsed.field);
        }

        for order in &mut options.item_orders {
            renumber(&mut order.field);
        }

        definition
    }

    pub(crate) fn retained_bytes(&self) -> usize {
        (self.rows.capacity() + self.columns.capacity()) * size_of::<usize>()
            + value_bytes(&self.values)
            + self.filters.capacity() * size_of::<PivotFilter>()
            + self
                .filters
                .iter()
                .map(PivotFilter::retained_bytes)
                .sum::<usize>()
            + self.row_descending.capacity()
            + self.column_descending.capacity()
            + self.date_filters.capacity() * size_of::<DateFilter>()
            + self.label_filters.capacity() * size_of::<LabelFilter>()
            + self.value_filters.capacity() * size_of::<ValueFilter>()
            + self.groups.capacity() * size_of::<FieldGroup>()
            + self
                .calculated
                .iter()
                .map(|field| field.name.capacity() + field.formula.capacity())
                .sum::<usize>()
            + self.value_sorts.capacity() * size_of::<ValueSort>()
            + self.options.retained_bytes()
    }
}

pub(super) fn value_bytes(values: &Vec<PivotValue>) -> usize {
    values.capacity() * size_of::<PivotValue>()
        + values
            .iter()
            .flat_map(|value| [&value.name, &value.measure])
            .filter_map(Option::as_ref)
            .map(String::capacity)
            .sum::<usize>()
}

pub(super) fn text_bytes(values: &[Value]) -> usize {
    values
        .iter()
        .map(|value| match value {
            Value::Text(text) => text.len(),
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
        })
        .sum()
}
