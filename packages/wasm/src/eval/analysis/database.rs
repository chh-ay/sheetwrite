//! Database functions: `DSUM`, `DCOUNT`, `DGET` and their relatives. Each one
//! aggregates one field of the database records that match a criteria range.
//! The first row of the database and of the criteria range holds field names.

use crate::calc::Ast;
use crate::convert::{f64_from_usize, usize_saturating_from_f64};
use crate::store::CellStore;
use crate::types::{FormulaError, Value};

use super::super::criteria::Criterion;
use super::super::matrix::EvalMatrix;
use super::super::value::{compare_text_case_insensitive, plain_number};
use super::super::{EvalAt, EvalPass, EvalResult};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    DAVERAGE,
    DCOUNT,
    DCOUNTA,
    DGET,
    DMAX,
    DMIN,
    DPRODUCT,
    DSTDEV,
    DSTDEVP,
    DSUM,
    DVAR,
    DVARP,
}

const ARGUMENT_COUNT: usize = 3;
type CriteriaRows = Vec<Vec<(usize, Criterion)>>;

pub(crate) fn evaluate_ast(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    let EvalAt { sheet, depth } = at;
    if arguments.len() != ARGUMENT_COUNT {
        return Value::Error(FormulaError::Value);
    }
    let database = match store.eval_matrix_arg(&arguments[0], sheet, pass, depth + 1) {
        Ok(matrix) => matrix,
        Err(error) => return Value::Error(error),
    };
    let field = store.eval_ast(&arguments[1], sheet, pass, depth + 1);
    let column = if matches!(function, Function::DCOUNT | Function::DCOUNTA)
        && (matches!(arguments[1], Ast::Missing)
            || matches!(&field, Value::Blank)
            || matches!(&field, Value::Text(text) if text.is_empty()))
    {
        None
    } else {
        match field_column(&database.values[..database.cols], &field) {
            Ok(column) => Some(column),
            Err(error) => return Value::Error(error),
        }
    };
    let criteria = match store.eval_matrix_arg(&arguments[2], sheet, pass, depth + 1) {
        Ok(matrix) => matrix,
        Err(error) => return Value::Error(error),
    };
    let rows = match compile_criteria(&database, &criteria) {
        Ok(rows) => rows,
        Err(error) => return Value::Error(error),
    };
    aggregate(function, &database, column, &rows)
}

fn field_column(headers: &[Value], field: &Value) -> Result<usize, FormulaError> {
    match field {
        Value::Number(number) if number.is_finite() && number.fract() == 0.0
            && *number >= 1.0 && *number <= f64_from_usize(headers.len()) => Ok(usize_saturating_from_f64(*number) - 1),
        Value::Text(label) => headers.iter().position(|header| {
            matches!(header, Value::Text(text) if compare_text_case_insensitive(text, label).is_eq())
        }).ok_or(FormulaError::Value),
        Value::Error(error) => Err(*error),
        Value::Number(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
    }
}

fn compile_criteria(
    database: &EvalMatrix,
    criteria: &EvalMatrix,
) -> Result<CriteriaRows, FormulaError> {
    if criteria.rows < 2 {
        return Err(FormulaError::Value);
    }
    let headers = &database.values[..database.cols];
    let mut rows = Vec::with_capacity(criteria.rows - 1);
    let mut columns = vec![None; criteria.cols];
    for cells in criteria.values[criteria.cols..].chunks_exact(criteria.cols) {
        let mut conditions = Vec::new();
        for (column, value) in cells.iter().enumerate() {
            // A blank criterion matches every record. It is skipped before its header
            // is looked up, so a header that names no database field is no error.
            if matches!(value, Value::Blank)
                || matches!(value, Value::Text(text) if text.is_empty())
            {
                continue;
            }
            if let Value::Error(error) = value {
                return Err(*error);
            }
            let database_column = if let Some(database_column) = columns[column] {
                database_column
            } else {
                let database_column = field_column(headers, &criteria.values[column])?;
                columns[column] = Some(database_column);
                database_column
            };
            conditions.push((database_column, database_criterion(value)?));
        }
        rows.push(conditions);
    }
    Ok(rows)
}

fn database_criterion(value: &Value) -> Result<Criterion, FormulaError> {
    if let Value::Text(text) = value {
        let raw = text.trim();
        // Unlike COUNTIF, plain database text criteria are prefixes.
        if !raw.starts_with(['=', '<', '>'])
            && !raw.contains(['*', '?', '~'])
            && plain_number(raw).is_none()
            && !raw.eq_ignore_ascii_case("TRUE")
            && !raw.eq_ignore_ascii_case("FALSE")
        {
            return Criterion::parse(Value::text(format!("{raw}*")));
        }
    }
    Criterion::parse(value.clone())
}

fn aggregate(
    function: Function,
    database: &EvalMatrix,
    column: Option<usize>,
    criteria: &CriteriaRows,
) -> Value {
    let mut tally = DatabaseTally::new();
    for record in database.values[database.cols..].chunks_exact(database.cols) {
        if !criteria.iter().any(|conditions| {
            conditions
                .iter()
                .all(|(column, criterion)| criterion.matches(&record[*column]))
        }) {
            continue;
        }
        let Some(field) = column else {
            tally.count += 1;
            continue;
        };
        if let Err(error) = tally.add(function, &record[field]) {
            return Value::Error(error);
        }
    }
    tally.finish(function)
}

/// What a database function has gathered from the matching records so far.
struct DatabaseTally {
    /// Matching records, or values the function counts.
    count: usize,
    total: f64,
    /// The running mean and squared deviations of the variance functions.
    mean: f64,
    squared_deviations: f64,
    product: f64,
    /// The largest value for DMAX, the smallest for DMIN.
    extreme: Option<f64>,
    /// DGET's one matching value.
    single: Option<Value>,
}

impl DatabaseTally {
    const fn new() -> Self {
        Self {
            count: 0,
            total: 0.0,
            mean: 0.0,
            squared_deviations: 0.0,
            product: 1.0,
            extreme: None,
            single: None,
        }
    }

    /// Adds one matching record's field. An error value ends the function
    /// with that error, and DGET's second match with `#NUM!`.
    fn add(&mut self, function: Function, value: &Value) -> Result<(), FormulaError> {
        match function {
            Function::DGET => {
                if self.single.is_some() {
                    return Err(FormulaError::Num);
                }
                self.single = Some(value.clone());
                return Ok(());
            }
            Function::DCOUNTA => {
                self.count += usize::from(!matches!(value, Value::Blank));
                return Ok(());
            }
            Function::DCOUNT => {
                self.count += usize::from(matches!(value, Value::Number(_)));
                return Ok(());
            }
            Function::DAVERAGE
            | Function::DMAX
            | Function::DMIN
            | Function::DPRODUCT
            | Function::DSTDEV
            | Function::DSTDEVP
            | Function::DSUM
            | Function::DVAR
            | Function::DVARP => {}
        }
        if let Value::Error(error) = value {
            return Err(*error);
        }
        if let Value::Number(number) = value {
            self.add_number(function, *number);
        }
        Ok(())
    }

    /// Adds one matching number to the functions that read numbers only.
    fn add_number(&mut self, function: Function, number: f64) {
        self.count += 1;
        match function {
            Function::DSUM | Function::DAVERAGE => self.total += number,
            Function::DPRODUCT => self.product *= number,
            Function::DMAX => {
                self.extreme = Some(self.extreme.map_or(number, |previous| previous.max(number)));
            }
            Function::DMIN => {
                self.extreme = Some(self.extreme.map_or(number, |previous| previous.min(number)));
            }
            Function::DSTDEV | Function::DSTDEVP | Function::DVAR | Function::DVARP => {
                let delta = number - self.mean;
                self.mean += delta / f64_from_usize(self.count);
                self.squared_deviations += delta * (number - self.mean);
            }
            // `add` returns before it reaches here for these.
            Function::DCOUNT | Function::DCOUNTA | Function::DGET => {}
        }
    }

    /// The function's result over everything added.
    fn finish(self, function: Function) -> Value {
        let result = match function {
            Function::DGET => {
                return self
                    .single
                    .map_or(Value::Error(FormulaError::Value), |value| {
                        if matches!(value, Value::Blank) {
                            Value::number(0.0)
                        } else {
                            value
                        }
                    })
            }
            Function::DCOUNT | Function::DCOUNTA => f64_from_usize(self.count),
            Function::DSUM => self.total,
            Function::DAVERAGE if self.count != 0 => self.total / f64_from_usize(self.count),
            Function::DAVERAGE => return Value::Error(FormulaError::DivZero),
            Function::DMAX | Function::DMIN => self.extreme.unwrap_or_default(),
            Function::DPRODUCT => {
                if self.count == 0 {
                    0.0
                } else {
                    self.product
                }
            }
            Function::DSTDEV | Function::DSTDEVP | Function::DVAR | Function::DVARP => {
                let sample = matches!(function, Function::DSTDEV | Function::DVAR);
                if self.count <= usize::from(sample) {
                    return Value::Error(FormulaError::DivZero);
                }
                if !self.squared_deviations.is_finite() {
                    return Value::Error(FormulaError::Num);
                }
                let variance = self.squared_deviations.max(0.0)
                    / f64_from_usize(self.count - usize::from(sample));
                if matches!(function, Function::DSTDEV | Function::DSTDEVP) {
                    variance.sqrt()
                } else {
                    variance
                }
            }
        };
        if result.is_finite() {
            Value::number(result)
        } else {
            Value::Error(FormulaError::Num)
        }
    }
}
