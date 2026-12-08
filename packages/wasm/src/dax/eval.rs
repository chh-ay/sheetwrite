//! Evaluates bound DAX: scalar expressions, aggregates and iterators, in a
//! filter context and a stack of row contexts ("Row context" in
//! Microsoft's DAX overview). Table functions and `CALCULATE` are in
//! [`super::tables`].

use std::rc::Rc;

use rustc_hash::FxHashMap;

use super::bind::{comparison, Arguments, Expr, ExprId, Function, Program};
use super::filter::{visible_rows, CellFilter, CellIdentity, Context, Filter, RowSet, ValueKey};
use super::lexer::Operator;
use super::model::{Activation, ColumnId, Model, TableIndex};
use super::parser::{BinaryOperator, UnaryOperator};
use super::scalar::{arithmetic, compare, concatenate, extreme_pair, order, same_key, truth};
use crate::convert::{f64_from_usize, usize_from_u32};
use crate::eval::analysis::lambda::{bind_slots, unbind_slots, Slot};
use crate::eval::ConditionalPlace;
use crate::formula_slots::FormulaResults;
use crate::types::{FormulaError, Value};

/// A table value: rows of a model table, or tuples of values.
#[derive(Debug)]
pub(crate) enum TableValue {
    /// Rows of a model table, ascending.
    Rows { table: TableIndex, rows: RowSet },
    /// Tuples, `columns.len()` values each, row-major. A column that came
    /// from a model column keeps it as its lineage, so the table can filter.
    Tuples {
        columns: Rc<[Option<ColumnId>]>,
        values: Vec<Value>,
    },
}

impl TableValue {
    /// The number of rows.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Rows { rows, .. } => rows.len(),
            Self::Tuples { columns, values } => {
                crate::convert::div_floor(values.len(), columns.len().max(1))
            }
        }
    }
}

/// A variable's value.
#[derive(Clone, Debug)]
pub(crate) enum Item {
    Scalar(Value),
    Table(Rc<TableValue>),
}

/// One row context.
#[derive(Debug)]
pub(crate) enum RowFrame {
    /// A row of a model table.
    Row { table: TableIndex, row: u32 },
    /// Tuple `index` of a tuple table.
    Tuple { table: Rc<TableValue>, index: usize },
}

/// Nesting deeper than this is `#VALUE!`, so evaluation stays within the stack.
const MAX_DEPTH: u32 = 512;

/// A value computed in a context that two cells can share; see
/// [`CellFilter::identity`].
#[derive(Debug, PartialEq, Eq, Hash)]
struct SharedKey {
    expression: ExprId,
    kept: u64,
    activation: Activation,
    identity: CellIdentity,
    /// The comparison filters, the only kind a shared context has.
    filters: Box<[ComparisonKey]>,
}

/// One comparison filter of a [`SharedKey`].
#[derive(Debug, PartialEq, Eq, Hash)]
struct ComparisonKey {
    column: ColumnId,
    operator: Operator,
    value: Option<ValueKey>,
}

/// Visible rows found in the current cell, for a context with no added filter.
#[derive(Debug, PartialEq, Eq, Hash)]
struct VisibleKey {
    table: TableIndex,
    kept: u64,
    activation: Activation,
}

/// The rows of a table grouped by equal values in every column, for
/// context transition from a row of that table.
#[derive(Debug)]
pub(crate) struct DuplicateRows {
    /// The group of each row.
    pub(crate) group: Vec<u32>,
    /// The rows of each group, ascending.
    pub(crate) members: Vec<Rc<[u32]>>,
}

/// The state of one evaluation pass over the cells `cell` gives: a pivot
/// update, or a calculated column.
pub(crate) struct Evaluator<'e, 'm, C: CellFilter> {
    pub(crate) model: &'e Model<'m>,
    pub(crate) program: &'e Program,
    pub(crate) cell: &'e C,
    pub(crate) frames: Vec<RowFrame>,
    pub(crate) variables: Vec<Option<Item>>,
    depth: u32,
    shared: FxHashMap<SharedKey, Value>,
    visible: FxHashMap<VisibleKey, RowSet>,
    pub(crate) duplicates: FxHashMap<TableIndex, Rc<DuplicateRows>>,
}

impl<'e, 'm, C: CellFilter> Evaluator<'e, 'm, C> {
    pub(crate) fn new(model: &'e Model<'m>, program: &'e Program, cell: &'e C) -> Self {
        Self {
            model,
            program,
            cell,
            frames: Vec::new(),
            variables: vec![None; usize_from_u32(program.variables)],
            depth: 0,
            shared: FxHashMap::default(),
            visible: FxHashMap::default(),
            duplicates: FxHashMap::default(),
        }
    }

    /// Forgets what the current cell's rows were; call when the cell changes.
    pub(crate) fn next_cell(&mut self) {
        self.visible.clear();
    }

    /// Measure `measure` in the cell's own context.
    pub(crate) fn measure(&mut self, measure: u32) -> Value {
        match self.program.measure_root(measure) {
            Ok(root) => {
                let context = Context::of_cell(self.cell);
                self.scalar(root, &context)
            }
            Err(error) => Value::Error(error.formula_error()),
        }
    }

    /// The rows of `table` visible in `context`.
    pub(crate) fn visible(
        &mut self,
        table: TableIndex,
        context: &Context,
    ) -> Result<RowSet, FormulaError> {
        if !context.filters.is_empty() {
            return visible_rows(self.model, self.cell, table, context);
        }
        let key = VisibleKey {
            table,
            kept: context.kept,
            activation: context.activation,
        };
        if let Some(rows) = self.visible.get(&key) {
            return Ok(rows.clone());
        }
        let rows = visible_rows(self.model, self.cell, table, context)?;
        self.visible.insert(key, rows.clone());
        Ok(rows)
    }

    /// Evaluates `id` as a scalar.
    pub(crate) fn scalar(&mut self, id: ExprId, context: &Context) -> Value {
        self.depth += 1;
        let value = if self.depth > MAX_DEPTH {
            Value::Error(FormulaError::Value)
        } else {
            self.scalar_inner(id, context)
        };
        self.depth -= 1;
        value
    }

    fn scalar_inner(&mut self, id: ExprId, context: &Context) -> Value {
        match self.program.expression(id) {
            Expr::Number(number) => Value::Number(number),
            Expr::Text(index) => self
                .program
                .texts
                .get(usize_from_u32(index))
                .map_or(Value::Blank, |text| Value::Text(Rc::clone(text))),
            Expr::Bool(flag) => Value::Bool(flag),
            Expr::Column(column) => self.row_value(column),
            Expr::Measure(measure) => self.measure_in(measure, context),
            Expr::Variable(slot) => {
                match self.variables.get(usize_from_u32(slot)).cloned().flatten() {
                    Some(Item::Scalar(value)) => value,
                    Some(Item::Table(table)) => single_value(&table),
                    None => Value::Error(FormulaError::Value),
                }
            }
            Expr::Unary(operator, operand) => {
                let value = self.scalar(operand, context);
                unary(operator, &value)
            }
            Expr::Binary(operator, left, right) => self.binary(operator, left, right, context),
            Expr::Call(function, arguments) => self.call(function, arguments, context),
            Expr::Worksheet { call, arguments } => {
                let ids: Vec<ExprId> = self.program.arguments(arguments).to_vec();
                self.worksheet(call, &ids, context)
            }
            Expr::Let { slot, value, body } => {
                self.with_variable(slot, value, context, |evaluator| {
                    evaluator.scalar(body, context)
                })
            }
            Expr::Table(_) | Expr::Constructor { .. } => match self.table(id, context) {
                Ok(table) => single_value(&table),
                Err(error) => Value::Error(error),
            },
        }
    }

    /// Evaluates `body` with `VAR` slot `slot` holding `value`'s result.
    pub(crate) fn with_variable<T>(
        &mut self,
        slot: u32,
        value: ExprId,
        context: &Context,
        body: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let item = if self.program.is_table(value) || self.is_table_variable(value) {
            match self.table(value, context) {
                Ok(table) => Item::Table(table),
                Err(error) => Item::Scalar(Value::Error(error)),
            }
        } else {
            Item::Scalar(self.scalar(value, context))
        };
        let index = usize_from_u32(slot);
        let saved = self
            .variables
            .get_mut(index)
            .and_then(|entry| entry.replace(item));
        let result = body(self);
        if let Some(entry) = self.variables.get_mut(index) {
            *entry = saved;
        }
        result
    }

    /// Whether `id` names a variable that holds a table.
    pub(crate) fn is_table_variable(&self, id: ExprId) -> bool {
        match self.program.expression(id) {
            Expr::Variable(slot) => matches!(
                self.variables.get(usize_from_u32(slot)),
                Some(Some(Item::Table(_)))
            ),
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Column(_)
            | Expr::Table(_)
            | Expr::Measure(_)
            | Expr::Unary(..)
            | Expr::Binary(..)
            | Expr::Call(..)
            | Expr::Let { .. }
            | Expr::Worksheet { .. }
            | Expr::Constructor { .. } => false,
        }
    }

    /// The value of `column` in the innermost row context that has it.
    fn row_value(&self, column: ColumnId) -> Value {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| match frame {
                RowFrame::Row { table, row } if *table == column.table => {
                    Some(self.model.value(column, *row))
                }
                RowFrame::Tuple { table, index } => tuple_value(table, *index, column),
                RowFrame::Row { .. } => None,
            })
            // A column outside a row context has no single value.
            .unwrap_or(Value::Error(FormulaError::Value))
    }

    /// `[Measure]`: its formula in a `CALCULATE` of the current context.
    fn measure_in(&mut self, measure: u32, context: &Context) -> Value {
        match self.program.measure_root(measure) {
            Ok(root) => self.calculate(root, &[], context),
            Err(error) => Value::Error(error.formula_error()),
        }
    }

    fn binary(
        &mut self,
        operator: BinaryOperator,
        left: ExprId,
        right: ExprId,
        context: &Context,
    ) -> Value {
        match operator {
            BinaryOperator::In => return self.contains(left, right, context),
            BinaryOperator::Operator(Operator::And | Operator::Or) => {
                return self.logic(operator, left, right, context);
            }
            BinaryOperator::Operator(_) => {}
        }
        let first = self.scalar(left, context);
        let second = self.scalar(right, context);
        match (operator, comparison(operator)) {
            (_, Some(found)) => compare(found, &first, &second),
            (BinaryOperator::Operator(Operator::Concatenate), None) => concatenate(&first, &second),
            (BinaryOperator::Operator(found), None) => arithmetic(found, &first, &second),
            (BinaryOperator::In, None) => Value::Error(FormulaError::Value),
        }
    }

    /// `&&` and `||`, which evaluate both sides, as DAX does.
    fn logic(
        &mut self,
        operator: BinaryOperator,
        left: ExprId,
        right: ExprId,
        context: &Context,
    ) -> Value {
        let first = truth(&self.scalar(left, context));
        let second = truth(&self.scalar(right, context));
        match (first, second) {
            (Ok(left_holds), Ok(right_holds)) => {
                Value::Bool(if operator == BinaryOperator::Operator(Operator::And) {
                    left_holds && right_holds
                } else {
                    left_holds || right_holds
                })
            }
            (Err(error), _) | (_, Err(error)) => Value::Error(error),
        }
    }

    /// `value IN table`: whether a row of a one-column table equals `value`.
    fn contains(&mut self, left: ExprId, right: ExprId, context: &Context) -> Value {
        let wanted = self.scalar(left, context);
        if let Value::Error(error) = wanted {
            return Value::Error(error);
        }
        let table = match self.table(right, context) {
            Ok(table) => table,
            Err(error) => return Value::Error(error),
        };
        let found = match &*table {
            TableValue::Tuples { columns, values } if columns.len() == 1 => {
                values.iter().any(|value| same_key(&wanted, value))
            }
            TableValue::Tuples { .. } | TableValue::Rows { .. } => {
                return Value::Error(FormulaError::Value)
            }
        };
        Value::Bool(found)
    }

    fn call(&mut self, function: Function, arguments: Arguments, context: &Context) -> Value {
        let ids: Vec<ExprId> = self.program.arguments(arguments).to_vec();
        match function {
            Function::Sum
            | Function::Average
            | Function::Min
            | Function::Max
            | Function::Count
            | Function::CountA
            | Function::CountBlank
            | Function::DistinctCount => self.aggregate(function, ids[0], context),
            Function::CountRows => match self.table(ids[0], context) {
                Ok(table) => count_value(table.len()),
                Err(error) => Value::Error(error),
            },
            Function::SumX
            | Function::AverageX
            | Function::MinX
            | Function::MaxX
            | Function::CountX => self.iterate(function, ids[0], ids[1], context),
            Function::Calculate => self.calculate(ids[0], &ids[1..], context),
            Function::Table(kind) => match self.table_call(kind, &ids, context) {
                Ok(table) => single_value(&table),
                Err(error) => Value::Error(error),
            },
            Function::Related => self.related(ids[0], context),
            Function::MinPair | Function::MaxPair => {
                let first = self.scalar(ids[0], context);
                let second = self.scalar(ids[1], context);
                let wanted = if function == Function::MinPair {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                };
                extreme_pair(wanted, first, second)
            }
            Function::Divide => self.divide(&ids, context),
            Function::If => self.condition(Condition::If, &ids, context),
            Function::IfError => self.condition(Condition::IfError, &ids, context),
            Function::IsBlank => self.condition(Condition::IsBlank, &ids, context),
            Function::IsError => self.condition(Condition::IsError, &ids, context),
            Function::Blank => Value::Blank,
            Function::True => Value::Bool(true),
            Function::False => Value::Bool(false),
            Function::And => self.logic(
                BinaryOperator::Operator(Operator::And),
                ids[0],
                ids[1],
                context,
            ),
            Function::Or => self.logic(
                BinaryOperator::Operator(Operator::Or),
                ids[0],
                ids[1],
                context,
            ),
            Function::Not => unary(UnaryOperator::Not, &self.scalar(ids[0], context)),
        }
    }

    /// `DIVIDE(numerator, denominator, alternate)`: the alternate, BLANK by
    /// default, when the denominator is zero or BLANK.
    fn divide(&mut self, ids: &[ExprId], context: &Context) -> Value {
        let numerator = self.scalar(ids[0], context);
        let denominator = self.scalar(ids[1], context);
        match (&numerator, &denominator) {
            (Value::Error(error), _) | (_, Value::Error(error)) => Value::Error(*error),
            (_, Value::Number(zero)) if *zero == 0.0 => self.optional(ids, 2, context),
            (_, Value::Blank) => self.optional(ids, 2, context),
            (_, Value::Number(_) | Value::Text(_) | Value::Bool(_)) => {
                arithmetic(Operator::Divide, &numerator, &denominator)
            }
        }
    }

    /// Argument `position` of a call, BLANK when it is left out.
    fn optional(&mut self, ids: &[ExprId], position: usize, context: &Context) -> Value {
        ids.get(position)
            .map_or(Value::Blank, |id| self.scalar(*id, context))
    }

    /// `IF`, `IFERROR`, `ISBLANK` and `ISERROR`.
    fn condition(&mut self, condition: Condition, ids: &[ExprId], context: &Context) -> Value {
        let first = self.scalar(ids[0], context);
        match condition {
            Condition::If => match truth(&first) {
                Ok(true) => self.optional(ids, 1, context),
                Ok(false) => self.optional(ids, 2, context),
                Err(error) => Value::Error(error),
            },
            Condition::IfError if matches!(first, Value::Error(_)) => {
                self.optional(ids, 1, context)
            }
            Condition::IfError => first,
            Condition::IsBlank => Value::Bool(first == Value::Blank),
            Condition::IsError => Value::Bool(matches!(first, Value::Error(_))),
        }
    }

    /// A worksheet function on its arguments' scalar values.
    fn worksheet(&mut self, index: u32, ids: &[ExprId], context: &Context) -> Value {
        let Some(call) = self.program.worksheet.get(usize_from_u32(index)) else {
            return Value::Error(FormulaError::Name);
        };
        let slots = ids
            .iter()
            .map(|id| Slot::Value(self.scalar(*id, context)))
            .collect();
        let store = self.model.store();
        let mut results = FormulaResults::default();
        bind_slots(&mut results, slots);
        // A worksheet function in a measure has no cell of its own: it
        // evaluates at the first sheet's top-left cell, unshifted.
        let place = ConditionalPlace {
            sheet: 0,
            target: (0, 0),
            shift: (0, 0),
        };
        let value = store.eval_conditional_ast(call, place, &mut results);
        unbind_slots(&mut results);
        value
    }

    /// `RELATED(column)`: the column's value in the row that the innermost
    /// row context reaching its table reaches.
    fn related(&self, id: ExprId, context: &Context) -> Value {
        let Expr::Column(column) = self.program.expression(id) else {
            return Value::Error(FormulaError::Value);
        };
        for frame in self.frames.iter().rev() {
            let RowFrame::Row { table, row } = frame else {
                continue;
            };
            let Some(route) = self.model.route(*table, column.table, context.activation) else {
                continue;
            };
            return match self.model.follow(&route, *row) {
                Ok(Some(target)) => self.model.value(column, target),
                Ok(None) => Value::Blank,
                Err(error) => Value::Error(error),
            };
        }
        Value::Error(FormulaError::Value)
    }

    /// `SUM`, `COUNT` and the other aggregates of one column over its
    /// table's visible rows.
    fn aggregate(&mut self, function: Function, id: ExprId, context: &Context) -> Value {
        let Expr::Column(column) = self.program.expression(id) else {
            return Value::Error(FormulaError::Value);
        };
        let rows = match self.visible(column.table, context) {
            Ok(rows) => rows,
            Err(error) => return Value::Error(error),
        };
        let Some(kind) = FoldKind::of(function) else {
            return Value::Error(FormulaError::Value);
        };
        let mut fold = Fold::new(kind);
        let sums = matches!(kind, FoldKind::Sum | FoldKind::Average);
        for row in rows.iter() {
            // A literal number goes into a sum from its payload.
            if let Some(number) = self.model.literal_number(column, row).filter(|_| sums) {
                fold.total += number;
                fold.count += 1;
                continue;
            }
            if let Err(error) = fold.add(self.model.value(column, row)) {
                return Value::Error(error);
            }
        }
        fold.finish()
    }

    /// `SUMX` and the other iterators: `expression` in the row context of
    /// each row of `table`.
    fn iterate(
        &mut self,
        function: Function,
        source: ExprId,
        expression: ExprId,
        context: &Context,
    ) -> Value {
        let table = match self.table(source, context) {
            Ok(table) => table,
            Err(error) => return Value::Error(error),
        };
        let Some(kind) = FoldKind::of(function) else {
            return Value::Error(FormulaError::Value);
        };
        let mut fold = Fold::new(kind);
        for frame in frames_of(&table) {
            self.frames.push(frame);
            let value = self.scalar(expression, context);
            self.frames.pop();
            if let Err(error) = fold.add(value) {
                return Value::Error(error);
            }
        }
        fold.finish()
    }

    /// The value of a `CALCULATE`, shared between cells when its context
    /// allows it.
    pub(crate) fn shared_value(
        &mut self,
        expression: ExprId,
        context: &Context,
        compute: impl FnOnce(&mut Self) -> Value,
    ) -> Value {
        let shareable = self.frames.is_empty()
            && self.variables.iter().all(Option::is_none)
            && context.is_shareable()
            && context.kept != self.cell.all_levels();
        if !shareable {
            return compute(self);
        }
        let key = SharedKey {
            expression,
            kept: context.kept,
            activation: context.activation,
            identity: self.cell.identity(context.kept),
            filters: context
                .filters
                .iter()
                .filter_map(|filter| match &**filter {
                    Filter::Compare {
                        column,
                        operator,
                        value,
                    } => Some(ComparisonKey {
                        column: *column,
                        operator: *operator,
                        value: ValueKey::of(value),
                    }),
                    Filter::Values { .. } | Filter::Rows { .. } => None,
                })
                .collect(),
        };
        if let Some(value) = self.shared.get(&key) {
            return value.clone();
        }
        let value = compute(self);
        self.shared.insert(key, value.clone());
        value
    }
}

fn unary(operator: UnaryOperator, value: &Value) -> Value {
    match operator {
        UnaryOperator::Plus => value.clone(),
        UnaryOperator::Negate => match value {
            Value::Blank => Value::Blank,
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => {
                arithmetic(Operator::Minus, &Value::Number(0.0), value)
            }
        },
        UnaryOperator::Not => match truth(value) {
            Ok(flag) => Value::Bool(!flag),
            Err(error) => Value::Error(error),
        },
    }
}

/// The value of `column` in tuple `index` of a tuple table that has it.
fn tuple_value(table: &TableValue, index: usize, column: ColumnId) -> Option<Value> {
    let TableValue::Tuples { columns, values } = table else {
        return None;
    };
    let position = columns
        .iter()
        .position(|lineage| *lineage == Some(column))?;
    values.get(index * columns.len() + position).cloned()
}

/// A table used where a scalar is expected: its one value, BLANK when it
/// has no rows, `#VALUE!` for more than one row or column.
pub(crate) fn single_value(table: &TableValue) -> Value {
    match table {
        TableValue::Tuples { columns, values } if columns.len() == 1 => match values.as_slice() {
            [] => Value::Blank,
            [value] => value.clone(),
            [_, _, ..] => Value::Error(FormulaError::Value),
        },
        TableValue::Rows { rows, .. } if rows.is_empty() => Value::Blank,
        TableValue::Tuples { .. } | TableValue::Rows { .. } => Value::Error(FormulaError::Value),
    }
}

/// A count as DAX returns it: BLANK for none.
pub(crate) const fn count_value(count: usize) -> Value {
    if count == 0 {
        Value::Blank
    } else {
        Value::Number(f64_from_usize(count))
    }
}

/// The scalar functions that decide between their arguments.
#[derive(Clone, Copy, Debug)]
enum Condition {
    If,
    IfError,
    IsBlank,
    IsError,
}

/// What an aggregate or iterator computes over its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FoldKind {
    Sum,
    Average,
    /// Values that are not BLANK, as `COUNT`, `COUNTA` and `COUNTX` count
    /// them in Excel's data model.
    NonBlank,
    Blank,
    Distinct,
    Min,
    Max,
}

impl FoldKind {
    /// The fold of an aggregate or iterator; `None` for other functions.
    const fn of(function: Function) -> Option<Self> {
        Some(match function {
            Function::Sum | Function::SumX => Self::Sum,
            Function::Average | Function::AverageX => Self::Average,
            Function::Count | Function::CountA | Function::CountX => Self::NonBlank,
            Function::CountBlank => Self::Blank,
            Function::DistinctCount => Self::Distinct,
            Function::Min | Function::MinX => Self::Min,
            Function::Max | Function::MaxX => Self::Max,
            Function::CountRows
            | Function::Calculate
            | Function::Table(_)
            | Function::Related
            | Function::Divide
            | Function::If
            | Function::IfError
            | Function::IsBlank
            | Function::IsError
            | Function::Blank
            | Function::True
            | Function::False
            | Function::And
            | Function::Or
            | Function::Not
            | Function::MinPair
            | Function::MaxPair => return None,
        })
    }
}

/// The running state of an aggregate or iterator.
struct Fold {
    kind: FoldKind,
    total: f64,
    count: usize,
    extreme: Option<Value>,
    distinct: rustc_hash::FxHashSet<ValueKey>,
}

impl Fold {
    fn new(kind: FoldKind) -> Self {
        Self {
            kind,
            total: 0.0,
            count: 0,
            extreme: None,
            distinct: rustc_hash::FxHashSet::default(),
        }
    }

    /// Adds one value. Sums and averages read numbers only, as in DAX;
    /// an error stops the fold.
    fn add(&mut self, value: Value) -> Result<(), FormulaError> {
        if let Value::Error(error) = value {
            return Err(error);
        }
        match self.kind {
            FoldKind::Sum | FoldKind::Average => {
                if let Value::Number(number) = value {
                    self.total += number;
                    self.count += 1;
                }
            }
            FoldKind::NonBlank => self.count += usize::from(value != Value::Blank),
            FoldKind::Blank => self.count += usize::from(value == Value::Blank),
            FoldKind::Distinct => {
                if let Some(key) = ValueKey::of(&value) {
                    self.distinct.insert(key);
                }
            }
            FoldKind::Min => self.extreme(std::cmp::Ordering::Less, value)?,
            FoldKind::Max => self.extreme(std::cmp::Ordering::Greater, value)?,
        }
        Ok(())
    }

    /// Keeps the smallest or largest value. A model column holds one type;
    /// in a worksheet column of mixed types numbers win over text, and
    /// booleans are skipped, as the worksheet functions skip them in ranges.
    fn extreme(&mut self, wanted: std::cmp::Ordering, value: Value) -> Result<(), FormulaError> {
        let replace = match (&self.extreme, &value) {
            (_, Value::Blank | Value::Bool(_)) | (Some(Value::Number(_)), Value::Text(_)) => false,
            (None, _) | (Some(Value::Text(_)), Value::Number(_)) => true,
            (Some(current), _) => order(&value, current)? == wanted,
        };
        if replace {
            self.extreme = Some(value);
        }
        Ok(())
    }

    fn finish(self) -> Value {
        match self.kind {
            FoldKind::Sum | FoldKind::Average if self.count == 0 => Value::Blank,
            FoldKind::Sum => Value::Number(self.total),
            FoldKind::Average => Value::Number(self.total / f64_from_usize(self.count)),
            FoldKind::NonBlank | FoldKind::Blank => count_value(self.count),
            FoldKind::Distinct => count_value(self.distinct.len()),
            FoldKind::Min | FoldKind::Max => self.extreme.unwrap_or(Value::Blank),
        }
    }
}

/// One row context per row of `table`, in order.
pub(crate) fn frames_of(table: &Rc<TableValue>) -> Vec<RowFrame> {
    match &**table {
        TableValue::Rows {
            table: source,
            rows,
        } => rows
            .iter()
            .map(|row| RowFrame::Row {
                table: *source,
                row,
            })
            .collect(),
        TableValue::Tuples { .. } => (0..table.len())
            .map(|index| RowFrame::Tuple {
                table: Rc::clone(table),
                index,
            })
            .collect(),
    }
}
