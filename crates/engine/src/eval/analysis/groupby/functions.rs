//! The functions a GROUPBY or PIVOTBY calculates its values with.
//!
//! Excel lets an array hold functions, so the argument can be `SUM`, a list
//! such as `HSTACK(SUM,MAX)`, or any formula that gives one, as
//! `CHOOSE(2,SUM,MAX)`. A [`Value`] cannot hold a function. Each function in
//! the argument's tree therefore becomes a text of its own before the tree is
//! evaluated. Array functions share a text instead of copying it, so the
//! address of an element's text tells which function it is.

use std::rc::Rc;

use super::super::super::calc_reason::CalcReason;
use super::super::super::matrix::EvalMatrix;
use super::super::lambda::{self, Slot};
use super::grouping::range_number;
use super::{AggregateCell, Context, Function};
use crate::calc::{lookup_func, min_arguments, needs_reference, Ast, Func};
use crate::store::names::NameScope;
use crate::types::{FormulaError, Value, FORMULA_RECURSION_LIMIT};

const LAMBDA_NAME: &str = "CUSTOM";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    /// One function without a label.
    Single,
    /// A column for each function, its label above.
    Across,
    /// A row for each function, its label beside.
    Down,
}

struct Listed {
    aggregator: usize,
    label: Value,
}

pub(super) struct FunctionList {
    aggregators: Vec<Aggregator>,
    listed: Vec<Listed>,
    pub(super) direction: Direction,
}

/// One value that every group gets: a function of the list and the value
/// column it reads.
pub(super) struct Calculation<'a> {
    pub(super) aggregator: &'a Aggregator,
    pub(super) label: &'a Value,
    pub(super) column: usize,
}

impl FunctionList {
    pub(super) fn resolve(
        context: &mut Context<'_, '_>,
        written: &Ast,
    ) -> Result<Self, FormulaError> {
        let mut marked = MarkedFunctions {
            names: context.store.name_scope(context.sheet),
            found: Vec::new(),
            in_lambda: false,
        };
        let mut tree = written.clone();
        marked.mark(&mut tree, FORMULA_RECURSION_LIMIT);

        if marked.found.is_empty() {
            return Err(match context.scalar(written) {
                Value::Error(error) => error,
                Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                    FormulaError::Value
                }
            });
        }

        let array = context.matrix(&tree)?;
        if let Value::Error(error) = array.values[0] {
            return Err(error);
        }

        marked.list(&array)
    }

    pub(super) const fn count(&self) -> usize {
        self.listed.len()
    }

    /// Several functions and several value columns go in pairs; one of either
    /// goes with every one of the other.
    pub(super) fn calculations(
        &self,
        value_columns: usize,
    ) -> Result<Vec<Calculation<'_>>, FormulaError> {
        let calculation = |listed: usize, column: usize| {
            let Listed { aggregator, label } = &self.listed[listed];
            Calculation {
                aggregator: &self.aggregators[*aggregator],
                label,
                column,
            }
        };

        match (self.listed.len(), value_columns) {
            (1, columns) => Ok((0..columns).map(|column| calculation(0, column)).collect()),
            (count, 1) => Ok((0..count).map(|listed| calculation(listed, 0)).collect()),
            (count, columns) if count == columns => {
                Ok((0..count).map(|pair| calculation(pair, pair)).collect())
            }
            _ => Err(FormulaError::Value),
        }
    }
}

/// A function of the argument's tree and the text that stands for it.
struct MarkedFunction {
    text: Rc<str>,
    aggregator: Aggregator,
}

struct MarkedFunctions<'a> {
    names: NameScope<'a>,
    found: Vec<MarkedFunction>,
    /// A LAMBDA written in the body of another can read that one's
    /// parameters, which are gone when the list is used, so it stays a LAMBDA.
    in_lambda: bool,
}

impl MarkedFunctions<'_> {
    /// Replaces the functions in `node` by their texts and says whether there
    /// was one. `levels_left` bounds names that refer to each other.
    fn mark(&mut self, node: &mut Ast, levels_left: usize) -> bool {
        if let Some(aggregator) = Aggregator::of(node, self.names, self.in_lambda) {
            let text: Rc<str> = aggregator.name.as_str().into();
            *node = Ast::Str(Rc::clone(&text));
            self.found.push(MarkedFunction { text, aggregator });
            return true;
        }

        let Some(levels) = levels_left.checked_sub(1) else {
            return false;
        };
        // A LET slot keeps the value of the tree without the texts.
        let bound = if let Ast::LetSlot { expression, .. } = node {
            Some((**expression).clone())
        } else if let Ast::DefinedName(id, _) = node {
            self.names.read(*id).placed_formula()
        } else {
            None
        };
        if let Some(mut expression) = bound {
            let is_marked = self.mark(&mut expression, levels);
            if is_marked {
                *node = expression;
            }
            return is_marked;
        }

        if let Ast::Lambda(_) = node {
            return false;
        }
        if let Ast::Func(Func::Analysis(id), ..) = node {
            if super::NAMES.contains(&super::super::name(*id)) {
                return false;
            }
        }

        let calls_lambda = lambda::calls_lambda(node);
        node.fold_children_mut(&mut |child| {
            if calls_lambda && matches!(self.names.bound_value(child), Ast::Lambda(_)) {
                self.mark_body(child, levels)
            } else {
                self.mark(child, levels)
            }
        })
    }

    fn mark_body(&mut self, function: &mut Ast, levels: usize) -> bool {
        if !matches!(function, Ast::Lambda(_)) {
            return false;
        }

        let outer = std::mem::replace(&mut self.in_lambda, true);
        let is_marked = function.fold_children_mut(&mut |body| self.mark(body, levels));
        self.in_lambda = outer;
        is_marked
    }

    fn function_of(&self, value: &Value) -> Option<usize> {
        let Value::Text(text) = value else {
            return None;
        };

        self.found
            .iter()
            .position(|marked| Rc::ptr_eq(&marked.text, text))
    }

    /// Reads the evaluated array: functions along one side, and their labels
    /// in the row or column next to them. Excel ignores what follows.
    fn list(self, array: &EvalMatrix) -> Result<FunctionList, FormulaError> {
        let at = |row: usize, column: usize| &array.values[row * array.columns + column];
        let is_function = |row: usize, column: usize| {
            row < array.rows
                && column < array.columns
                && self.function_of(at(row, column)).is_some()
        };
        if !is_function(0, 0) {
            return Err(FormulaError::Value);
        }

        let (direction, count) = match (is_function(0, 1), is_function(1, 0)) {
            (true, true) => return Err(FormulaError::Value),
            (true, false) => (Direction::Across, array.columns),
            (false, true) => (Direction::Down, array.rows),
            (false, false) => match (array.rows, array.columns) {
                (1, 1) => (Direction::Single, 1),
                (1, _) => (Direction::Down, 1),
                (_, 1) => (Direction::Across, 1),
                _ => return Err(FormulaError::Value),
            },
        };
        let element = |index: usize, line: usize| {
            let (row, column) = match direction {
                Direction::Single | Direction::Across => (line, index),
                Direction::Down => (index, line),
            };
            (row < array.rows && column < array.columns).then(|| at(row, column))
        };

        let functions = (0..count)
            .map(|index| element(index, 0).and_then(|value| self.function_of(value)))
            .collect::<Option<Vec<_>>>()
            .ok_or(FormulaError::Value)?;
        if functions
            .iter()
            .any(|&function| !(1..=2).contains(&self.found[function].aggregator.arity))
        {
            return Err(FormulaError::Value);
        }

        let is_lambda =
            |function: usize| matches!(self.found[function].aggregator.call, Ast::Lambda(_));
        let lambdas = functions
            .iter()
            .filter(|&&function| is_lambda(function))
            .count();
        let mut lambda_number = 0;
        let mut name = |function: usize| {
            if lambdas < 2 || !is_lambda(function) {
                return Value::text(self.found[function].aggregator.name.as_str());
            }

            lambda_number += 1;
            Value::text(format!("{LAMBDA_NAME}{lambda_number}"))
        };
        let listed = functions
            .into_iter()
            .enumerate()
            .map(|(index, aggregator)| Listed {
                aggregator,
                label: match element(index, 1) {
                    None => name(aggregator),
                    Some(value) if self.function_of(value).is_some() => {
                        Value::Error(CalcReason::Lambda.error())
                    }
                    Some(value) => value.clone(),
                },
            })
            .collect();

        Ok(FunctionList {
            aggregators: self
                .found
                .into_iter()
                .map(|marked| marked.aggregator)
                .collect(),
            listed,
            direction,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shortcut {
    None,
    Sum,
    PercentOf,
    /// It needs a reference, or gives an array for an array: never one value.
    Refused,
}

pub(super) struct Aggregator {
    /// A LAMBDA, or for a built-in function the call of it with its
    /// arguments as parameters 0 and 1 of the frame (`values`, `total`).
    call: Ast,
    /// Excel passes the total to a function that needs two arguments.
    arity: usize,
    name: String,
    shortcut: Shortcut,
}

/// The built-in function that `expression` names without calling it, and its
/// name. A name such as `SUM` binds as a defined name that nothing defines.
pub(in crate::eval::analysis) fn named_function(
    expression: &Ast,
    names: NameScope<'_>,
) -> Option<(Func, String)> {
    let name = if let Ast::Name(name) = expression {
        name.to_ascii_uppercase()
    } else if let Ast::DefinedName(id, _) = expression {
        if names.read(*id).placed_formula().is_some() {
            return None;
        }
        names.spelling(*id).to_ascii_uppercase()
    } else {
        return None;
    };

    lookup_func(&name).map(|function| (function, name))
}

impl Aggregator {
    fn of(written: &Ast, names: NameScope<'_>, in_lambda: bool) -> Option<Self> {
        let expression = names.bound_value(written);
        if let Ast::Lambda(_) = expression {
            if in_lambda {
                return None;
            }
            return Some(Self {
                call: expression.clone(),
                arity: lambda::parameter_count(expression, names).ok()?,
                name: LAMBDA_NAME.to_owned(),
                shortcut: Shortcut::None,
            });
        }

        let (function, name) = named_function(expression, names)?;
        let arity = min_arguments(function);
        let arguments = ["values", "total"]
            .iter()
            .zip(0u16..)
            .take(arity)
            .map(|(parameter, index)| Ast::Parameter {
                depth: 0,
                index,
                name: (*parameter).into(),
            })
            .collect();

        let shortcut = if function == Func::Sum {
            Shortcut::Sum
        } else if matches!(function, Func::Index | Func::ToNumber | Func::ToText)
            || needs_reference(function)
        {
            Shortcut::Refused
        } else if name == Function::PERCENTOF.name() {
            Shortcut::PercentOf
        } else {
            Shortcut::None
        };

        Some(Self {
            call: Ast::call(function, arguments),
            arity,
            name,
            shortcut,
        })
    }

    pub(super) fn aggregate(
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
        match self.shortcut {
            Shortcut::Sum => return Ok(context.sum_rows(values, rows, column)),
            Shortcut::PercentOf => {
                let part = context.sum_rows(values, rows, column);
                let whole = context.sum_rows(values, total_rows, column);
                return Ok(share(&part, &whole));
            }
            Shortcut::Refused => return Ok(Value::Error(FormulaError::Value)),
            Shortcut::None => {}
        }

        let source = |indices: &[usize]| {
            let column_values: Rc<[Value]> = if indices.is_empty() {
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
                source: None,
            }
        };
        context.charge(rows.len() + if self.arity == 2 { total_rows.len() } else { 0 })?;
        let mut slots = vec![source(rows)];
        if self.arity == 2 {
            slots.push(source(total_rows));
        }

        let call = lambda::Context::new(context.store, context.sheet, context.pass, context.depth);
        if let Ast::Lambda(_) = &self.call {
            lambda::call_with_slots(call, &self.call, slots)
        } else {
            lambda::evaluate_with_slots(call, &self.call, slots)
        }
    }
}

fn share(subset: &Value, total: &Value) -> Value {
    let number = |value: &Value| range_number(value).map(Option::unwrap_or_default);
    match (number(subset), number(total)) {
        (Err(error), _) | (_, Err(error)) => Value::Error(error),
        (_, Ok(0.0)) => Value::Error(FormulaError::DivZero),
        (Ok(part), Ok(whole)) => Value::number(part / whole),
    }
}
