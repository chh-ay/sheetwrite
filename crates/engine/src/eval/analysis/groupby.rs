//! Bounded grouping and pivot aggregation for the full engine.
use rustc_hash::FxHashMap;
use std::cmp::Ordering;

use super::super::calc_reason::CalcReason;
use super::super::lift::ValueArgs;
use super::super::matrix::{optional_ast, EvalMatrix, SPILL_MAX_BYTES, SPILL_MAX_RECOMPUTE_CELLS};
use super::super::shape::{ArrayShape, Extent};
use super::super::value::{bool_from_value, compare_values, number_from_value, text_from_value};
use super::super::Shapes;
use super::super::{EvalAt, EvalPass};
use super::lambda::Slot;
use crate::calc::{lookup_func, Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};
use grouping::{compare_group_values, key_part, range_number, KeyPart, TOTAL_LABEL};

/// This module is not a family, so the function registry does not list it.
pub(crate) mod grouping;

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    GROUPBY,
    PERCENTOF,
    PIVOTBY,
}

/// The arguments of `function` that take one value: whether there are
/// headers, how deep the totals go and how the fields relate. The sort order
/// can list several fields, and the filter is an array.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::GROUPBY => ValueArgs::at(&[3, 4, 7]),
        Function::PIVOTBY => ValueArgs::at(&[4, 5, 7]),
        Function::PERCENTOF => ValueArgs::NONE,
    }
}

const AGGREGATORS: &[&str] = &[
    "ARRAYTOTEXT",
    "AVERAGE",
    "CONCAT",
    "COUNT",
    "COUNTA",
    "MAX",
    "MEDIAN",
    "MIN",
    Function::PERCENTOF.name(),
    "PRODUCT",
    "STDEV.P",
    "STDEV.S",
    "SUM",
    "VAR.P",
    "VAR.S",
];
/// Source values that one grouping may place in groups, subtotals and totals,
/// counted once per value column: 64 MiB of 4-byte row numbers. Every
/// placement is one stored row number and, for `SUM` and `PERCENTOF`, one
/// value read per value column. These passes over the source do not count
/// against [`SPILL_MAX_RECOMPUTE_CELLS`]; the groups, sorting, output and other
/// aggregators do.
const GROUPING_MAX_PLACEMENTS: usize = SPILL_MAX_BYTES.div_euclid(4);
/// The label of the grand total when the axis also shows subtotals.
const GRAND_TOTAL_LABEL: &str = "Grand Total";

/// The sum of one value column over a group's rows. The rows are known by
/// the address and length of their list: group lists do not change or move
/// during one evaluation, so one key always means the same rows.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SumKey {
    rows_at: usize,
    rows_len: usize,
    column: usize,
}

/// A row group and a column group of PIVOTBY: the rows in both.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Intersection {
    row_group: usize,
    col_group: usize,
}

/// A group's parent and its own key at its level.
#[derive(PartialEq, Eq, Hash)]
struct GroupKey {
    parent: usize,
    key: KeyPart,
}

struct Context<'a, 'p> {
    store: &'a CellStore,
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    /// Depth of the function call; its arguments evaluate one level deeper.
    depth: usize,
    /// Work charged against [`SPILL_MAX_RECOMPUTE_CELLS`]. Reading the
    /// arguments and passing over the source rows are not charged: the matrix
    /// byte limit and [`GROUPING_MAX_PLACEMENTS`] bound them.
    work: usize,
    sums: FxHashMap<SumKey, Value>,
}

impl Context<'_, '_> {
    fn scalar(&mut self, expression: &Ast) -> Value {
        self.store
            .eval_ast(expression, self.sheet, self.pass, self.depth + 1)
    }

    fn matrix(&mut self, expression: &Ast) -> Result<EvalMatrix, FormulaError> {
        let names = self.store.name_scope(self.sheet);
        if !super::super::array::ast_produces_array(expression, self.pass.shapes(names)) {
            return Ok(EvalMatrix::new(1, 1, vec![self.scalar(expression)]));
        }
        self.store
            .eval_matrix_arg(expression, self.sheet, self.pass, self.depth + 1)
    }

    fn charge(&mut self, work: usize) -> Result<(), FormulaError> {
        self.work = self.work.checked_add(work).ok_or(FormulaError::Num)?;
        if self.work > SPILL_MAX_RECOMPUTE_CELLS {
            return Err(FormulaError::Num);
        }
        Ok(())
    }

    fn sum_rows(
        &mut self,
        values: &EvalMatrix,
        rows: &[usize],
        column: usize,
    ) -> Result<Value, FormulaError> {
        let key = SumKey {
            rows_at: rows.as_ptr() as usize,
            rows_len: rows.len(),
            column,
        };
        if let Some(sum) = self.sums.get(&key) {
            return Ok(sum.clone());
        }
        let mut total = 0.0;
        for &row in rows {
            match range_number(&values.values[row * values.columns + column]) {
                Ok(Some(number)) => total += number,
                Err(error) => {
                    let result = Value::Error(error);
                    self.sums.insert(key, result.clone());
                    return Ok(result);
                }
                Ok(None) => {}
            }
        }
        let sum = Value::number(total);
        self.sums.insert(key, sum.clone());
        Ok(sum)
    }

    fn option(
        &mut self,
        arguments: &[Ast],
        index: usize,
        default: i32,
    ) -> Result<i32, FormulaError> {
        let Some(expression) = optional_ast(arguments, index) else {
            return Ok(default);
        };
        let number = number_from_value(&self.scalar(expression))?;
        if number.fract() != 0.0 || number < f64::from(i32::MIN) || number > f64::from(i32::MAX) {
            return Err(FormulaError::Value);
        }
        Ok(number as i32)
    }
}

struct Group {
    fields: Vec<Value>,
    rows: Vec<usize>,
    parent: Option<usize>,
}

struct Axis {
    groups: Vec<Group>,
    memberships: Vec<usize>,
    order: Vec<usize>,
    grand: usize,
    width: usize,
}

/// How one axis of GROUPBY or PIVOTBY is ordered: its sort-order codes (a
/// 1-based field or value column, negative for descending), whether totals
/// come before the groups they total, and whether groups sort within their
/// parents.
struct AxisOrder<'a> {
    sort: &'a [i32],
    totals_top: bool,
    hierarchy: bool,
}

/// One aggregated cell: the source rows of its group, the rows of the group
/// a percentage is taken of, and the value column.
struct AggregateCell<'a> {
    rows: &'a [usize],
    total_rows: &'a [usize],
    column: usize,
}

impl Axis {
    fn build(
        context: &mut Context<'_, '_>,
        fields: &EvalMatrix,
        included: &[usize],
        total_depth: i32,
    ) -> Result<Self, FormulaError> {
        if total_depth.unsigned_abs() > fields.columns as u32 {
            return Err(FormulaError::Value);
        }
        let mut groups = vec![Group {
            fields: Vec::new(),
            rows: Vec::new(),
            parent: None,
        }];
        // A group is found by its parent and its own key at each level, so a
        // row costs one lookup per level whatever the width of the key.
        let mut buckets: FxHashMap<GroupKey, Vec<usize>> = FxHashMap::default();
        // Every included row belongs to the root and one group per prefix.
        let membership_width = fields.columns + 1;
        let mut memberships = vec![
            0;
            fields
                .rows
                .checked_mul(membership_width)
                .ok_or(FormulaError::Num)?
        ];
        for &row in included {
            groups[0].rows.push(row);
            let mut parent = 0;
            for width in 1..=fields.columns {
                let values = &fields.values[row * fields.columns..row * fields.columns + width];
                let value = &values[width - 1];
                let bucket = buckets
                    .entry(GroupKey {
                        parent,
                        key: key_part(value)?,
                    })
                    .or_default();
                let group = group_in_bucket(&mut groups, bucket, values, parent, context)?;
                groups[group].rows.push(row);
                memberships[row * membership_width + width] = group;
                parent = group;
            }
        }
        let depth = total_depth.unsigned_abs() as usize;
        let order = (0..groups.len())
            .filter(|&index| {
                let width = groups[index].fields.len();
                width == fields.columns
                    || (depth > 0 && width == 0)
                    || (depth > 1 && width > 0 && width < depth)
            })
            .collect();
        Ok(Self {
            groups,
            memberships,
            order,
            grand: 0,
            width: fields.columns,
        })
    }

    fn memberships(&self, row: usize) -> &[usize] {
        let width = self.width + 1;
        &self.memberships[row * width..(row + 1) * width]
    }

    fn ancestor(&self, mut group: usize, width: usize) -> usize {
        // Only the root has no parent, and it has no fields, so the walk stops there.
        while self.groups[group].fields.len() > width {
            let Some(parent) = self.groups[group].parent else {
                break;
            };
            group = parent;
        }
        group
    }

    fn sort(
        &mut self,
        context: &mut Context<'_, '_>,
        order: AxisOrder<'_>,
        aggregates: &[Vec<Value>],
    ) -> Result<(), FormulaError> {
        let count = self.order.len();
        let comparisons = count
            .checked_mul(count.max(1).ilog2() as usize)
            .and_then(|work| work.checked_mul(self.width.max(order.sort.len())))
            .and_then(|work| work.checked_mul(if order.hierarchy { self.width } else { 1 }))
            .ok_or(FormulaError::Num)?;
        context.charge(comparisons)?;
        let value_columns = order
            .sort
            .iter()
            .filter_map(|code| (code.unsigned_abs() as usize).checked_sub(self.width + 1));
        for column in value_columns {
            for aggregate in aggregates {
                compare_values(&aggregate[column], &aggregate[column])?;
            }
        }
        let positions = super::sorted_positions(self.order.len(), &mut |left, right| {
            self.compare_groups(&order, aggregates, self.order[left], self.order[right])
        });
        self.order = positions
            .into_iter()
            .map(|position| self.order[position])
            .collect();
        Ok(())
    }

    /// The order of two groups: totals before or after the groups they
    /// total, and otherwise by `order`'s sort codes, within parents when the
    /// axis is a hierarchy. Sort values were checked comparable in `sort`.
    fn compare_groups(
        &self,
        order: &AxisOrder<'_>,
        aggregates: &[Vec<Value>],
        left_index: usize,
        right_index: usize,
    ) -> Ordering {
        let left_fields = &self.groups[left_index].fields;
        let right_fields = &self.groups[right_index].fields;
        if !left_fields.is_empty() && !right_fields.is_empty() {
            if !order.hierarchy {
                return self.compare_flat(order.sort, aggregates, left_index, right_index);
            }
            if let Some(found) =
                self.compare_nested(order.sort, aggregates, left_index, right_index)
            {
                return found;
            }
        }
        if order.totals_top {
            left_fields.len().cmp(&right_fields.len())
        } else {
            right_fields.len().cmp(&left_fields.len())
        }
    }

    /// Two groups of a hierarchy, by the first field where they differ: by
    /// that field's sort direction, or by their ancestors' aggregates when
    /// the only sort code is a value column. `None` when one group is an
    /// ancestor of the other.
    fn compare_nested(
        &self,
        sort: &[i32],
        aggregates: &[Vec<Value>],
        left_index: usize,
        right_index: usize,
    ) -> Option<Ordering> {
        let left_fields = &self.groups[left_index].fields;
        let right_fields = &self.groups[right_index].fields;
        let common = left_fields.len().min(right_fields.len());
        for field in 0..common {
            let direction = sort
                .iter()
                .find(|code| code.unsigned_abs() as usize == field + 1)
                .copied()
                .unwrap_or(1);
            let order = compare_group_values(&left_fields[field], &right_fields[field]);
            if order == Ordering::Equal {
                continue;
            }
            // Compare each sibling's full aggregate, not the value of
            // whichever descendant the sort happens to visit.
            let pair = (left_index, right_index);
            if let Some(value_order) = self.ancestor_value_order(sort, aggregates, pair, field) {
                return Some(value_order);
            }
            // A blank key stays last whichever way its field sorts.
            let blank = matches!(left_fields[field], Value::Blank)
                || matches!(right_fields[field], Value::Blank);
            return Some(if direction < 0 && !blank {
                order.reverse()
            } else {
                order
            });
        }
        None
    }

    /// The order of the ancestors at `field` of the groups `left_index` and
    /// `right_index` by their aggregates, when the only sort code is a value
    /// column; `None` when it is not, or when the aggregates are equal.
    fn ancestor_value_order(
        &self,
        sort: &[i32],
        aggregates: &[Vec<Value>],
        (left_index, right_index): (usize, usize),
        field: usize,
    ) -> Option<Ordering> {
        let [code] = sort else {
            return None;
        };
        let column = (code.unsigned_abs() as usize).checked_sub(self.width + 1)?;
        let left_ancestor = self.ancestor(left_index, field + 1);
        let right_ancestor = self.ancestor(right_index, field + 1);
        // The sort values were checked for errors, so the comparison cannot fail.
        let value_order = compare_values(
            &aggregates[left_ancestor][column],
            &aggregates[right_ancestor][column],
        )
        .unwrap_or(Ordering::Equal);
        if value_order == Ordering::Equal {
            return None;
        }
        Some(if *code < 0 {
            value_order.reverse()
        } else {
            value_order
        })
    }

    /// Two groups of a flat axis, by each sort code in turn: a field or a
    /// value column, descending when the code is negative.
    fn compare_flat(
        &self,
        sort: &[i32],
        aggregates: &[Vec<Value>],
        left_index: usize,
        right_index: usize,
    ) -> Ordering {
        let left_fields = &self.groups[left_index].fields;
        let right_fields = &self.groups[right_index].fields;
        for &code in sort {
            let column = code.unsigned_abs() as usize - 1;
            let (left_value, right_value) = if column < self.width {
                (&left_fields[column], &right_fields[column])
            } else {
                (
                    &aggregates[left_index][column - self.width],
                    &aggregates[right_index][column - self.width],
                )
            };
            // The sort values were checked for errors, so the comparison cannot
            // fail. A blank key stays last whichever way its field sorts.
            let (order, blank) = if column < self.width {
                let blank =
                    matches!(left_value, Value::Blank) || matches!(right_value, Value::Blank);
                (compare_group_values(left_value, right_value), blank)
            } else {
                (
                    compare_values(left_value, right_value).unwrap_or(Ordering::Equal),
                    false,
                )
            };
            if order == Ordering::Equal {
                continue;
            }
            return if code < 0 && !blank {
                order.reverse()
            } else {
                order
            };
        }
        Ordering::Equal
    }
}

/// The group under `parent` in `bucket` whose last key is the last of
/// `values`, or a new one, whose stored key `context` is charged for.
fn group_in_bucket(
    groups: &mut Vec<Group>,
    bucket: &mut Vec<usize>,
    values: &[Value],
    parent: usize,
    context: &mut Context<'_, '_>,
) -> Result<usize, FormulaError> {
    let width = values.len();
    let value = &values[width - 1];
    let found = bucket.iter().copied().find(|&group| {
        compare_group_values(&groups[group].fields[width - 1], value) == Ordering::Equal
    });
    if let Some(group) = found {
        return Ok(group);
    }
    // A new group stores its key: work per group, not per row.
    context.charge(width)?;
    let index = groups.len();
    groups.push(Group {
        fields: values.to_vec(),
        rows: Vec::new(),
        parent: Some(parent),
    });
    bucket.push(index);
    Ok(index)
}

/// The source rows of each pair of a row group and a column group.
fn intersections_of(
    rows: &Axis,
    columns: &Axis,
    included: &[usize],
) -> FxHashMap<Intersection, Vec<usize>> {
    let mut intersections: FxHashMap<Intersection, Vec<usize>> = FxHashMap::default();
    for &row in included {
        for &row_group in rows.memberships(row) {
            for &col_group in columns.memberships(row) {
                intersections
                    .entry(Intersection {
                        row_group,
                        col_group,
                    })
                    .or_default()
                    .push(row);
            }
        }
    }
    intersections
}

fn fill_value_names(cells: &mut [Value], value_name: &impl Fn(usize) -> Value) {
    for (column, cell) in cells.iter_mut().enumerate() {
        *cell = value_name(column);
    }
}

struct Aggregator {
    /// A LAMBDA, or for a built-in function the call of it with its
    /// arguments as parameters 0 and 1 of the frame (`values`, `total`).
    function: Ast,
    arity: usize,
    label: String,
}

impl Aggregator {
    fn resolve(written: &Ast, names: NameScope<'_>) -> Result<Self, FormulaError> {
        let expression = names.bound_value(written);
        // A function name such as `SUM` binds as a defined name that nothing
        // defines.
        let written_name = if let Ast::Name(name) = expression {
            Some(name.to_ascii_uppercase())
        } else if let Ast::DefinedName(id, _) = expression {
            Some(names.spelling(*id).to_ascii_uppercase())
        } else {
            None
        };
        if let Some(label) = written_name {
            if !AGGREGATORS.contains(&label.as_str()) {
                return Err(FormulaError::Value);
            }
            let arity = if label == Function::PERCENTOF.name() {
                2
            } else {
                1
            };
            let Some(function) = lookup_func(&label) else {
                return Err(FormulaError::Value);
            };
            let arguments = ["values", "total"][..arity]
                .iter()
                .zip(0u16..)
                .map(|(name, index)| Ast::Parameter {
                    depth: 0,
                    index,
                    name: (*name).into(),
                })
                .collect();
            return Ok(Self {
                function: Ast::call(function, arguments),
                arity,
                label,
            });
        }
        if let Ast::Lambda(_) = expression {
            let arity = super::lambda::parameter_count(expression, names)?;
            if !(1..=2).contains(&arity) {
                return Err(FormulaError::Value);
            }
            return Ok(Self {
                function: expression.clone(),
                arity,
                label: "Lambda".into(),
            });
        }
        Err(FormulaError::Value)
    }

    fn aggregate(
        &self,
        context: &mut Context<'_, '_>,
        values: &EvalMatrix,
        cell: AggregateCell<'_>,
    ) -> Result<Value, FormulaError> {
        let AggregateCell {
            rows,
            total_rows,
            column,
        } = cell;
        if self.label == "SUM" {
            return context.sum_rows(values, rows, column);
        }
        if self.label == Function::PERCENTOF.name() {
            let subset = context.sum_rows(values, rows, column)?;
            let total = context.sum_rows(values, total_rows, column)?;
            return Ok(
                match (number_from_value(&subset), number_from_value(&total)) {
                    (Err(error), _) | (_, Err(error)) => Value::Error(error),
                    (_, Ok(0.0)) => Value::Error(FormulaError::DivZero),
                    (Ok(part), Ok(whole)) => Value::number(part / whole),
                },
            );
        }
        let source = |indices: &[usize]| {
            let column_values: std::rc::Rc<[Value]> = if indices.is_empty() {
                [Value::Blank].into()
            } else {
                indices
                    .iter()
                    .map(|&row| values.values[row * values.columns + column].clone())
                    .collect()
            };
            Slot::Array {
                rows: column_values.len(),
                columns: 1,
                values: column_values,
                reference: None,
            }
        };
        context.charge(rows.len() + if self.arity == 2 { total_rows.len() } else { 0 })?;
        let mut slots = vec![source(rows)];
        if self.arity == 2 {
            slots.push(source(total_rows));
        }
        let call =
            super::lambda::Context::new(context.store, context.sheet, context.pass, context.depth);
        if let Ast::Lambda(_) = &self.function {
            super::lambda::call_with_slots(call, &self.function, slots)
        } else if let Ast::Func(..) = &self.function {
            super::lambda::evaluate_with_slots(call, &self.function, slots)
        } else {
            Err(FormulaError::Value)
        }
    }
}

pub(crate) fn produces_array(function: Function, _: &[Ast], _: Shapes<'_>) -> bool {
    function != Function::PERCENTOF
}

pub(crate) const fn shape(
    _: &CellStore,
    _: Function,
    _: &[Ast],
    _: SheetHandle,
    _: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    Ok(ArrayShape::CELL)
}

pub(crate) fn bound(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    let is_pivot = function == Function::PIVOTBY;
    let required = if is_pivot { 4 } else { 3 };
    if arguments.len() < required {
        return Err(FormulaError::Value);
    }
    let mut extent = |expression: &Ast| -> FormulaResult<Extent> {
        if !super::super::array::ast_produces_array(
            expression,
            pass.shapes(store.name_scope(sheet)),
        ) {
            return Ok(Extent::CELL);
        }
        let shape = store.matrix_shape(expression, sheet, pass)?;
        let bound = store
            .dynamic_array_bound(expression, sheet, pass)
            .transpose()?
            .unwrap_or(shape.cells);
        Ok(if bound > shape.cells {
            Extent {
                rows: bound,
                columns: bound,
            }
        } else {
            Extent {
                rows: shape.rows,
                columns: shape.columns,
            }
        })
    };
    let Extent {
        rows: source_rows,
        columns: row_width,
    } = extent(&arguments[0])?;
    let value_width = extent(&arguments[required - 2])?.columns;
    let (column_groups, header_rows) = if is_pivot {
        let Extent {
            rows: source_rows,
            columns: column_width,
        } = extent(&arguments[1])?;
        (
            source_rows.saturating_mul(column_width).saturating_add(1),
            column_width.saturating_add(1),
        )
    } else {
        (1, 1)
    };
    let output_rows = source_rows
        .saturating_mul(row_width)
        .saturating_add(1)
        .saturating_add(header_rows);
    let output_cols = row_width.saturating_add(column_groups.saturating_mul(value_width));
    Ok(output_rows
        .saturating_mul(output_cols)
        .min(super::super::matrix::SPILL_MAX_CELLS))
}

pub(crate) fn evaluate_ast(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    let EvalAt { sheet, depth } = at;
    if function != Function::PERCENTOF || arguments.len() != 2 {
        return Value::Error(FormulaError::Value);
    }
    let sum = |expression: &Ast, pass: &mut EvalPass<'_>| {
        store.eval_ast(
            &Ast::call(Func::Sum, (vec![expression.clone()]).into()),
            sheet,
            pass,
            depth + 1,
        )
    };
    let subset = match number_from_value(&sum(&arguments[0], pass)) {
        Ok(number) => number,
        Err(error) => return Value::Error(error),
    };
    let total = match number_from_value(&sum(&arguments[1], pass)) {
        Ok(number) => number,
        Err(error) => return Value::Error(error),
    };
    if total == 0.0 {
        Value::Error(FormulaError::DivZero)
    } else {
        Value::number(subset / total)
    }
}

/// Refuses a grouping that would place more than [`GROUPING_MAX_PLACEMENTS`]
/// source values: each included row goes into its group at every row level
/// and the root, the same for the column levels, and every pair of the two.
fn check_placements(
    rows: usize,
    row_width: usize,
    col_width: Option<usize>,
    value_cols: usize,
) -> Result<(), FormulaError> {
    let row_levels = row_width + 1;
    let per_row = match col_width {
        Some(width) => (width + 1)
            .checked_mul(row_levels)
            .and_then(|pairs| pairs.checked_add(width + 1 + row_levels)),
        None => Some(row_levels),
    };
    per_row
        .and_then(|count| count.checked_mul(rows))
        .and_then(|placements| placements.checked_mul(value_cols))
        .filter(|placements| *placements <= GROUPING_MAX_PLACEMENTS)
        .map(|_| ())
        .ok_or(FormulaError::Num)
}

fn sort_codes(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
    index: usize,
    fields: usize,
    values: usize,
) -> Result<Vec<i32>, FormulaError> {
    let Some(expression) = optional_ast(arguments, index) else {
        return Ok((1..=fields).map(|column| column as i32).collect());
    };
    let matrix = context.matrix(expression)?;
    if matrix.rows != 1 && matrix.columns != 1 {
        return Err(FormulaError::Value);
    }
    let mut codes = Vec::with_capacity(matrix.values.len());
    for value in &matrix.values {
        let number = number_from_value(value)?;
        if number.fract() != 0.0 || number == 0.0 || number.abs() > (fields + values) as f64 {
            return Err(FormulaError::Value);
        }
        if matrix.values.len() > 1 && number.abs() > fields as f64 {
            return Err(FormulaError::Value);
        }
        codes.push(number as i32);
    }
    Ok(codes)
}

pub(crate) fn evaluate_matrix(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    let EvalAt { sheet, depth } = at;
    let is_pivot = function == Function::PIVOTBY;
    let required = if is_pivot { 4 } else { 3 };
    let maximum = if is_pivot { 11 } else { 8 };
    if arguments.len() < required || arguments.len() > maximum {
        return Err(FormulaError::Value);
    }
    let mut context = Context {
        store,
        sheet,
        pass,
        depth,
        work: 0,
        sums: FxHashMap::default(),
    };
    let row_fields = context.matrix(&arguments[0])?;
    let col_fields = if is_pivot {
        Some(context.matrix(&arguments[1])?)
    } else {
        None
    };
    let values = context.matrix(&arguments[required - 2])?;
    if row_fields.rows != values.rows
        || col_fields
            .as_ref()
            .is_some_and(|fields| fields.rows != values.rows)
    {
        return Err(FormulaError::Value);
    }
    let aggregator = Aggregator::resolve(
        &arguments[required - 1],
        context.store.name_scope(context.sheet),
    )?;
    let headers = context.option(arguments, required, -1)?;
    if !(-1..=3).contains(&headers) {
        return Err(FormulaError::Value);
    }
    let has_headers = headers == 1
        || headers == 3
        || (headers == -1
            && values.rows > 1
            && matches!(values.values[0], Value::Text(_))
            && matches!(values.values[values.columns], Value::Number(_)));
    // Excel shows headers only when `field_headers` asks for them
    // (2 or 3), and totals only the grand total by default, at any depth.
    let show_headers = headers == 2 || headers == 3;
    let relationship = if is_pivot {
        0
    } else {
        context.option(arguments, 7, 0)?
    };
    let row_total = context.option(arguments, required + 1, 1)?;
    let row_sort = sort_codes(
        &mut context,
        arguments,
        required + 2,
        row_fields.columns,
        values.columns,
    )?;
    let col_total = if is_pivot {
        context.option(arguments, 7, 1)?
    } else {
        0
    };
    let col_sort = if is_pivot {
        sort_codes(
            &mut context,
            arguments,
            8,
            col_fields.as_ref().ok_or(FormulaError::Value)?.columns,
            values.columns,
        )?
    } else {
        Vec::new()
    };
    if !(0..=1).contains(&relationship) || (relationship == 1 && row_total.unsigned_abs() > 1) {
        return Err(FormulaError::Value);
    }
    let relative = if is_pivot {
        context.option(arguments, 10, 0)?
    } else {
        2
    };
    if !(0..=4).contains(&relative) {
        return Err(FormulaError::Value);
    }
    let filter_index = if is_pivot { 9 } else { 6 };
    let filter = optional_ast(arguments, filter_index)
        .map(|expression| context.matrix(expression))
        .transpose()?;
    if filter
        .as_ref()
        .is_some_and(|matrix| matrix.rows != values.rows || matrix.columns != 1)
    {
        return Err(FormulaError::Value);
    }
    let mut included = Vec::new();
    for row in usize::from(has_headers)..values.rows {
        if filter
            .as_ref()
            .map(|matrix| bool_from_value(&matrix.values[row]))
            .transpose()?
            .unwrap_or(true)
        {
            included.push(row);
        }
    }
    if included.is_empty() {
        return Err(CalcReason::EmptyArray.error());
    }
    check_placements(
        included.len(),
        row_fields.columns,
        col_fields.as_ref().map(|fields| fields.columns),
        values.columns,
    )?;
    let mut rows = Axis::build(&mut context, &row_fields, &included, row_total)?;
    let mut column_axis = if let Some(fields) = &col_fields {
        Some(Axis::build(&mut context, fields, &included, col_total)?)
    } else {
        None
    };
    // Shown headers take a row of field names; PIVOTBY's also take a row above
    // its column items for the column field names.
    let name_row = usize::from(show_headers && column_axis.is_some());
    let header_rows =
        usize::from(show_headers) + name_row + column_axis.as_ref().map_or(0, |axis| axis.width);
    let value_columns = column_axis
        .as_ref()
        .map_or(Some(values.columns), |axis| {
            axis.order.len().checked_mul(values.columns)
        })
        .ok_or(FormulaError::Num)?;
    let output_cols = rows
        .width
        .checked_add(value_columns)
        .ok_or(FormulaError::Num)?;
    let output_rows = header_rows
        .checked_add(rows.order.len())
        .ok_or(FormulaError::Num)?;
    let cells = EvalMatrix::validate_shape(output_rows, output_cols, 1, 0)?;
    context.charge(cells)?;
    let mut row_aggregates = Vec::with_capacity(rows.groups.len());
    for group in &rows.groups {
        let mut aggregated = Vec::with_capacity(values.columns);
        for column in 0..values.columns {
            aggregated.push(aggregator.aggregate(
                &mut context,
                &values,
                AggregateCell {
                    rows: &group.rows,
                    total_rows: &included,
                    column,
                },
            )?);
        }
        row_aggregates.push(aggregated);
    }
    rows.sort(
        &mut context,
        AxisOrder {
            sort: &row_sort,
            totals_top: row_total < 0,
            hierarchy: relationship == 0,
        },
        &row_aggregates,
    )?;
    let intersections = if let Some(columns) = &mut column_axis {
        let mut col_aggregates = Vec::with_capacity(columns.groups.len());
        for group in &columns.groups {
            let mut aggregated = Vec::with_capacity(values.columns);
            for column in 0..values.columns {
                aggregated.push(aggregator.aggregate(
                    &mut context,
                    &values,
                    AggregateCell {
                        rows: &group.rows,
                        total_rows: &included,
                        column,
                    },
                )?);
            }
            col_aggregates.push(aggregated);
        }
        columns.sort(
            &mut context,
            AxisOrder {
                sort: &col_sort,
                totals_top: col_total < 0,
                hierarchy: true,
            },
            &col_aggregates,
        )?;
        intersections_of(&rows, columns, &included)
    } else {
        FxHashMap::default()
    };
    // Cells no label or value fills (the corner above the row labels, the
    // labels a total row leaves empty, and PIVOTBY's cells without rows) are
    // empty text, as Excel shows them.
    let mut output = vec![Value::text(""); cells];
    let label_row = header_rows.saturating_sub(1) * output_cols;
    let value_name = |column: usize| header_name(&values, has_headers, column, "Value");
    if show_headers {
        for column in 0..rows.width {
            output[label_row + column] = header_name(&row_fields, has_headers, column, "Row Field");
        }
        if let Some(fields) = &col_fields {
            let names: Vec<String> = (0..fields.columns)
                .map(|column| {
                    text_from_value(&header_name(fields, has_headers, column, "Column Field"))
                        .map_or_else(|_| String::new(), |text| text.to_string())
                })
                .collect();
            output[rows.width] = Value::text(names.join(", "));
        }
    }
    if let Some(columns) = &column_axis {
        for (position, &group) in columns.order.iter().enumerate() {
            let first = rows.width + position * values.columns;
            for field in 0..columns.width {
                let label = axis_label(&columns.groups[group].fields, field, col_total);
                let row = (name_row + field) * output_cols;
                output[row + first..row + first + values.columns].fill(label);
            }
            if show_headers {
                let start = label_row + first;
                fill_value_names(&mut output[start..start + values.columns], &value_name);
            }
        }
    } else if show_headers {
        let start = rows.width;
        fill_value_names(&mut output[start..start + values.columns], &value_name);
    } else {
        // No column axis and no header row: the output starts with the rows.
    }
    for (position, &row_group) in rows.order.iter().enumerate() {
        let offset = (position + header_rows) * output_cols;
        let group = &rows.groups[row_group];
        for field in 0..rows.width {
            output[offset + field] = axis_label(&group.fields, field, row_total);
        }
        if column_axis.is_none() {
            for column in 0..values.columns {
                output[offset + rows.width + column] = row_aggregates[row_group][column].clone();
            }
        }
    }
    if let Some(columns) = &column_axis {
        let cells = rows
            .order
            .iter()
            .enumerate()
            .flat_map(|(position, &row_group)| {
                let groups = columns.order.iter().enumerate();
                groups.map(move |(col_position, &col_group)| {
                    (position, row_group, col_position, col_group)
                })
            });
        for (position, row_group, col_position, col_group) in cells {
            // A row and column with no source rows in common show nothing.
            let Some(subset) = intersections.get(&Intersection {
                row_group,
                col_group,
            }) else {
                continue;
            };
            let denominator = match relative {
                0 => Intersection {
                    row_group: rows.grand,
                    col_group,
                },
                1 => Intersection {
                    row_group,
                    col_group: columns.grand,
                },
                2 => Intersection {
                    row_group: rows.grand,
                    col_group: columns.grand,
                },
                3 => Intersection {
                    row_group,
                    col_group: columns.groups[col_group].parent.unwrap_or(columns.grand),
                },
                4 => Intersection {
                    row_group: rows.groups[row_group].parent.unwrap_or(rows.grand),
                    col_group,
                },
                _ => unreachable!(),
            };
            let total_rows = intersections
                .get(&denominator)
                .map_or(&[][..], Vec::as_slice);
            let offset = (position + header_rows) * output_cols;
            for column in 0..values.columns {
                let cell = AggregateCell {
                    rows: subset,
                    total_rows,
                    column,
                };
                output[offset + rows.width + col_position * values.columns + column] =
                    aggregator.aggregate(&mut context, &values, cell)?;
            }
        }
    }
    let matrix = EvalMatrix::new(output_rows, output_cols, output);
    matrix.validate_copies(1)?;
    Ok(matrix)
}

/// The header of column `column` of `fields`: its first row when the data
/// has headers, else Excel's generated `Row Field 1`, `Value 1`.
fn header_name(fields: &EvalMatrix, has_headers: bool, column: usize, generated: &str) -> Value {
    if has_headers {
        fields.values[column].clone()
    } else {
        Value::text(format!("{generated} {}", column + 1))
    }
}

/// The label of a group at level `field` of its axis: its key, or for a
/// total, `Total` (`Grand Total` when the axis also shows subtotals) in the
/// grand total's first field and nothing in a subtotal's remaining fields,
/// as Excel labels them.
fn axis_label(fields: &[Value], field: usize, total_depth: i32) -> Value {
    match fields.get(field) {
        Some(key) => key.clone(),
        None if field == 0 && total_depth.unsigned_abs() > 1 => Value::text(GRAND_TOTAL_LABEL),
        None if field == 0 => Value::text(TOTAL_LABEL),
        None => Value::text(""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sales rows: 10 regions, 100 products (each in one region), an amount of 1, and one
    /// of 4 quarters. When `rows` is a multiple of 400, each product has the same number
    /// of rows in every quarter.
    fn sales(rows: usize, formula: &str) -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(16, rows);
        for row in 0..rows {
            let product = row % 100;
            store.set_string(sheet, row, 0, &format!("Region {}", product % 10), 0);
            store.set_string(sheet, row, 1, &format!("Product {product}"), 0);
            store.set_number(sheet, row, 2, 1.0, 0);
            store.set_string(
                sheet,
                row,
                3,
                &format!("Q{}", row.div_euclid(100) % 4 + 1),
                0,
            );
        }
        store.set_formula(sheet, 0, 5, formula, 0);
        store.recompute(sheet);
        (store, sheet)
    }

    #[test]
    fn source_rows_do_not_count_against_the_operation_cap() {
        // At about 38 operations per source row, this call would pass the operation cap
        // above about 52,600 rows.
        let (store, sheet) = sales(
            70_000,
            "=PIVOTBY(A1:B70000,D1:D70000,C1:C70000,PERCENTOF,0,2,,1,,,2)",
        );
        // As in Excel, the corner above the row labels and the empty labels of a
        // total row show nothing: not #NUM!, nor the 0 a spilled blank would show.
        assert_eq!(store.get_cell(sheet, 0, 5).string().as_deref(), Some(""));
        assert_eq!(store.get_cell(sheet, 111, 6).string().as_deref(), Some(""));
        assert_eq!(store.get_cell(sheet, 0, 7).string().as_deref(), Some("Q1"));
        assert_eq!(
            store.get_cell(sheet, 0, 11).string().as_deref(),
            Some("Total")
        );
        // Region 0, Product 0: 175 rows in each quarter.
        assert_eq!(
            store.get_cell(sheet, 1, 5).string().as_deref(),
            Some("Region 0")
        );
        assert_eq!(
            store.get_cell(sheet, 1, 6).string().as_deref(),
            Some("Product 0")
        );
        for column in 7..11 {
            assert_eq!(store.get_cell(sheet, 1, column).num(), 175.0 / 70_000.0);
        }
        assert_eq!(store.get_cell(sheet, 1, 11).num(), 700.0 / 70_000.0);
        // After the header: 100 products, 10 region subtotals, then the total,
        // `Grand Total` as Excel labels it beside subtotals.
        assert_eq!(
            store.get_cell(sheet, 111, 5).string().as_deref(),
            Some("Grand Total")
        );
        assert_eq!(store.get_cell(sheet, 111, 11).num(), 1.0);
        // At about 19 operations per source row, this call would pass the operation cap
        // above 100,000 rows.
        let (store, sheet) = sales(120_000, "=GROUPBY(A1:B120000,C1:C120000,SUM,0,2)");
        assert_eq!(store.get_cell(sheet, 0, 7).num(), 1_200.0);
        assert_eq!(store.get_cell(sheet, 110, 7).num(), 120_000.0);
    }

    #[test]
    fn oversized_groupings_are_still_refused() {
        // 600,001 rows of two columns is above the 1,000,000-cell output limit.
        let (store, sheet) = sales(1, "=GROUPBY(SEQUENCE(600000),SEQUENCE(600000),SUM)");
        assert_eq!(
            store.get_cell(sheet, 0, 5).string().as_deref(),
            Some("#NUM!")
        );
        // A full sheet of rows in the `sales` shape fits; a second value column does not.
        assert!(check_placements(1_048_575, 2, Some(1), 1).is_ok());
        assert_eq!(
            check_placements(1_048_575, 2, Some(1), 2),
            Err(FormulaError::Num)
        );
    }
}
