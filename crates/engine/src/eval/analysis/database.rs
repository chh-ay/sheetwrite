//! Database functions: `DSUM`, `DCOUNT`, `DGET` and their relatives. Each one
//! aggregates one field of the database records that match a criteria range.
//! The first row of the database and of the criteria range holds field names.

use crate::calc::{Ast, RangeFlags, RefFlags, SheetRef};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{cell_key, CellRange, FormulaError, Value};

use super::super::almost_whole::almost_whole;
use super::super::criteria::{typed_operand, Criterion};
use super::super::lift::ValueArgs;
use super::super::matrix::{range_from_ast, EvalMatrix};
use super::super::place::FormulaOriginGuard;
use super::super::{EvalAt, EvalPass, EvalResult};
use sheetwrite_base::compare_texts;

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

pub(super) const VALUE_ARGS: ValueArgs = ValueArgs::at(&[1]).refusing_ranges();

const ARGUMENT_COUNT: usize = 3;
type CriteriaRows<'a> = Vec<Vec<Condition<'a>>>;

/// One condition of a criteria row. A criterion under a blank header or one
/// that names no field is a test of each record: a formula
/// ([`RecordFrame`]), or a constant. A number other than 0 or TRUE passes;
/// text, an error or anything else does not (verified in Excel 16.0.20625).
enum Condition<'a> {
    /// The value in a database column meets a criterion.
    Field(usize, Criterion),
    /// A constant test, which every record passes or none does.
    Constant(bool),
    /// A formula test.
    Formula {
        ast: &'a Ast,
        /// The criteria cell that holds the formula.
        at: CellRange,
    },
}

/// Whether a record test's value passes.
const fn passes(value: &Value) -> bool {
    match value {
        Value::Number(number) => *number != 0.0,
        Value::Bool(passed) => *passed,
        Value::Text(_) | Value::Blank | Value::Error(_) => false,
    }
}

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
    // A single value has no records below its field name.
    if database.rows < 2 {
        return Value::Error(FormulaError::Value);
    }
    // A field number drops its fraction, and TRUE is the first column.
    let field = match store.eval_ast(&arguments[1], sheet, pass, depth + 1) {
        Value::Number(number) => Value::Number(almost_whole(number)),
        Value::Bool(flag) => Value::Number(f64::from(u8::from(flag))),
        field @ (Value::Text(_) | Value::Blank | Value::Error(_)) => field,
    };
    let column = if matches!(function, Function::DCOUNT | Function::DCOUNTA)
        && (matches!(arguments[1], Ast::Missing)
            || matches!(&field, Value::Blank)
            || matches!(&field, Value::Text(text) if text.is_empty()))
    {
        None
    } else {
        match field_column(&database.values[..database.columns], &field) {
            Ok(column) => Some(column),
            Err(error) => return Value::Error(error),
        }
    };
    let criteria = match store.eval_matrix_arg(&arguments[2], sheet, pass, depth + 1) {
        Ok(matrix) => matrix,
        Err(error) => return Value::Error(error),
    };
    // Array or union criteria are #VALUE! (verified in Excel 16.0.20625).
    if matches!(
        &arguments[2],
        Ast::Array(_) | Ast::Func(crate::calc::Func::Union, ..)
    ) {
        return Value::Error(FormulaError::Value);
    }
    let cells = CriteriaCells {
        store,
        range: range_from_ast(&arguments[2], store.name_scope(sheet)),
    };
    let rows = match compile_criteria(&database, &criteria, &cells) {
        Ok(rows) => rows,
        Err(error) => return Value::Error(error),
    };
    let mut records = Records {
        store,
        pass,
        depth,
        database: range_from_ast(&arguments[0], store.name_scope(sheet)),
    };
    records.aggregate(function, &database, column, &rows)
}

/// Where a formula criterion reads for one record, as Excel places it
/// (verified in Excel 16.0.20625). References on the criteria's sheet or
/// the database's read the database's sheet, their relative rows moved down
/// from the first record to this one: `=B2>6` over a database whose first
/// record is row 2 tests B3 for the second record. A moved cell outside the
/// records, as the header row is, is `#REF!`; references to other sheets
/// stay as written.
#[derive(Clone, Copy)]
struct RecordFrame {
    criteria_sheet: SheetHandle,
    database: CellRange,
    /// The record's index from the first record.
    index: u32,
}

impl RecordFrame {
    /// Places every reference of `node` and its children; whether any moved.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is placed through its children"
    )]
    fn place(self, node: &mut Ast) -> bool {
        let placed = match node {
            Ast::Cell(row, column, flags) => self.cell(*row, *column, *flags),
            Ast::AbsCell(sheet, row, column, flags) if self.reads(sheet.handle) => {
                self.cell(*row, *column, *flags)
            }
            Ast::Range(row_start, col_start, row_end, col_end, flags) => {
                Some(self.range((*row_start, *col_start), (*row_end, *col_end), *flags))
            }
            Ast::AbsRange(sheet, row_start, col_start, row_end, col_end, flags)
                if self.reads(sheet.handle) =>
            {
                Some(self.range((*row_start, *col_start), (*row_end, *col_end), *flags))
            }
            _ => None,
        };
        match placed {
            Some(reference) => {
                *node = reference;
                true
            }
            None => node.fold_children_mut(&mut |child| self.place(child)),
        }
    }

    fn reads(self, sheet: SheetHandle) -> bool {
        sheet == self.criteria_sheet || sheet == self.database.sheet
    }

    const fn row(self, row: u32, flags: RefFlags) -> u32 {
        if flags.row_abs() {
            row
        } else {
            row.saturating_add(self.index)
        }
    }

    fn cell(self, row: u32, column: u32, flags: RefFlags) -> Option<Ast> {
        let database = self.database;
        let placed_row = self.row(row, flags);
        let outside = (!flags.row_abs()
            && !(database.row_start + 1..=database.row_end).contains(&placed_row))
            || (!flags.col_abs() && !(database.col_start..=database.col_end).contains(&column));
        Some(if outside {
            Ast::Error(FormulaError::Ref)
        } else {
            Ast::AbsCell(
                SheetRef {
                    handle: database.sheet,
                },
                placed_row,
                column,
                flags,
            )
        })
    }

    const fn range(self, start: (u32, u32), end: (u32, u32), flags: RangeFlags) -> Ast {
        Ast::AbsRange(
            SheetRef {
                handle: self.database.sheet,
            },
            self.row(start.0, flags.start),
            start.1,
            self.row(end.0, flags.end),
            end.1,
            flags,
        )
    }
}

/// Where the criteria range is, to find the formulas in it.
struct CriteriaCells<'a> {
    store: &'a CellStore,
    /// `None` for criteria such as OFFSET's, whose formulas are not looked up.
    range: Option<CellRange>,
}

impl<'a> CriteriaCells<'a> {
    /// The formula in the criteria cell at `row` and `column` from the
    /// range's top-left cell, with that cell.
    fn formula(&self, row: usize, column: usize) -> Option<(&'a Ast, CellRange)> {
        let range = self.range?;
        let cell_row = range.row_start + u32_from_usize(row);
        let cell_column = range.col_start + u32_from_usize(column);
        let ast = cell_key(usize_from_u32(cell_row), usize_from_u32(cell_column))
            .and_then(|key| {
                self.store.sheets[range.sheet]
                    .formulas
                    .get(key, &self.store.formula_slots)
            })?
            .ast
            .as_ref()?;
        let at = CellRange::new(range.sheet, cell_row, cell_column, cell_row, cell_column);
        Some((ast, at))
    }
}

fn field_column(headers: &[Value], field: &Value) -> Result<usize, FormulaError> {
    match field {
        Value::Number(number)
            if number.is_finite()
                && number.fract() == 0.0
                && *number >= 1.0
                && *number <= headers.len() as f64 =>
        {
            Ok(*number as usize - 1)
        }
        Value::Text(label) => headers
            .iter()
            .position(
                |header| matches!(header, Value::Text(text) if compare_texts(text, label).is_eq()),
            )
            .ok_or(FormulaError::Value),
        Value::Error(error) => Err(*error),
        Value::Number(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
    }
}

/// The database column a criteria header names: `None` for a blank header
/// or text that names no field.
fn header_column(headers: &[Value], header: &Value) -> Result<Option<usize>, FormulaError> {
    match field_column(headers, header) {
        Ok(column) => Ok(Some(column)),
        Err(_) if matches!(header, Value::Blank | Value::Text(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

fn compile_criteria<'a>(
    database: &EvalMatrix,
    criteria: &EvalMatrix,
    cells: &CriteriaCells<'a>,
) -> Result<CriteriaRows<'a>, FormulaError> {
    if criteria.rows < 2 {
        return Err(FormulaError::Value);
    }
    let headers = &database.values[..database.columns];
    let mut rows = Vec::with_capacity(criteria.rows - 1);
    for (row, values) in criteria.values[criteria.columns..]
        .chunks_exact(criteria.columns)
        .enumerate()
    {
        let mut conditions = Vec::new();
        for (column, value) in values.iter().enumerate() {
            let formula = || cells.formula(row + 1, column);
            if let Some(condition) = condition(headers, &criteria.values[column], value, formula)? {
                conditions.push(condition);
            }
        }
        rows.push(conditions);
    }
    Ok(rows)
}

/// The condition of criterion `value` under `header`, whose cell holds the
/// formula `formula` gives, if any. A blank criterion matches every record
/// and gives none. It is skipped before its header is looked up, so a header
/// that is an error is no error, unless a formula left it blank under a
/// header that names no field: that formula tests each record.
fn condition<'a>(
    headers: &[Value],
    header: &Value,
    value: &Value,
    formula: impl FnOnce() -> Option<(&'a Ast, CellRange)>,
) -> Result<Option<Condition<'a>>, FormulaError> {
    let formula_condition = |(ast, at)| Condition::Formula { ast, at };
    if matches!(value, Value::Blank) || matches!(value, Value::Text(text) if text.is_empty()) {
        return Ok(match header_column(headers, header) {
            Ok(None) => formula().map(formula_condition),
            Ok(Some(_)) | Err(_) => None,
        });
    }
    let Some(database_column) = header_column(headers, header)? else {
        return Ok(Some(formula().map_or_else(
            || Condition::Constant(passes(value)),
            formula_condition,
        )));
    };
    Ok(Some(Condition::Field(
        database_column,
        database_criterion(value)?,
    )))
}

fn database_criterion(value: &Value) -> Result<Criterion, FormulaError> {
    if let Value::Text(text) = value {
        let raw = text.trim();
        // Unlike COUNTIF, plain database text criteria are prefixes.
        if !raw.starts_with(['=', '<', '>'])
            && !raw.contains(['*', '?', '~'])
            && typed_operand(raw).is_none()
        {
            return Criterion::parse(Value::text(format!("{raw}*")));
        }
    }
    Criterion::parse(value.clone())
}

/// What testing records needs beyond their values: the store and the pass
/// that evaluate a formula criterion, the function's depth, and the
/// database range a formula criterion reads, `None` when it is no range.
struct Records<'s, 'p, 'q> {
    store: &'s CellStore,
    pass: &'p mut EvalPass<'q>,
    depth: usize,
    database: Option<CellRange>,
}

impl Records<'_, '_, '_> {
    fn aggregate(
        &mut self,
        function: Function,
        database: &EvalMatrix,
        column: Option<usize>,
        criteria: &CriteriaRows<'_>,
    ) -> Value {
        let mut tally = DatabaseTally::new();
        let records = database.values[database.columns..].chunks_exact(database.columns);
        for (index, record) in records.enumerate() {
            if !criteria
                .iter()
                .any(|conditions| self.meets(conditions, record, index))
            {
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

    /// Whether record `index`, whose values are `record`, meets every one
    /// of `conditions`.
    fn meets(&mut self, conditions: &[Condition<'_>], record: &[Value], index: usize) -> bool {
        conditions.iter().all(|condition| match condition {
            Condition::Field(column, criterion) => criterion.matches(&record[*column]),
            Condition::Constant(passed) => *passed,
            Condition::Formula { ast, at } => passes(&self.formula_value(ast, *at, index)),
        })
    }

    /// The value of the formula criterion `ast` in cell `at` for record
    /// `index`; an array gives its top-left value.
    fn formula_value(&mut self, ast: &Ast, at: CellRange, index: usize) -> Value {
        let _origin = FormulaOriginGuard::push((at.row_start, at.col_start));
        let mut placed = ast.clone();
        let sheet = match self.database {
            Some(database) => {
                let frame = RecordFrame {
                    criteria_sheet: at.sheet,
                    database,
                    index: u32_from_usize(index),
                };
                frame.place(&mut placed);
                database.sheet
            }
            None => at.sheet,
        };
        let depth = self.depth + 1;
        match self
            .store
            .eval_dynamic_array(&placed, sheet, self.pass, depth)
        {
            Some(Ok(matrix)) => matrix.values.first().cloned().unwrap_or(Value::Blank),
            Some(Err(error)) => Value::Error(error),
            None => self.store.eval_ast(&placed, sheet, self.pass, depth),
        }
    }
}

/// DGET's value: a blank field reads as 0.
fn blank_as_zero(value: Value) -> Value {
    if matches!(value, Value::Blank) {
        Value::number(0.0)
    } else {
        value
    }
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
                self.mean += delta / self.count as f64;
                self.squared_deviations += delta * (number - self.mean);
            }
            // `add` returns before it reaches here for these.
            Function::DCOUNT | Function::DCOUNTA | Function::DGET => {}
        }
    }

    fn finish(self, function: Function) -> Value {
        let result = match function {
            Function::DGET => {
                return self
                    .single
                    .map_or(Value::Error(FormulaError::Value), blank_as_zero)
            }
            Function::DCOUNT | Function::DCOUNTA => self.count as f64,
            Function::DSUM => self.total,
            Function::DAVERAGE if self.count != 0 => self.total / self.count as f64,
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
                let variance =
                    self.squared_deviations.max(0.0) / (self.count - usize::from(sample)) as f64;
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
