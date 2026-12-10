//! The reader of a `setPivots` payload: each pivot definition in wire
//! order, and one field reader per part of it, each reading its slots and
//! answering `None` for a malformed payload.

use super::*;
use crate::pivot::Form;

impl Payload<'_> {
    fn number(&mut self) -> Option<f64> {
        let number = *self.numbers.get(self.at)?;
        self.at += 1;
        number.is_finite().then_some(number)
    }

    fn index(&mut self) -> Option<u32> {
        as_index(self.number()?)
    }

    /// Skips `count` unused slots, which must still be finite numbers.
    fn skip(&mut self, count: usize) -> Option<()> {
        for _ in 0..count {
            self.number()?;
        }
        Some(())
    }

    /// A count of items that each take `numbers_per_item` numbers; a count
    /// the rest of the payload cannot hold is malformed.
    fn count(&mut self, numbers_per_item: usize) -> Option<usize> {
        let count = usize_from_u32(self.index()?);
        (count.saturating_mul(numbers_per_item) <= self.numbers.len() - self.at).then_some(count)
    }

    /// [`Self::count`] of a section after the value filters, 0 at the end of
    /// the payload: the last pivot may stop after its value filters, as a
    /// payload written before groups, calculated fields, Show Values As and
    /// value sorts does (the benchmark fixtures encode one pivot by hand).
    fn trailing_count(&mut self, numbers_per_item: usize) -> Option<usize> {
        if self.at == self.numbers.len() {
            return Some(0);
        }
        self.count(numbers_per_item)
    }

    fn text(&mut self) -> Option<String> {
        let index = self.index()?;
        self.strings.get(usize_from_u32(index)).cloned()
    }

    fn fields(&mut self) -> Option<Vec<usize>> {
        let count = self.count(1)?;
        (0..count)
            .map(|_| Some(usize_from_u32(self.index()?)))
            .collect()
    }

    /// The next pivot definition in wire order; `None` for a malformed
    /// payload or one that names a grouped or calculated field it lacks.
    pub(super) fn definition(&mut self) -> Option<SheetPivot> {
        let id = self.text()?;
        let source = self.source()?;
        let anchor = (self.index()?, self.index()?);
        let rows = self.fields()?;
        let columns = self.fields()?;
        let mut values = self.value_fields()?;
        if values.iter().any(|value| value.measure.is_some())
            && !matches!(source, SourceRef::Model { .. })
        {
            return None;
        }
        let filters = self.filters()?;
        let SortDirections {
            rows: row_descending,
            columns: column_descending,
        } = self.sort(&rows, &columns)?;
        let flags = self.index()?;
        let on_axis = |field: &usize| rows.contains(field) || columns.contains(field);
        let mut label_filters = self.label_filters()?;
        label_filters.retain(|filter| on_axis(&filter.field));
        let mut value_filters = self.value_filters()?;
        value_filters.retain(|filter| on_axis(&filter.field) && filter.slot < values.len());
        let groups = self.groups()?;
        let calculated = self.calculated_fields()?;
        self.show_values_as(&mut values, &rows, &columns)?;
        let value_sorts = self.value_sorts(&rows, &columns, values.len())?;
        let date_filters = self.date_filters()?;
        let options = self.output_options(rows.len(), columns.len())?;

        let definition = PivotDefinition {
            rows,
            columns,
            values,
            filters,
            date_filters,
            label_filters,
            value_filters,
            row_descending,
            column_descending,
            row_totals: flags & FLAG_ROW_TOTALS != 0,
            column_totals: flags & FLAG_COLUMN_TOTALS != 0,
            options,
            groups,
            calculated,
            value_sorts,
        };
        derived_fields_exist(&definition).then_some(SheetPivot {
            id,
            source,
            anchor,
            definition,
        })
    }
}

/// The level of base field `field` on the row or column axis, 1 for the
/// outer field; `None` when it is on neither.
fn base_level(field: usize, rows: &[usize], columns: &[usize]) -> Option<BaseLevel> {
    let level_in = |fields: &[usize]| {
        fields
            .iter()
            .position(|&axis_field| axis_field == field)
            .map(|index| u32_from_usize(index) + 1)
    };
    level_in(rows)
        .map(|level| BaseLevel {
            on_rows: true,
            level,
        })
        .or_else(|| {
            level_in(columns).map(|level| BaseLevel {
                on_rows: false,
                level,
            })
        })
}

/// Whether every grouped and calculated field a definition names exists.
fn derived_fields_exist(definition: &PivotDefinition) -> bool {
    let grouped_ok = |field: usize| {
        field < GROUP_FIELD_BASE || field - GROUP_FIELD_BASE < definition.groups.len()
    };
    let fields = definition
        .rows
        .iter()
        .chain(&definition.columns)
        .chain(definition.filters.iter().map(|filter| &filter.field))
        .chain(definition.label_filters.iter().map(|filter| &filter.field))
        .chain(definition.value_filters.iter().map(|filter| &filter.field));
    let values_ok = definition
        .values
        .iter()
        .all(|value| match value.calculated(CALC_FIELD_BASE) {
            Some(calculated) => calculated < definition.calculated.len(),
            None => grouped_ok(value.field),
        });
    values_ok
        && fields.copied().all(grouped_ok)
        && definition
            .groups
            .iter()
            .all(|group| group.base() < GROUP_FIELD_BASE)
}

impl Payload<'_> {
    /// The descending flag of each row and column level. A sort on a field
    /// outside its axis is ignored; levels without one sort ascending.
    fn sort(&mut self, rows: &[usize], columns: &[usize]) -> Option<SortDirections> {
        let mut directions = SortDirections {
            rows: vec![false; rows.len()],
            columns: vec![false; columns.len()],
        };
        for _ in 0..self.count(SORT_NUMBERS)? {
            let (axis, field, descending) =
                (self.index()?, usize_from_u32(self.index()?), self.index()?);
            let (fields, levels) = match axis {
                SORT_ROWS => (rows, &mut directions.rows),
                SORT_COLUMNS => (columns, &mut directions.columns),
                _ => return None,
            };
            if let Some(level) = fields.iter().position(|&axis_field| axis_field == field) {
                levels[level] = descending != 0;
            }
        }
        Some(directions)
    }
}

/// Whether each row and column level of a pivot sorts descending.
struct SortDirections {
    rows: Vec<bool>,
    columns: Vec<bool>,
}

impl Payload<'_> {
    /// A text slot, or `None` inside the `Some` for [`NO_NAME`].
    #[expect(
        clippy::option_option,
        reason = "the outer `None` is a malformed payload, the inner one an absent text, as `Payload` reads every slot"
    )]
    pub(super) fn optional_text(&mut self) -> Option<Option<String>> {
        let slot = self.number()?;
        if slot == NO_NAME {
            return Some(None);
        }
        Some(Some(
            self.strings.get(usize_from_u32(as_index(slot)?))?.clone(),
        ))
    }

    /// The report layout and captions: `[flags, valuesPosition, valuesForm,
    /// emptyText, errorText, rowCaption, columnCaption,
    /// ...rowLevels, ...columnLevels, nFieldNames, ...(field, name),
    /// nItemNames, ...(field, kind, payload, name), nCollapsed, ...(field,
    /// all, nItems, ...(kind, payload)), nOrders, ...(field, nItems,
    /// ...(kind, payload))]`, one level per row and column
    /// field (see [`LevelOptions::from_bits`]).
    /// A payload that ends before them, as core sends a last pivot with
    /// Excel's defaults, takes compact form with subtotals at the top.
    pub(super) fn output_options(&mut self, rows: usize, columns: usize) -> Option<OutputOptions> {
        if self.at == self.numbers.len() {
            return Some(OutputOptions::uniform(rows, columns, Form::Compact, true));
        }
        let flags = self.index()?;
        let values_position = usize_from_u32(self.index()?);
        let values_form = LevelOptions::from_bits(self.index()?)?.form;
        let (empty_text, error_text) = (self.optional_text()?, self.optional_text()?);
        let (row_caption, column_caption) = (self.optional_text()?, self.optional_text()?);
        let mut levels = |count: usize| -> Option<Vec<LevelOptions>> {
            let mut list = Vec::with_capacity(count);
            for _ in 0..count {
                list.push(LevelOptions::from_bits(self.index()?)?);
            }
            Some(list)
        };
        let (row_levels, column_levels) = (levels(rows)?, levels(columns)?);
        let mut field_names = Vec::new();
        for _ in 0..self.count(FIELD_NAME_NUMBERS)? {
            field_names.push((usize_from_u32(self.index()?), self.text()?));
        }
        let item_names = self.item_names()?;
        let collapsed = self.collapsed()?;
        let item_orders = self.item_orders()?;

        Some(OutputOptions {
            row_levels,
            column_levels,
            values_on_rows: flags & OUTPUT_VALUES_ON_ROWS != 0,
            values_position,
            values_form,
            field_headers: flags & OUTPUT_FIELD_HEADERS != 0,
            report_filter_rows: flags & OUTPUT_REPORT_FILTER_ROWS != 0,
            empty_text,
            error_text,
            row_caption,
            column_caption,
            field_names,
            item_names,
            collapsed,
            item_orders,
        })
    }

    /// The output options' custom item names: `nItemNames, ...(field, kind,
    /// payload, name)`.
    pub(super) fn item_names(&mut self) -> Option<Vec<ItemName>> {
        let mut names = Vec::new();
        for _ in 0..self.count(ITEM_NAME_NUMBERS)? {
            let field = usize_from_u32(self.index()?);
            let item = self.filter_value()?;
            let name = self.text()?;
            names.push(ItemName { field, item, name });
        }
        Some(names)
    }

    /// The output options' collapsed items: `nCollapsed, ...(field, all,
    /// nItems, ...(kind, payload))`.
    pub(super) fn collapsed(&mut self) -> Option<Vec<Collapsed>> {
        let mut collapsed = Vec::new();
        for _ in 0..self.count(COLLAPSED_NUMBERS)? {
            let (field, all) = (usize_from_u32(self.index()?), self.index()? != 0);
            let mut items = Vec::new();
            for _ in 0..self.count(FILTER_VALUE_NUMBERS)? {
                items.push(self.filter_value()?);
            }
            collapsed.push(Collapsed { field, all, items });
        }
        Some(collapsed)
    }

    /// The output options' manual item orders: `nOrders, ...(field,
    /// nItems, ...(kind, payload))`.
    pub(super) fn item_orders(&mut self) -> Option<Vec<ItemOrder>> {
        let mut orders = Vec::new();
        for _ in 0..self.count(ITEM_ORDER_NUMBERS)? {
            let field = usize_from_u32(self.index()?);
            let mut items = Vec::new();
            for _ in 0..self.count(FILTER_VALUE_NUMBERS)? {
                items.push(self.filter_value()?);
            }
            orders.push(ItemOrder { field, items });
        }
        Some(orders)
    }

    pub(super) fn source(&mut self) -> Option<SourceRef> {
        match self.index()? {
            SOURCE_RANGE => {
                let sheet = usize_from_u32(self.index()?);
                let (r0, c0, r1, c1) = (self.index()?, self.index()?, self.index()?, self.index()?);
                if r0 > r1 || c0 > c1 {
                    return None;
                }
                Some(SourceRef::Range {
                    sheet,
                    rows: (r0, r1),
                    cols: (c0, c1),
                })
            }
            SOURCE_TABLE => {
                let table = self.text()?;
                self.skip(TABLE_SOURCE_PADDING)?;
                Some(SourceRef::Table(table))
            }
            SOURCE_MODEL => {
                let table = self.text()?;
                // Two string slots per field; core bounds fields like other lists.
                let count = self.count(2)?;
                if count > MAX_MODEL_FIELDS {
                    return None;
                }

                let mut fields = Vec::with_capacity(count);
                for _ in 0..count {
                    let table = self.text()?;
                    let column = self.text()?;
                    fields.push(ColumnRef { table, column });
                }
                Some(SourceRef::Model { table, fields })
            }
            SOURCE_INVALID => {
                // Core sends no sheet or table here: the slot holds its
                // absent-string marker.
                self.number()?;
                self.skip(INVALID_SOURCE_PADDING)?;
                Some(SourceRef::Invalid)
            }
            _ => None,
        }
    }

    pub(super) fn value_fields(&mut self) -> Option<Vec<PivotValue>> {
        let count = self.count(VALUE_NUMBERS)?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            let field_slot = usize_from_u32(self.index()?);
            let aggregation_code = self.index()?;
            let measure = if aggregation_code == MEASURE_VALUE_CODE {
                Some(self.strings.get(field_slot)?.clone())
            } else {
                None
            };
            let field = if measure.is_some() { 0 } else { field_slot };
            let aggregation = if measure.is_some() {
                Aggregation::Count
            } else if field >= CALC_FIELD_BASE {
                // Excel sums a calculated field, whatever it is set to.
                Aggregation::Sum
            } else {
                Aggregation::from_code(aggregation_code)?
            };
            let name_slot = self.number()?;
            let name = if name_slot == NO_NAME {
                None
            } else {
                Some(
                    self.strings
                        .get(usize_from_u32(as_index(name_slot)?))?
                        .clone(),
                )
            };

            values.push(PivotValue {
                field,
                aggregation,
                name,
                measure,
                show_as: None,
            });
        }
        Some(values)
    }

    pub(super) fn filters(&mut self) -> Option<Vec<PivotFilter>> {
        let count = self.count(FILTER_NUMBERS)?;
        let mut filters = Vec::with_capacity(count);
        for _ in 0..count {
            let field = usize_from_u32(self.index()?);
            let keep = self.filter_values()?;
            filters.push(PivotFilter::new(field, keep));
        }
        Some(filters)
    }

    /// A count, then that many kept values (see [`Self::filter_value`]).
    pub(super) fn filter_values(&mut self) -> Option<Vec<Value>> {
        let count = self.count(FILTER_VALUE_NUMBERS)?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(self.filter_value()?);
        }
        Some(values)
    }

    /// One kept value: a kind, then its payload (unused for a blank).
    pub(super) fn filter_value(&mut self) -> Option<Value> {
        match self.index()? {
            FILTER_NULL => {
                self.number()?;
                Some(Value::Blank)
            }
            FILTER_NUMBER => Some(Value::number(self.number()?)),
            FILTER_TEXT => Some(Value::text(self.text()?)),
            FILTER_BOOL => Some(Value::Bool(self.index()? != 0)),
            _ => None,
        }
    }

    /// Label filters: a field, an operator, and two operands as kept values
    /// (see [`LabelFilter::new`]).
    pub(super) fn label_filters(&mut self) -> Option<Vec<LabelFilter>> {
        let count = self.count(LABEL_FILTER_NUMBERS)?;
        (0..count)
            .map(|_| {
                let field = usize_from_u32(self.index()?);
                let op = self.index()?;
                let operands = [self.filter_value()?, self.filter_value()?];
                LabelFilter::new(field, op, operands)
            })
            .collect()
    }

    /// Date filters, after the sorts by value: a field and the serials of
    /// its first and last day.
    pub(super) fn date_filters(&mut self) -> Option<Vec<DateFilter>> {
        let count = self.trailing_count(DATE_FILTER_NUMBERS)?;
        (0..count)
            .map(|_| {
                let field = usize_from_u32(self.index()?);
                let (start, end) = (self.number()?, self.number()?);
                (start <= end).then_some(DateFilter { field, start, end })
            })
            .collect()
    }

    /// Value filters: a field, a value field slot, an operator and two
    /// numbers (see [`ValueRule::from_code`]).
    pub(super) fn value_filters(&mut self) -> Option<Vec<ValueFilter>> {
        let count = self.count(VALUE_FILTER_NUMBERS)?;
        (0..count)
            .map(|_| {
                let field = usize_from_u32(self.index()?);
                let slot = usize_from_u32(self.index()?);
                let op = self.index()?;
                let rule = ValueRule::from_code(op, self.number()?, self.number()?)?;
                Some(ValueFilter { field, slot, rule })
            })
            .collect()
    }

    /// Grouped fields: a base field, a kind, a name (or `NO_NAME`), then the
    /// rule (see [`Self::group_rule`]).
    pub(super) fn groups(&mut self) -> Option<Vec<FieldGroup>> {
        let count = self.trailing_count(GROUP_NUMBERS)?;
        let mut groups = Vec::with_capacity(count);
        for _ in 0..count {
            let base = usize_from_u32(self.index()?);
            let kind = self.index()?;
            let name_slot = self.number()?;
            let name = if name_slot == NO_NAME {
                None
            } else {
                Some(
                    self.strings
                        .get(usize_from_u32(as_index(name_slot)?))?
                        .clone(),
                )
            };
            let rule = self.group_rule(kind)?;
            groups.push(FieldGroup::new(base, name, rule));
        }
        Some(groups)
    }

    /// A grouping rule. Dates: a part, a number of days and the bounds;
    /// numbers: the range width and the bounds; items: the item groups, each
    /// a name and its kept values.
    pub(super) fn group_rule(&mut self, kind: u32) -> Option<GroupRule> {
        Some(match kind {
            GROUP_DATES => {
                let part = DatePart::from_code(self.index()?)?;
                let days = self.index()?.max(1);
                GroupRule::Dates {
                    part,
                    days,
                    bounds: self.bounds()?,
                }
            }
            GROUP_NUMBERS_KIND => {
                let by = self.number()?;
                if by <= 0.0 {
                    return None;
                }
                GroupRule::Numbers {
                    by,
                    bounds: self.bounds()?,
                }
            }
            GROUP_ITEMS => {
                let count = self.count(2)?;
                let mut groups = Vec::with_capacity(count);
                for _ in 0..count {
                    let name = self.text()?;
                    let items = self.filter_values()?;
                    groups.push(ItemGroup {
                        name: name.into(),
                        items,
                    });
                }
                GroupRule::Items(groups)
            }
            _ => return None,
        })
    }

    /// "Starting at" and "Ending at": each a flag (0 for auto) and a number.
    pub(super) fn bounds(&mut self) -> Option<GroupBounds> {
        let mut bound = || {
            let given = self.index()? != 0;
            let number = self.number()?;
            Some(given.then_some(number))
        };
        Some(GroupBounds {
            start: bound()?,
            end: bound()?,
        })
    }

    /// Calculated fields: a name and a formula, both strings.
    pub(super) fn calculated_fields(&mut self) -> Option<Vec<CalculatedField>> {
        let count = self.trailing_count(CALCULATED_NUMBERS)?;
        let mut fields = Vec::with_capacity(count);
        for _ in 0..count {
            fields.push(CalculatedField {
                name: self.text()?,
                formula: self.text()?,
            });
        }
        Some(fields)
    }

    /// Show Values As of each value field, in output order: a calculation
    /// code, a base field (or `NO_NAME`), and a base item kind and value;
    /// none at all when every value field shows its aggregates. A base
    /// field on neither axis leaves the calculation without one, which shows
    /// `#N/A` as in Excel.
    pub(super) fn show_values_as(
        &mut self,
        values: &mut [PivotValue],
        rows: &[usize],
        columns: &[usize],
    ) -> Option<()> {
        let count = self.trailing_count(SHOW_AS_NUMBERS)?;
        if count == 0 {
            return Some(());
        }
        if count != values.len() {
            return None;
        }
        for value in values {
            let code = self.index()?;
            let base_slot = self.number()?;
            let item_kind = self.index()?;
            let item_value = self.filter_value()?;
            let base = if base_slot == NO_NAME {
                None
            } else {
                base_level(usize_from_u32(as_index(base_slot)?), rows, columns)
            };
            let item = match item_kind {
                BASE_ITEM_NONE | BASE_ITEM_PREVIOUS => BaseItem::Previous,
                BASE_ITEM_VALUE => BaseItem::Item(item_value),
                BASE_ITEM_NEXT => BaseItem::Next,
                _ => return None,
            };
            let show = ShowAs::from_code(code, base, item)?;
            value.show_as = (show != ShowAs::Normal).then(|| Box::new(show));
        }
        Some(())
    }

    /// Sorts by value: an axis, the sorted field, a value field slot, a
    /// direction, and the other axis's items, outer first. A sort of a
    /// field off its axis, or of a missing value field, is ignored.
    pub(super) fn value_sorts(
        &mut self,
        rows: &[usize],
        columns: &[usize],
        values: usize,
    ) -> Option<Vec<ValueSort>> {
        let count = self.trailing_count(VALUE_SORT_NUMBERS)?;
        let mut sorts = Vec::with_capacity(count);
        for _ in 0..count {
            let (axis, field, slot) = (self.index()?, usize_from_u32(self.index()?), self.index()?);
            let descending = self.index()? != 0;
            let path = self.filter_values()?;
            let (on_rows, fields) = match axis {
                SORT_ROWS => (true, rows),
                SORT_COLUMNS => (false, columns),
                _ => return None,
            };
            let position = fields.iter().position(|&axis_field| axis_field == field);
            if let Some(level) = position.filter(|_| (usize_from_u32(slot)) < values) {
                sorts.push(ValueSort {
                    on_rows,
                    level,
                    slot: usize_from_u32(slot),
                    path,
                    descending,
                });
            }
        }
        Some(sorts)
    }
}
