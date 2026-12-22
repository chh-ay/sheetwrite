//! Resolves the names of parsed DAX formulas against one pass's model into
//! a [`Program`]: tables, columns, measures and variables become indices,
//! each function call is checked against its signature, and every measure a
//! formula reaches is bound once into the same program.

use std::rc::Rc;

use super::lexer::Operator;
use super::model::{ColumnId, Model, TableIndex};
use super::parser::{parse, parse_inside, BinaryOperator, Node, NodeId, Syntax, UnaryOperator};
use super::{too_deep, DaxError};
use crate::calc::{lookup_func, Ast, Func};
use crate::convert::{u16_from_usize, u32_from_usize, usize_from_u32};

/// Index of an expression in [`Program::expressions`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ExprId(u32);

/// A run of [`Program::arguments`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Arguments {
    start: u32,
    count: u32,
}

/// The DAX functions the engine evaluates itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Function {
    Sum,
    Average,
    Min,
    Max,
    Count,
    CountA,
    CountBlank,
    DistinctCount,
    CountRows,
    SumX,
    AverageX,
    MinX,
    MaxX,
    CountX,
    Calculate,
    Table(TableFunction),
    Related,
    Divide,
    If,
    IfError,
    IsBlank,
    IsError,
    Blank,
    True,
    False,
    And,
    Or,
    Not,
    MinPair,
    MaxPair,
    /// `USERELATIONSHIP(column, column)`: a `CALCULATE` modifier that
    /// turns on the relationship between the two columns.
    UseRelationship,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableFunction {
    Filter,
    All,
    AllExcept,
    Values,
    Distinct,
    /// A time-intelligence function of a dates column.
    Dates(DatesFunction),
}

/// The time-intelligence table functions; see [`super::time`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DatesFunction {
    /// `DATESYTD`, `DATESQTD` and `DATESMTD`.
    ToDate(Period),
    SamePeriodLastYear,
    DateAdd,
    /// `PREVIOUSMONTH`, `PREVIOUSQUARTER` and `PREVIOUSYEAR`.
    Previous(Period),
    /// `NEXTMONTH`, `NEXTQUARTER` and `NEXTYEAR`.
    Next(Period),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Period {
    Month,
    Quarter,
    Year,
}

/// `TOTALYTD`, `TOTALQTD` and `TOTALMTD`, which the binder writes as
/// `CALCULATE(expression, DATESYTD(dates[, year end]), filter)`.
const TOTAL_FUNCTIONS: [(&str, Period); 3] = [
    ("TOTALYTD", Period::Year),
    ("TOTALQTD", Period::Quarter),
    ("TOTALMTD", Period::Month),
];

/// `DATEADD`'s interval keywords and the numbers its evaluation reads: the
/// days or months of one step.
const INTERVALS: [(&str, f64); 4] = [
    ("DAY", 0.0),
    ("MONTH", 1.0),
    ("QUARTER", 3.0),
    ("YEAR", 12.0),
];

struct Signature {
    name: &'static str,
    function: Function,
    minimum: usize,
    /// The most arguments; [`VARIADIC`] for no limit.
    maximum: usize,
    /// The positions that must be a column reference, from this argument
    /// on when `columns_from` is set.
    column_at: Option<usize>,
    columns_from: Option<usize>,
}

const VARIADIC: usize = usize::MAX;

const fn signature(
    name: &'static str,
    function: Function,
    minimum: usize,
    maximum: usize,
) -> Signature {
    Signature {
        name,
        function,
        minimum,
        maximum,
        column_at: None,
        columns_from: None,
    }
}

const fn of_column(name: &'static str, function: Function) -> Signature {
    Signature {
        column_at: Some(0),
        ..signature(name, function, 1, 1)
    }
}

/// The functions with their signatures, from DAX's function reference.
const SIGNATURES: [Signature; 46] = [
    of_column("SUM", Function::Sum),
    of_column("AVERAGE", Function::Average),
    of_column("MIN", Function::Min),
    of_column("MAX", Function::Max),
    of_column("COUNT", Function::Count),
    of_column("COUNTA", Function::CountA),
    of_column("COUNTBLANK", Function::CountBlank),
    of_column("DISTINCTCOUNT", Function::DistinctCount),
    signature("COUNTROWS", Function::CountRows, 1, 1),
    signature("SUMX", Function::SumX, 2, 2),
    signature("AVERAGEX", Function::AverageX, 2, 2),
    signature("MINX", Function::MinX, 2, 2),
    signature("MAXX", Function::MaxX, 2, 2),
    signature("COUNTX", Function::CountX, 2, 2),
    signature("CALCULATE", Function::Calculate, 1, VARIADIC),
    signature("FILTER", Function::Table(TableFunction::Filter), 2, 2),
    signature("ALL", Function::Table(TableFunction::All), 0, VARIADIC),
    Signature {
        columns_from: Some(1),
        ..signature(
            "ALLEXCEPT",
            Function::Table(TableFunction::AllExcept),
            2,
            VARIADIC,
        )
    },
    signature("VALUES", Function::Table(TableFunction::Values), 1, 1),
    signature("DISTINCT", Function::Table(TableFunction::Distinct), 1, 1),
    Signature {
        column_at: Some(0),
        ..signature("DATESYTD", dates(DatesFunction::ToDate(Period::Year)), 1, 2)
    },
    of_column("DATESQTD", dates(DatesFunction::ToDate(Period::Quarter))),
    of_column("DATESMTD", dates(DatesFunction::ToDate(Period::Month))),
    of_column(
        "SAMEPERIODLASTYEAR",
        dates(DatesFunction::SamePeriodLastYear),
    ),
    Signature {
        column_at: Some(0),
        ..signature("DATEADD", dates(DatesFunction::DateAdd), 3, 3)
    },
    of_column(
        "PREVIOUSMONTH",
        dates(DatesFunction::Previous(Period::Month)),
    ),
    of_column(
        "PREVIOUSQUARTER",
        dates(DatesFunction::Previous(Period::Quarter)),
    ),
    Signature {
        column_at: Some(0),
        ..signature(
            "PREVIOUSYEAR",
            dates(DatesFunction::Previous(Period::Year)),
            1,
            2,
        )
    },
    of_column("NEXTMONTH", dates(DatesFunction::Next(Period::Month))),
    of_column("NEXTQUARTER", dates(DatesFunction::Next(Period::Quarter))),
    Signature {
        column_at: Some(0),
        ..signature("NEXTYEAR", dates(DatesFunction::Next(Period::Year)), 1, 2)
    },
    of_column("RELATED", Function::Related),
    signature("DIVIDE", Function::Divide, 2, 3),
    signature("IF", Function::If, 2, 3),
    signature("IFERROR", Function::IfError, 2, 2),
    signature("ISBLANK", Function::IsBlank, 1, 1),
    signature("ISERROR", Function::IsError, 1, 1),
    signature("BLANK", Function::Blank, 0, 0),
    signature("TRUE", Function::True, 0, 0),
    signature("FALSE", Function::False, 0, 0),
    signature("AND", Function::And, 2, 2),
    signature("OR", Function::Or, 2, 2),
    signature("NOT", Function::Not, 1, 1),
    signature("MIN", Function::MinPair, 2, 2),
    signature("MAX", Function::MaxPair, 2, 2),
    Signature {
        columns_from: Some(0),
        ..signature("USERELATIONSHIP", Function::UseRelationship, 2, 2)
    },
];

/// DAX scalar functions that mean what the worksheet function of the same
/// name means, so the cell evaluator computes them.
const WORKSHEET_FUNCTIONS: [&str; 47] = [
    "ABS",
    "ACOS",
    "ASIN",
    "ATAN",
    "CONCATENATE",
    "COS",
    "DATE",
    "DATEVALUE",
    "DAY",
    "EDATE",
    "EOMONTH",
    "EXACT",
    "EXP",
    "FIND",
    "HOUR",
    "INT",
    "ISLOGICAL",
    "ISNONTEXT",
    "ISNUMBER",
    "ISTEXT",
    "LEFT",
    "LEN",
    "LN",
    "LOG",
    "LOG10",
    "LOWER",
    "MID",
    "MINUTE",
    "MOD",
    "MONTH",
    "POWER",
    "REPT",
    "RIGHT",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "SEARCH",
    "SECOND",
    "SIGN",
    "SIN",
    "SQRT",
    "SUBSTITUTE",
    "TAN",
    "TRIM",
    "TRUNC",
    "UPPER",
    "YEAR",
];

/// The function of a time-intelligence table function.
const fn dates(function: DatesFunction) -> Function {
    Function::Table(TableFunction::Dates(function))
}

/// Every function name DAX evaluates, in upper case; `MIN` and `MAX`
/// appear twice, once per signature.
fn every_function_name() -> impl Iterator<Item = &'static str> {
    SIGNATURES
        .iter()
        .map(|entry| entry.name)
        .chain(TOTAL_FUNCTIONS.iter().map(|(total, _)| *total))
        .chain(WORKSHEET_FUNCTIONS)
}

/// Whether `name` is a function DAX evaluates, in any case.
pub(crate) fn is_function_name(name: &str) -> bool {
    every_function_name().any(|known| known.eq_ignore_ascii_case(name))
}

/// Every function name DAX evaluates, once each, in upper case.
#[cfg(test)]
pub(crate) fn function_names() -> std::collections::BTreeSet<&'static str> {
    every_function_name().collect()
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Expr {
    Number(f64),
    /// Entry `n` of [`Program::texts`].
    Text(u32),
    Bool(bool),
    Column(ColumnId),
    Table(TableIndex),
    /// Measure `n`, evaluated in a `CALCULATE` of the current context.
    Measure(u32),
    Variable(u32),
    Unary(UnaryOperator, ExprId),
    Binary(BinaryOperator, ExprId, ExprId),
    Call(Function, Arguments),
    /// `VAR` slot `slot` holds `value` while `body` evaluates.
    Let {
        slot: u32,
        value: ExprId,
        body: ExprId,
    },
    /// A table constructor: `values` row-major, `columns` per row.
    Constructor {
        columns: u32,
        values: Arguments,
    },
    /// A worksheet function with the meaning DAX gives it, evaluated on the
    /// scalar values of `arguments`: entry `call` of [`Program::worksheet`].
    Worksheet {
        call: u32,
        arguments: Arguments,
    },
}

assert_size!(Expr, 16);

#[derive(Debug)]
enum MeasureState {
    Unbound,
    Binding,
    Bound(Result<ExprId, DaxError>),
}

/// One measure of the model, as the binder reads it.
#[derive(Debug)]
pub(crate) struct MeasureSource {
    pub(crate) name: Rc<str>,
    pub(crate) formula: Rc<str>,
}

/// The bound formulas of one pass.
#[derive(Debug)]
pub(crate) struct Program {
    expressions: Vec<Expr>,
    arguments: Vec<ExprId>,
    pub(crate) texts: Vec<Rc<str>>,
    /// Worksheet calls whose arguments are parameters `0..n`.
    pub(crate) worksheet: Vec<Ast>,
    pub(crate) variables: u32,
    sources: Vec<MeasureSource>,
    measures: Vec<MeasureState>,
    /// The measures being bound now, each inside the one before it.
    nesting: u32,
    /// The expressions being bound now, each inside the one before it.
    depth: u32,
}

/// Measures nested deeper than this, each referring to the next, are an
/// error, so binding stays within the stack: each level can hold a syntax
/// tree as deep as the parser allows.
const MAX_MEASURE_NESTING: u32 = 32;

impl Program {
    /// An empty program over the measures of a model.
    pub(crate) fn new(sources: Vec<MeasureSource>) -> Self {
        let measures = sources.iter().map(|_| MeasureState::Unbound).collect();
        Self {
            expressions: Vec::new(),
            arguments: Vec::new(),
            texts: Vec::new(),
            worksheet: Vec::new(),
            variables: 0,
            sources,
            measures,
            nesting: 0,
            depth: 0,
        }
    }

    /// The expression `id` names. Ids come from this program.
    pub(crate) fn expression(&self, id: ExprId) -> Expr {
        self.expressions[usize_from_u32(id.0)]
    }

    pub(crate) fn arguments(&self, arguments: Arguments) -> &[ExprId] {
        let start = usize_from_u32(arguments.start);
        &self.arguments[start..start + usize_from_u32(arguments.count)]
    }

    /// The root of measure `index`, bound on first use.
    pub(crate) fn measure_root(&self, index: u32) -> Result<ExprId, DaxError> {
        match self.measures.get(usize_from_u32(index)) {
            Some(MeasureState::Bound(root)) => *root,
            Some(MeasureState::Unbound | MeasureState::Binding) | None => Err(DaxError::Reference),
        }
    }

    /// Binds the formula of a calculated column of `table`, where `[Name]`
    /// may also name a column of that table, read in the current row.
    pub(crate) fn bind_column(
        &mut self,
        model: &Model<'_>,
        table: TableIndex,
        formula: &str,
    ) -> Result<ExprId, DaxError> {
        let syntax = parse(formula)?;
        let mut binder = Binder {
            model,
            program: self,
            syntax: &syntax,
            scopes: Vec::new(),
            row_table: Some(table),
        };
        binder.bind(syntax.root)
    }

    /// The index of the measure named `name`, ignoring case.
    pub(crate) fn measure_named(&self, name: &str) -> Option<u32> {
        self.sources
            .iter()
            .position(|source| crate::calc::same_name(&source.name, name))
            .map(u32_from_usize)
    }

    /// Binds measure `index` and every measure it reaches.
    pub(crate) fn bind_measure(
        &mut self,
        model: &Model<'_>,
        index: u32,
    ) -> Result<ExprId, DaxError> {
        let position = usize_from_u32(index);
        match self.measures.get(position) {
            Some(MeasureState::Bound(root)) => return *root,
            Some(MeasureState::Binding) => return Err(DaxError::Cycle),
            Some(MeasureState::Unbound) if self.nesting >= MAX_MEASURE_NESTING => {
                return Err(DaxError::Nesting)
            }
            Some(MeasureState::Unbound) => {}
            None => return Err(DaxError::Reference),
        }
        self.measures[position] = MeasureState::Binding;
        self.nesting += 1;
        let formula = Rc::clone(&self.sources[position].formula);
        let bound = parse_inside(&formula, self.depth).and_then(|syntax| {
            let mut binder = Binder {
                model,
                program: self,
                syntax: &syntax,
                scopes: Vec::new(),
                row_table: None,
            };
            binder.bind(syntax.root)
        });
        self.nesting -= 1;
        self.measures[position] = MeasureState::Bound(bound);
        bound
    }

    fn push(&mut self, expression: Expr) -> ExprId {
        self.expressions.push(expression);
        ExprId(u32_from_usize(self.expressions.len() - 1))
    }

    fn push_arguments(&mut self, values: &[ExprId]) -> Arguments {
        let start = u32_from_usize(self.arguments.len());
        self.arguments.extend_from_slice(values);
        Arguments {
            start,
            count: u32_from_usize(values.len()),
        }
    }

    /// Whether `id` gives a table rather than a scalar, as far as binding
    /// knows; a variable's kind shows only when it is evaluated.
    pub(crate) fn is_table(&self, id: ExprId) -> bool {
        let mut result = id;
        while let Expr::Let { body, .. } = self.expression(result) {
            result = body;
        }
        match self.expression(result) {
            Expr::Table(_) | Expr::Constructor { .. } => true,
            Expr::Call(function, _) => matches!(function, Function::Table(_)),
            Expr::Let { .. }
            | Expr::Number(_)
            | Expr::Worksheet { .. }
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Column(_)
            | Expr::Measure(_)
            | Expr::Variable(_)
            | Expr::Unary(..)
            | Expr::Binary(..) => false,
        }
    }
}

/// One `VAR` name in scope and its slot.
struct ScopeEntry {
    name: Box<str>,
    slot: u32,
}

struct Binder<'b, 'm> {
    model: &'b Model<'m>,
    program: &'b mut Program,
    syntax: &'b Syntax,
    scopes: Vec<ScopeEntry>,
    /// The table whose row a calculated column reads.
    row_table: Option<TableIndex>,
}

impl Binder<'_, '_> {
    fn bind(&mut self, id: NodeId) -> Result<ExprId, DaxError> {
        self.program.depth += 1;
        let bound = if too_deep(self.program.depth) {
            Err(DaxError::Nesting)
        } else {
            self.bind_node(id)
        };
        self.program.depth -= 1;
        bound
    }

    fn bind_node(&mut self, id: NodeId) -> Result<ExprId, DaxError> {
        let expression = match self.syntax.node(id) {
            Node::Number(number) => Expr::Number(*number),
            Node::Text(text) => {
                self.program.texts.push(text.as_ref().into());
                Expr::Text(u32_from_usize(self.program.texts.len() - 1))
            }
            Node::Name(name) => self.name(name)?,
            Node::QuotedTable(name) => {
                Expr::Table(self.model.table_by_name(name).ok_or(DaxError::Reference)?)
            }
            Node::Column { table, column } => self.column(table, column)?,
            Node::Bracketed(name) => self.bracketed(name)?,
            Node::Unary { operator, operand } => Expr::Unary(*operator, self.bind(*operand)?),
            Node::Binary { .. } => return self.operators(id),
            Node::Call { name, arguments } => self.call(name, arguments)?,
            Node::Variables { definitions, body } => return self.variables(definitions, *body),
            Node::Constructor { rows } => self.constructor(rows)?,
        };
        Ok(self.program.push(expression))
    }

    /// A chain of binary operators, bound in a loop: each operator nests all
    /// that is to its left.
    fn operators(&mut self, id: NodeId) -> Result<ExprId, DaxError> {
        let syntax = self.syntax;
        let mut chain = Vec::new();
        let mut first = id;
        while let Node::Binary {
            operator,
            left,
            right,
        } = syntax.node(first)
        {
            chain.push((*operator, *right));
            first = *left;
        }

        let mut bound = self.bind(first)?;
        for (operator, right) in chain.into_iter().rev() {
            let operand = self.bind(right)?;
            bound = self.program.push(Expr::Binary(operator, bound, operand));
        }
        Ok(bound)
    }

    /// A table constructor: its values row-major.
    fn constructor(&mut self, rows: &[Vec<NodeId>]) -> Result<Expr, DaxError> {
        let columns = rows.first().map_or(0, Vec::len);
        let mut values = Vec::with_capacity(rows.len() * columns);
        for value in rows.iter().flatten() {
            values.push(self.bind(*value)?);
        }
        Ok(Expr::Constructor {
            columns: u32_from_usize(columns),
            values: self.program.push_arguments(&values),
        })
    }

    /// A bare name: a variable in scope, a table, or `TRUE`/`FALSE`.
    fn name(&self, name: &str) -> Result<Expr, DaxError> {
        if let Some(entry) = self
            .scopes
            .iter()
            .rev()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
        {
            return Ok(Expr::Variable(entry.slot));
        }
        if let Some(table) = self.model.table_by_name(name) {
            return Ok(Expr::Table(table));
        }
        if name.eq_ignore_ascii_case("TRUE") {
            Ok(Expr::Bool(true))
        } else if name.eq_ignore_ascii_case("FALSE") {
            Ok(Expr::Bool(false))
        } else {
            Err(DaxError::Reference)
        }
    }

    /// `Table[Name]`: a column of the table, or a measure written with a
    /// table prefix.
    fn column(&mut self, table: &str, column: &str) -> Result<Expr, DaxError> {
        let index = self.model.table_by_name(table).ok_or(DaxError::Reference)?;
        if let Some(found) = self.model.column_by_name(index, column) {
            return Ok(Expr::Column(found));
        }
        self.measure(column)
    }

    /// `[Name]`: a measure, or a column of the calculated column's table.
    fn bracketed(&mut self, name: &str) -> Result<Expr, DaxError> {
        if self.program.measure_named(name).is_some() {
            return self.measure(name);
        }
        self.row_table
            .and_then(|table| self.model.column_by_name(table, name))
            .map(Expr::Column)
            .ok_or(DaxError::Reference)
    }

    fn measure(&mut self, name: &str) -> Result<Expr, DaxError> {
        let index = self
            .program
            .measure_named(name)
            .ok_or(DaxError::Reference)?;
        self.program.bind_measure(self.model, index)?;
        Ok(Expr::Measure(index))
    }

    fn variables(
        &mut self,
        definitions: &[super::parser::Definition],
        body: NodeId,
    ) -> Result<ExprId, DaxError> {
        let depth = self.scopes.len();
        let mut bound = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let value = self.bind(definition.value)?;
            let slot = self.program.variables;
            self.program.variables += 1;
            self.scopes.push(ScopeEntry {
                name: definition.name.clone(),
                slot,
            });
            bound.push((slot, value));
        }
        let mut result = self.bind(body);
        self.scopes.truncate(depth);
        for (slot, value) in bound.into_iter().rev() {
            result = result.map(|inner| {
                self.program.push(Expr::Let {
                    slot,
                    value,
                    body: inner,
                })
            });
        }
        result
    }

    fn call(&mut self, name: &str, arguments: &[NodeId]) -> Result<Expr, DaxError> {
        if let Some(&(_, period)) = TOTAL_FUNCTIONS
            .iter()
            .find(|(total, _)| total.eq_ignore_ascii_case(name))
        {
            return self.total_to_date(period, arguments);
        }
        let mut named = SIGNATURES
            .iter()
            .filter(|entry| entry.name.eq_ignore_ascii_case(name));
        let Some(first) = named.next() else {
            return self.worksheet_call(name, arguments);
        };
        let fits = |entry: &&Signature| (entry.minimum..=entry.maximum).contains(&arguments.len());
        let found = if fits(&first) {
            first
        } else {
            named.find(fits).unwrap_or(first)
        };
        if arguments.len() < found.minimum || arguments.len() > found.maximum {
            return Err(DaxError::Kind);
        }
        let mut bound = Vec::with_capacity(arguments.len());
        for (position, argument) in arguments.iter().enumerate() {
            let is_interval = position == 2 && found.function == dates(DatesFunction::DateAdd);
            let value = if is_interval {
                self.interval(*argument)?
            } else {
                self.bind(*argument)?
            };
            let must_be_column = found.column_at == Some(position)
                || found.columns_from.is_some_and(|first| position >= first);
            if must_be_column && !matches!(self.program.expression(value), Expr::Column(_)) {
                return Err(DaxError::Kind);
            }
            bound.push(value);
        }
        Ok(Expr::Call(
            found.function,
            self.program.push_arguments(&bound),
        ))
    }

    /// `TOTALYTD(expression, dates[, filter][, year end])`, `TOTALQTD` and
    /// `TOTALMTD` as `CALCULATE(expression, DATESYTD(dates[, year end])[,
    /// filter])`. A text third argument of `TOTALYTD` is its year end.
    fn total_to_date(&mut self, period: Period, arguments: &[NodeId]) -> Result<Expr, DaxError> {
        let most = if period == Period::Year { 4 } else { 3 };
        if !(2..=most).contains(&arguments.len()) {
            return Err(DaxError::Kind);
        }
        let expression = self.bind(arguments[0])?;
        let column = self.bind(arguments[1])?;
        if !matches!(self.program.expression(column), Expr::Column(_)) {
            return Err(DaxError::Kind);
        }
        let third_is_year_end = matches!(
            arguments.get(2).map(|id| self.syntax.node(*id)),
            Some(Node::Text(_))
        ) && period == Period::Year;
        let (filter_argument, year_end_argument) = if third_is_year_end {
            (None, arguments.get(2))
        } else {
            (arguments.get(2), arguments.get(3))
        };
        let mut dates_arguments = vec![column];
        if let Some(&year_end) = year_end_argument {
            dates_arguments.push(self.bind(year_end)?);
        }
        let period_dates = Expr::Call(
            dates(DatesFunction::ToDate(period)),
            self.program.push_arguments(&dates_arguments),
        );
        let mut calculate_arguments = vec![expression, self.program.push(period_dates)];
        if let Some(&filter) = filter_argument {
            calculate_arguments.push(self.bind(filter)?);
        }
        Ok(Expr::Call(
            Function::Calculate,
            self.program.push_arguments(&calculate_arguments),
        ))
    }

    /// `DATEADD`'s interval: `DAY`, `MONTH`, `QUARTER` or `YEAR`, as the
    /// number of days or months a step takes (see [`INTERVALS`]).
    fn interval(&mut self, id: NodeId) -> Result<ExprId, DaxError> {
        let Node::Name(word) = self.syntax.node(id) else {
            return Err(DaxError::Kind);
        };
        let (_, step) = INTERVALS
            .iter()
            .find(|(keyword, _)| keyword.eq_ignore_ascii_case(word))
            .ok_or(DaxError::Kind)?;
        Ok(self.program.push(Expr::Number(*step)))
    }

    /// A worksheet function DAX shares: its arguments become parameters of
    /// a cell call that [`super::eval`] binds to their values.
    fn worksheet_call(&mut self, name: &str, arguments: &[NodeId]) -> Result<Expr, DaxError> {
        let shared = WORKSHEET_FUNCTIONS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(name));
        let func: Func = lookup_func(name)
            .filter(|_| shared)
            .ok_or(DaxError::UnknownFunction)?;
        let parameters: Box<[Ast]> = (0..arguments.len())
            .map(|index| Ast::Parameter {
                depth: 0,
                index: u16_from_usize(index),
                name: format!("_dax_argument_{index}").into_boxed_str(),
            })
            .collect();
        self.program.worksheet.push(Ast::call(func, parameters));
        let call = u32_from_usize(self.program.worksheet.len() - 1);
        let mut bound = Vec::with_capacity(arguments.len());
        for argument in arguments {
            bound.push(self.bind(*argument)?);
        }
        Ok(Expr::Worksheet {
            call,
            arguments: self.program.push_arguments(&bound),
        })
    }
}

/// `operator` with its operands swapped: `value < column` is `column > value`.
pub(crate) const fn swapped(operator: Operator) -> Operator {
    match operator {
        Operator::Less => Operator::Greater,
        Operator::Greater => Operator::Less,
        Operator::LessOrEqual => Operator::GreaterOrEqual,
        Operator::GreaterOrEqual => Operator::LessOrEqual,
        same @ (Operator::Equal
        | Operator::NotEqual
        | Operator::Plus
        | Operator::Minus
        | Operator::Times
        | Operator::Divide
        | Operator::Power
        | Operator::Concatenate
        | Operator::And
        | Operator::Or) => same,
    }
}

pub(crate) const fn comparison(operator: BinaryOperator) -> Option<Operator> {
    match operator {
        BinaryOperator::Operator(
            found @ (Operator::Equal
            | Operator::NotEqual
            | Operator::Less
            | Operator::LessOrEqual
            | Operator::Greater
            | Operator::GreaterOrEqual),
        ) => Some(found),
        BinaryOperator::Operator(
            Operator::Plus
            | Operator::Minus
            | Operator::Times
            | Operator::Divide
            | Operator::Power
            | Operator::Concatenate
            | Operator::And
            | Operator::Or,
        )
        | BinaryOperator::In => None,
    }
}
