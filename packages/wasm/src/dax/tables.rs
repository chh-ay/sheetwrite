//! Table expressions and `CALCULATE`: `FILTER`, `ALL`, `ALLEXCEPT`,
//! `VALUES` and `DISTINCT`, how a `CALCULATE` argument changes the filter
//! context, and context transition, after Microsoft's DAX reference for
//! each function.

use std::rc::Rc;

use rustc_hash::FxHashMap;

use super::bind::{comparison, swapped, Arguments, Expr, ExprId, Function, TableFunction};
use super::eval::{frame_at, DuplicateRows, Evaluator, Item, RowFrame, TableValue};
use super::filter::{blank_row_visible, CellFilter, Context, Filter, KeySet, RowSet, ValueKey};
use super::model::{ColumnId, TableIndex, BLANK_ROW};
use super::scalar::truth;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::{FormulaError, Value};

impl<C: CellFilter> Evaluator<'_, '_, C> {
    /// Evaluates `id` as a table.
    pub(crate) fn table(
        &mut self,
        id: ExprId,
        context: &Context,
    ) -> Result<Rc<TableValue>, FormulaError> {
        match self.program.expression(id) {
            Expr::Table(table) => Ok(Rc::new(TableValue::Rows {
                table,
                rows: self.visible(table, context)?,
            })),
            Expr::Variable(slot) => {
                match self.variables.get(usize_from_u32(slot)).cloned().flatten() {
                    Some(Item::Table(table)) => Ok(table),
                    Some(Item::Scalar(_)) | None => Err(FormulaError::Value),
                }
            }
            Expr::Let { slot, value, body } => {
                self.with_variable(slot, value, context, |evaluator| {
                    evaluator.table(body, context)
                })
            }
            Expr::Constructor { columns, values } => {
                let program = self.program;
                let scalars = program
                    .arguments(values)
                    .iter()
                    .map(|id| self.scalar(*id, context))
                    .collect();
                Ok(Rc::new(TableValue::Tuples {
                    columns: vec![None; usize_from_u32(columns)].into(),
                    values: scalars,
                }))
            }
            Expr::Call(Function::Table(kind), arguments) => {
                let program = self.program;
                self.table_call(kind, program.arguments(arguments), context)
            }
            Expr::Call(..)
            | Expr::Worksheet { .. }
            | Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Column(_)
            | Expr::Measure(_)
            | Expr::Unary(..)
            | Expr::Binary(..) => Err(FormulaError::Value),
        }
    }

    /// A call of a table function.
    pub(crate) fn table_call(
        &mut self,
        function: TableFunction,
        ids: &[ExprId],
        context: &Context,
    ) -> Result<Rc<TableValue>, FormulaError> {
        match function {
            TableFunction::Filter => self.filter_table(ids[0], ids[1], context),
            TableFunction::All | TableFunction::AllExcept => {
                let mut removed = context.clone();
                self.remove_filters(function, ids, &mut removed)?;
                self.listed(ids, &removed, BlankRow::Listed)
            }
            TableFunction::Values => self.listed(ids, context, BlankRow::Listed),
            TableFunction::Distinct => self.listed(ids, context, BlankRow::Left),
            TableFunction::Dates(dates) => self.dates_table(dates, ids, context),
        }
    }

    /// The visible rows of the table `ids` names, or the distinct tuples of
    /// the columns it names; with the table's blank row when it is visible
    /// and `blank` lists it, as `VALUES` and `ALL` do. Another table
    /// expression gives its own rows.
    fn listed(
        &mut self,
        ids: &[ExprId],
        context: &Context,
        blank: BlankRow,
    ) -> Result<Rc<TableValue>, FormulaError> {
        let Some(&first) = ids.first() else {
            return Err(FormulaError::Value);
        };
        match self.program.expression(first) {
            Expr::Table(table) => {
                let rows = self.visible(table, context)?;
                let blank_row =
                    blank == BlankRow::Listed && self.blank_row_visible(table, context)?;
                Ok(Rc::new(TableValue::Rows {
                    table,
                    rows: rows.with_blank_row(blank_row),
                }))
            }
            Expr::Column(_) => self.distinct_columns(ids, context, blank),
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Measure(_)
            | Expr::Variable(_)
            | Expr::Unary(..)
            | Expr::Binary(..)
            | Expr::Call(..)
            | Expr::Worksheet { .. }
            | Expr::Let { .. }
            | Expr::Constructor { .. } => self.table(first, context),
        }
    }

    /// Whether `table`'s blank row is visible in `context`.
    fn blank_row_visible(
        &self,
        table: TableIndex,
        context: &Context,
    ) -> Result<bool, FormulaError> {
        blank_row_visible(self.model, self.cell, table, context)
    }

    /// `FILTER(table, condition)`: the rows of `table` where `condition`,
    /// evaluated in each row's context, is true.
    fn filter_table(
        &mut self,
        table: ExprId,
        condition: ExprId,
        context: &Context,
    ) -> Result<Rc<TableValue>, FormulaError> {
        let source = self.table(table, context)?;
        let mut kept = Vec::new();
        for index in 0..source.len() {
            let frame = frame_at(&source, index);
            let row = match &frame {
                RowFrame::Row { row, .. } => *row,
                RowFrame::Tuple { index, .. } => u32_from_usize(*index),
            };
            self.frames.push(frame);
            let value = self.scalar(condition, context);
            self.frames.pop();
            if truth(&value)? {
                kept.push(row);
            }
        }
        Ok(Rc::new(match &*source {
            TableValue::Rows { table, .. } => {
                let blank_row = kept.last() == Some(&BLANK_ROW);
                if blank_row {
                    kept.pop();
                }
                TableValue::Rows {
                    table: *table,
                    rows: RowSet::listed(kept.into()).with_blank_row(blank_row),
                }
            }
            TableValue::Tuples { columns, values } => {
                let width = columns.len().max(1);
                TableValue::Tuples {
                    columns: Rc::clone(columns),
                    values: kept
                        .iter()
                        .flat_map(|&index| {
                            let start = usize_from_u32(index) * width;
                            values[start..start + width].iter().cloned()
                        })
                        .collect(),
                }
            }
        }))
    }

    /// The distinct tuples of the columns `ids` name, all of one table,
    /// over that table's visible rows, with the blank row's tuple when
    /// `blank` lists a visible blank row.
    fn distinct_columns(
        &mut self,
        ids: &[ExprId],
        context: &Context,
        blank: BlankRow,
    ) -> Result<Rc<TableValue>, FormulaError> {
        let mut columns = Vec::with_capacity(ids.len());
        for id in ids {
            let Expr::Column(column) = self.program.expression(*id) else {
                return Err(FormulaError::Value);
            };
            if columns
                .first()
                .is_some_and(|first: &ColumnId| first.table != column.table)
            {
                return Err(FormulaError::Value);
            }
            columns.push(column);
        }
        let Some(table) = columns.first().map(|column| column.table) else {
            return Err(FormulaError::Value);
        };
        let blank_row = blank == BlankRow::Listed && self.blank_row_visible(table, context)?;
        let rows = self.visible(table, context)?.with_blank_row(blank_row);
        let mut seen = KeySet::default();
        let mut values = Vec::new();
        for row in rows.iter() {
            let tuple: Vec<Value> = columns
                .iter()
                .map(|column| self.model.value(*column, row))
                .collect();
            let Some(key) = tuple
                .iter()
                .map(ValueKey::of)
                .collect::<Option<Box<[ValueKey]>>>()
            else {
                continue;
            };
            if seen.insert(key) {
                values.extend(tuple);
            }
        }
        Ok(Rc::new(TableValue::Tuples {
            columns: columns.into_iter().map(Some).collect(),
            values,
        }))
    }

    /// Applies `ALL(…)` or `ALLEXCEPT(table, column, …)` to `context`.
    /// `ALL(table)` removes the filters on every column of the table and of
    /// the tables it reaches, its expanded table.
    pub(crate) fn remove_filters(
        &self,
        function: TableFunction,
        ids: &[ExprId],
        context: &mut Context,
    ) -> Result<(), FormulaError> {
        let Some(&first) = ids.first() else {
            context.clear();
            return Ok(());
        };
        let model = self.model;
        let activation = context.activation;
        let columns = self.columns_of(ids);
        if let Expr::Table(table) = self.program.expression(first) {
            // ALLEXCEPT's columns keep their filters.
            let kept = if function == TableFunction::AllExcept {
                columns.unwrap_or_default()
            } else {
                Vec::new()
            };
            context.remove(model, self.cell, |column: ColumnId| {
                !kept.contains(&column) && model.route(table, column.table, activation).is_some()
            });
            return Ok(());
        }
        match (function, columns) {
            (TableFunction::All, Some(listed)) => {
                context.remove(model, self.cell, |column| listed.contains(&column));
                Ok(())
            }
            (
                TableFunction::All
                | TableFunction::AllExcept
                | TableFunction::Filter
                | TableFunction::Values
                | TableFunction::Distinct
                | TableFunction::Dates(_),
                _,
            ) => Err(FormulaError::Value),
        }
    }

    /// The columns `ids` name after the first argument, for `ALLEXCEPT`, or
    /// all of them when the first is a column; `None` when one is not a
    /// column.
    fn columns_of(&self, ids: &[ExprId]) -> Option<Vec<ColumnId>> {
        let skip = usize::from(matches!(
            ids.first().map(|id| self.program.expression(*id)),
            Some(Expr::Table(_))
        ));
        ids[skip..]
            .iter()
            .map(|id| {
                if let Expr::Column(column) = self.program.expression(*id) {
                    Some(column)
                } else {
                    None
                }
            })
            .collect()
    }

    /// `CALCULATE(expression, filter, …)`: `expression` in the context
    /// that the filters make from `context`. The filters are evaluated in
    /// `context`; then every row context becomes a filter (context
    /// transition), `USERELATIONSHIP` turns its relationships on, `ALL` and
    /// `ALLEXCEPT` remove filters, and each other filter replaces the
    /// filters on its columns.
    pub(crate) fn calculate(
        &mut self,
        expression: ExprId,
        filters: &[ExprId],
        context: &Context,
    ) -> Value {
        let mut added = Vec::with_capacity(filters.len());
        for filter in filters {
            match self.filter_argument(*filter, context) {
                Ok(argument) => added.push(argument),
                Err(error) => return Value::Error(error),
            }
        }
        let mut inner = context.clone();
        if let Err(error) = self.transition(&mut inner) {
            return Value::Error(error);
        }
        for argument in &added {
            if let FilterArgument::Activate(relationship) = argument {
                inner.activation = self.model.activate(inner.activation, *relationship);
            }
        }
        let program = self.program;
        let removed = added.iter().try_for_each(|argument| match argument {
            FilterArgument::Remove(function, arguments) => {
                self.remove_filters(*function, program.arguments(*arguments), &mut inner)
            }
            FilterArgument::Add(_) | FilterArgument::Dates(_) | FilterArgument::Activate(_) => {
                Ok(())
            }
        });
        if let Err(error) = removed {
            return Value::Error(error);
        }
        for argument in added {
            match argument {
                FilterArgument::Add(filter) => inner.replace(self.model, self.cell, filter),
                FilterArgument::Dates(filter) => {
                    // Dates replace every filter on their date table, as in
                    // Excel's model: a month name filter does not cut a year
                    // to date down to that month.
                    let table = filter.table();
                    inner.remove(self.model, self.cell, |column| column.table == table);
                    inner.replace(self.model, self.cell, filter);
                }
                FilterArgument::Remove(..) | FilterArgument::Activate(_) => {}
            }
        }
        let frames = std::mem::take(&mut self.frames);
        let value = self.shared_value(expression, &inner, |evaluator| {
            evaluator.scalar(expression, &inner)
        });
        self.frames = frames;
        value
    }

    /// One `CALCULATE` filter argument, evaluated in `context`.
    fn filter_argument(
        &mut self,
        id: ExprId,
        context: &Context,
    ) -> Result<FilterArgument, FormulaError> {
        let expression = self.program.expression(id);
        if let Expr::Call(Function::UseRelationship, arguments) = expression {
            return self.used_relationship(self.program.arguments(arguments));
        }
        if let Expr::Call(
            Function::Table(function @ (TableFunction::All | TableFunction::AllExcept)),
            arguments,
        ) = expression
        {
            return Ok(FilterArgument::Remove(function, arguments));
        }
        if let Expr::Binary(operator, ..) = expression {
            if comparison(operator).is_some() {
                return self.comparison_filter(id, context);
            }
        }
        if let Expr::Call(Function::Table(TableFunction::Dates(_)), _) = expression {
            let table = self.table(id, context)?;
            return table_filter(&table).map(FilterArgument::Dates);
        }
        if self.program.is_table(id) || self.is_table_variable(id) {
            let table = self.table(id, context)?;
            return table_filter(&table).map(FilterArgument::Add);
        }
        self.boolean_filter(id, context)
    }

    /// The relationship `USERELATIONSHIP(first, second)` names: one that
    /// joins the two columns, in either order. Naming no relationship is
    /// an error.
    fn used_relationship(&self, ids: &[ExprId]) -> Result<FilterArgument, FormulaError> {
        let columns = self.columns_of(ids).ok_or(FormulaError::Value)?;
        let [first, second] = columns[..] else {
            return Err(FormulaError::Value);
        };
        self.model
            .relationship_between(first, second)
            .map(FilterArgument::Activate)
            .ok_or(FormulaError::Value)
    }

    /// `Table[Column] op value`, with the value evaluated once in
    /// `context`; a comparison of columns is a general boolean filter.
    fn comparison_filter(
        &mut self,
        id: ExprId,
        context: &Context,
    ) -> Result<FilterArgument, FormulaError> {
        let Expr::Binary(operator, left, right) = self.program.expression(id) else {
            return Err(FormulaError::Value);
        };
        let Some(found) = comparison(operator) else {
            return Err(FormulaError::Value);
        };
        let (column, operand, compared) = match (
            self.program.expression(left),
            self.program.expression(right),
        ) {
            (Expr::Column(column), _) if !self.reads_column(right) => (column, right, found),
            (_, Expr::Column(column)) if !self.reads_column(left) => (column, left, swapped(found)),
            _ => return self.boolean_filter(id, context),
        };
        let value = self.scalar(operand, context);
        if let Value::Error(error) = value {
            return Err(error);
        }
        Ok(FilterArgument::Add(Filter::Compare {
            column,
            operator: compared,
            value,
        }))
    }

    /// A boolean filter over one column: the values of that column for
    /// which it is true, as `FILTER(ALL(column), condition)`. Excel's data
    /// model refuses a boolean filter over more than one column.
    fn boolean_filter(
        &mut self,
        id: ExprId,
        context: &Context,
    ) -> Result<FilterArgument, FormulaError> {
        let mut columns = Vec::new();
        self.collect_columns(id, &mut columns);
        let [target] = columns[..] else {
            return Err(FormulaError::Value);
        };
        let mut all = context.clone();
        all.remove(self.model, self.cell, |column| column == target);
        // ALL(column) lists the blank row's BLANK too.
        let blank_row = self.blank_row_visible(target.table, &all)?;
        let rows = self.visible(target.table, &all)?.with_blank_row(blank_row);
        let mut keys = KeySet::default();
        for row in rows.iter() {
            self.frames.push(RowFrame::Row {
                table: target.table,
                row,
            });
            let value = self.scalar(id, context);
            self.frames.pop();
            if !truth(&value)? {
                continue;
            }
            if let Some(key) = ValueKey::of(&self.model.value(target, row)) {
                keys.insert(Box::new([key]));
            }
        }
        Ok(FilterArgument::Add(Filter::Values {
            columns: Rc::new([target]),
            keys: Rc::new(keys),
        }))
    }

    /// Whether `id` reads a column, outside a nested table function.
    fn reads_column(&self, id: ExprId) -> bool {
        let mut columns = Vec::new();
        self.collect_columns(id, &mut columns);
        !columns.is_empty()
    }

    /// The distinct columns `id` reads in its own row context.
    fn collect_columns(&self, id: ExprId, columns: &mut Vec<ColumnId>) {
        match self.program.expression(id) {
            Expr::Column(column) => {
                if !columns.contains(&column) {
                    columns.push(column);
                }
            }
            Expr::Unary(_, operand) => self.collect_columns(operand, columns),
            Expr::Binary(_, left, right) => {
                self.collect_columns(left, columns);
                self.collect_columns(right, columns);
            }
            Expr::Call(function, arguments) if !is_iterating(function) => {
                for argument in self.program.arguments(arguments) {
                    self.collect_columns(*argument, columns);
                }
            }
            Expr::Worksheet { arguments, .. } => {
                for argument in self.program.arguments(arguments) {
                    self.collect_columns(*argument, columns);
                }
            }
            Expr::Let { value, body, .. } => {
                self.collect_columns(value, columns);
                self.collect_columns(body, columns);
            }
            Expr::Call(..)
            | Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Table(_)
            | Expr::Measure(_)
            | Expr::Variable(_)
            | Expr::Constructor { .. } => {}
        }
    }

    /// Context transition: each row context becomes a filter on its row's
    /// values in every column.
    pub(crate) fn transition(&mut self, context: &mut Context) -> Result<(), FormulaError> {
        let frames = std::mem::take(&mut self.frames);
        let mut result = Ok(());
        for frame in &frames {
            match frame {
                RowFrame::Row { table, row } => match self.duplicates_of(*table, *row) {
                    Ok(rows) => context.replace(
                        self.model,
                        self.cell,
                        Filter::Rows {
                            table: *table,
                            rows,
                        },
                    ),
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                },
                RowFrame::Tuple { table, index } => {
                    context.replace_all(self.model, self.cell, tuple_filters(table, *index));
                }
            }
        }
        self.frames = frames;
        result
    }

    /// The rows of `table` equal to `row` in every column, `row` included;
    /// the blank row alone for the blank row.
    fn duplicates_of(&mut self, table: TableIndex, row: u32) -> Result<RowSet, FormulaError> {
        if row == BLANK_ROW {
            return Ok(RowSet::listed(Rc::from([])).with_blank_row(true));
        }
        let groups = if let Some(known) = self.duplicates.get(&table) {
            Rc::clone(known)
        } else {
            let built = Rc::new(self.duplicate_rows(table));
            self.duplicates.insert(table, Rc::clone(&built));
            built
        };
        let group = groups
            .group
            .get(usize_from_u32(row))
            .ok_or(FormulaError::Ref)?;
        Ok(RowSet::listed(Rc::clone(
            &groups.members[usize_from_u32(*group)],
        )))
    }

    fn duplicate_rows(&self, table: TableIndex) -> DuplicateRows {
        let count = self.model.table(table).rows;
        let columns: Vec<ColumnId> = self.model.columns_of(table).collect();
        let mut index: FxHashMap<RowKey, u32> = FxHashMap::default();
        let mut group = Vec::with_capacity(usize_from_u32(count));
        let mut members: Vec<Vec<u32>> = Vec::new();
        for row in 0..count {
            let key = RowKey {
                values: columns
                    .iter()
                    .map(|column| ValueKey::of(&self.model.value(*column, row)))
                    .collect(),
            };
            let next = u32_from_usize(members.len());
            let found = *index.entry(key).or_insert(next);
            if found == next {
                members.push(Vec::new());
            }
            members[usize_from_u32(found)].push(row);
            group.push(found);
        }
        DuplicateRows {
            group,
            members: members.into_iter().map(Rc::from).collect(),
        }
    }
}

/// One row's values as a key, `None` for an error value.
#[derive(Debug, PartialEq, Eq, Hash)]
struct RowKey {
    values: Vec<Option<ValueKey>>,
}

/// One evaluated `CALCULATE` filter argument.
enum FilterArgument {
    /// `ALL` or `ALLEXCEPT` with its arguments, applied after context transition.
    Remove(TableFunction, Arguments),
    /// `USERELATIONSHIP`'s relationship, turned on before `ALL` applies.
    Activate(usize),
    Add(Filter),
    /// The dates of a time-intelligence function, which replace every filter
    /// on their table.
    Dates(Filter),
}

/// Whether `VALUES`, `ALL` or `DISTINCT` lists a table's blank row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlankRow {
    Listed,
    Left,
}

/// Whether a function evaluates an argument in new row contexts, or reads
/// a column argument as a column, so the columns inside it are not read
/// in the caller's row context.
const fn is_iterating(function: Function) -> bool {
    matches!(
        function,
        Function::SumX
            | Function::AverageX
            | Function::MinX
            | Function::MaxX
            | Function::CountX
            | Function::Calculate
            | Function::UseRelationship
            | Function::Sum
            | Function::Average
            | Function::Min
            | Function::Max
            | Function::Count
            | Function::CountA
            | Function::CountBlank
            | Function::DistinctCount
            | Function::CountRows
            | Function::Table(_)
    )
}

/// A table used as a `CALCULATE` filter: model rows filter their table, and
/// tuples with lineage filter their columns.
fn table_filter(source: &TableValue) -> Result<Filter, FormulaError> {
    match source {
        TableValue::Rows { table, rows } => Ok(Filter::Rows {
            table: *table,
            rows: rows.clone(),
        }),
        TableValue::Tuples { columns, values } => {
            let lineage: Vec<ColumnId> = columns
                .iter()
                .copied()
                .collect::<Option<_>>()
                .ok_or(FormulaError::Value)?;
            let width = columns.len().max(1);
            let mut keys = KeySet::default();
            for tuple in values.chunks(width) {
                if let Some(key) = tuple
                    .iter()
                    .map(ValueKey::of)
                    .collect::<Option<Box<[ValueKey]>>>()
                {
                    keys.insert(key);
                }
            }
            Ok(Filter::Values {
                columns: lineage.into(),
                keys: Rc::new(keys),
            })
        }
    }
}

/// The filters context transition makes from tuple `index` of `table`:
/// one per table among its columns' lineage, on that tuple's values.
fn tuple_filters(table: &TableValue, index: usize) -> Vec<Filter> {
    let TableValue::Tuples { columns, values } = table else {
        return Vec::new();
    };
    let tuple = &values[index * columns.len()..(index + 1) * columns.len()];
    let mut filters = Vec::new();
    let mut tables: Vec<TableIndex> = columns
        .iter()
        .flatten()
        .map(|column| column.table)
        .collect();
    tables.dedup();
    for table in tables {
        let mut lineage = Vec::new();
        let mut tuple_keys = Vec::new();
        for (column, value) in columns.iter().zip(tuple) {
            if let Some(found) = column.filter(|candidate| candidate.table == table) {
                lineage.push(found);
                tuple_keys.push(ValueKey::of(value));
            }
        }
        let Some(key) = tuple_keys.into_iter().collect::<Option<Box<[ValueKey]>>>() else {
            continue;
        };
        let mut keys = KeySet::default();
        keys.insert(key);
        filters.push(Filter::Values {
            columns: lineage.into(),
            keys: Rc::new(keys),
        });
    }
    filters
}
