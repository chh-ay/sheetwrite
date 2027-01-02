//! Functions that take one value, called with an array or a range: Excel runs
//! them once for each element. An argument that takes a range is never lifted.
//! Analysis ToolPak functions lift an array but refuse a range:
//! `EDATE(C1:C2,1)` is one `#VALUE!`, `EDATE(+C1:C2,1)` runs twice.

use std::borrow::Cow;
use std::rc::Rc;

use crate::calc::{value_args, ArrayLiteral, Ast, Func, Shape};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::analysis::lambda::{call_produces_array, parameter_reference};
use super::argument::{Argument, ArgumentSlot, Reference};
use super::array::{ast_produces_array, call_shape, xlookup_returns_array, Shapes};
use super::branches::{branches_are_lifted, returnable_arguments};
use super::cells::{calculate_elements, Repeats, Source};
use super::index::index_selects_whole_axis;
use super::lookup::integer_arg;
use super::matrix::{add_text_bytes, count_cells_built, range_from_ast, EvalMatrix};
use super::operators::{reads_only_cells, Operand};
use super::range_view::ValueRows;
use super::reference::{is_runtime_reference, is_single_cell};
use super::reference_list::{may_be_reference_list, takes_reference_list, ReferenceList};
use super::shape::{Extent, SizeBound};
use super::{EvalAt, EvalPass, FORMULA_RECURSION_LIMIT};

/// The first of the two bits that stand for every later argument, one for the
/// even places and one for the odd ones.
const FIRST_REPEATED: usize = u16::BITS as usize - 2;

/// Bit `i` of `positions` is argument `i`; the last two bits repeat, for the up
/// to 255 arguments of SUMIFS. A range in one of `refused_ranges` is `#VALUE!`,
/// and so is TRUE or FALSE in one of `refused_logicals`. An argument in
/// `references` needs the reference itself: a list of references there runs the
/// call once for each. A list anywhere else is only its values, or the first cell
/// of each reference with `reads_first_cells`.
#[derive(Clone, Copy)]
pub(crate) struct ValueArgs {
    positions: u16,
    refused_ranges: u16,
    refused_logicals: u16,
    references: u16,
    reads_first_cells: bool,
    from_tool_pak: bool,
}

impl ValueArgs {
    /// No argument: the function is never lifted.
    pub(crate) const NONE: Self = Self::of(0);
    /// Every argument, however many the call has.
    pub(crate) const ALL: Self = Self::of(u16::MAX);

    const fn of(positions: u16) -> Self {
        Self {
            positions,
            refused_ranges: 0,
            refused_logicals: 0,
            references: 0,
            reads_first_cells: false,
            from_tool_pak: false,
        }
    }

    /// Each position is below [`FIRST_REPEATED`].
    pub(crate) const fn at(positions: &[usize]) -> Self {
        let mut bits = 0;
        let mut next = 0;
        while next < positions.len() {
            bits |= 1 << positions[next];
            next += 1;
        }
        Self::of(bits)
    }

    pub(crate) const fn every_second_from(first: usize) -> Self {
        const EVEN_ARGUMENTS: u16 = 0x5555;
        Self::of(EVEN_ARGUMENTS << first)
    }

    /// The same arguments but the one at `index`, which is below
    /// [`FIRST_REPEATED`].
    pub(super) const fn without(self, index: usize) -> Self {
        Self {
            positions: self.positions & !(1 << index),
            refused_ranges: self.refused_ranges & !(1 << index),
            refused_logicals: self.refused_logicals & !(1 << index),
            ..self
        }
    }

    /// The same arguments, where every other one takes references, as the
    /// ranges of SUMIFS do.
    pub(crate) const fn references_elsewhere(self) -> Self {
        Self {
            references: self.references | !self.positions,
            ..self
        }
    }

    /// The same arguments, of a function that reads the first cell of each
    /// reference of a list as one array: `=SUM(OFFSET(A1,{0;1},0,2,1))` is A1 + A2,
    /// while MEDIAN of that list is `#VALUE!`.
    pub(crate) const fn reading_first_cells(self) -> Self {
        Self {
            reads_first_cells: true,
            ..self
        }
    }

    pub(super) const fn reads_first_cells(self) -> bool {
        self.reads_first_cells
    }

    /// The same arguments, which read the cell behind each reference of a list
    /// where other functions give `#VALUE!`.
    pub(crate) const fn reading_references(self) -> Self {
        Self {
            references: self.references | self.positions,
            ..self
        }
    }

    /// The same arguments, where a reference to more than one cell in one of
    /// them makes the call `#VALUE!`.
    pub(crate) const fn refusing_ranges(self) -> Self {
        Self {
            refused_ranges: self.positions,
            ..self
        }
    }

    /// The same arguments for a function that came from the Analysis ToolPak:
    /// it refuses ranges, TRUE and FALSE, and reads an empty argument in its
    /// own way, see [`super::functions::empty_is_left_out`].
    pub(crate) const fn of_tool_pak(self) -> Self {
        Self {
            refused_logicals: self.positions,
            from_tool_pak: true,
            ..self.refusing_ranges().reading_references()
        }
    }

    /// The same arguments, where a range at `index`, which is below
    /// [`FIRST_REPEATED`], gives one result for each cell, and a list of references
    /// there is only its values.
    pub(super) const fn lifting_ranges_at(self, index: usize) -> Self {
        Self {
            refused_ranges: self.refused_ranges & !(1 << index),
            references: self.references & !(1 << index),
            ..self
        }
    }

    /// The same arguments, where TRUE and FALSE are a choice at `index`, which
    /// is below [`FIRST_REPEATED`].
    pub(super) const fn taking_logicals_at(self, index: usize) -> Self {
        Self {
            refused_logicals: self.refused_logicals & !(1 << index),
            ..self
        }
    }

    pub(super) const fn is_none(self) -> bool {
        self.positions == 0
    }

    /// Whether the function came from the Analysis ToolPak.
    pub(super) const fn is_from_tool_pak(self) -> bool {
        self.from_tool_pak
    }

    /// Whether the argument at `index` takes one value.
    pub(crate) const fn takes(self, index: usize) -> bool {
        self.positions & Self::bit(index) != 0
    }

    /// Whether the argument at `index` needs the reference itself.
    pub(super) const fn takes_reference(self, index: usize) -> bool {
        self.references & Self::bit(index) != 0
    }

    /// Whether a range in the argument at `index` makes the call `#VALUE!`.
    pub(super) const fn refuses_range(self, index: usize) -> bool {
        self.refused_ranges & Self::bit(index) != 0
    }

    /// Whether TRUE or FALSE in the argument at `index` makes the call `#VALUE!`.
    pub(super) const fn refuses_logical(self, index: usize) -> bool {
        self.refused_logicals & Self::bit(index) != 0
    }

    const fn bit(index: usize) -> u16 {
        if index < FIRST_REPEATED {
            1 << index
        } else {
            1 << (FIRST_REPEATED + (index & 1))
        }
    }
}

/// Steps one lifted call may take, so that `LARGE(list,SEQUENCE(1048576))`
/// or `SEQUENCE(SEQUENCE(1048576))` ends in `#NUM!` instead of running for
/// hours: one for each cell of the arrays every element reads, and
/// [`BUILT_CELL_STEPS`] for each cell of the arrays the elements build. A
/// VLOOKUP of 20,000 values in a computed table of 20,000 rows fits.
const LIFT_STEP_LIMIT: usize = 1 << 30;
/// Computing one array cell takes up to four times as long as reading one.
const BUILT_CELL_STEPS: usize = 4;

/// Whether a call of `func` with `args` is lifted: an argument that takes
/// one value is an array. Most calls have no array argument, and this
/// answers them inline in the shape check, from the arguments' own checks
/// and without looking `func` up; the conditional-format rules ask it of
/// every nested call in every visible cell. Each argument is checked once.
#[inline]
pub(super) fn lifts(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    arguments
        .iter()
        .position(|argument| ast_produces_array(argument, shapes))
        .is_some_and(|first| array_at_value_arg(func, arguments, first, shapes))
}

/// Whether `func` is N or T and its argument may be a reference, of which they
/// read the first cell: `N(A1:A3)` is one number, and `N(+A1:A3)` a list (both
/// verified in Excel 16.0.20625). ROW and COLUMN give numbers, no reference:
/// `SUM(N(ROW(A1:A3)))` is 6.
pub(super) const fn reads_first_cell(func: Func, arguments: &[Ast]) -> bool {
    matches!(func, Func::ToNumber | Func::ToText)
        && !matches!(
            arguments,
            [Ast::Bin(..)
                | Ast::Cmp(..)
                | Ast::Neg(..)
                | Ast::Pos(..)
                | Ast::Percent(..)
                | Ast::Chain(..)
                | Ast::Func(Func::Row | Func::Column, ..)
                | Ast::Array(_)]
        )
}

/// Whether an argument of `func` that takes one value is an array, given
/// that the argument at `first` is the first array argument. Out of line,
/// so the common case stays small.
#[inline(never)]
fn array_at_value_arg(func: Func, arguments: &[Ast], first: usize, shapes: Shapes<'_>) -> bool {
    if takes_reference_list(func, arguments, shapes) {
        return true;
    }
    if reads_first_cell(func, arguments) {
        return false;
    }

    let value_args = value_args(func);
    value_args.takes(first)
        || (!value_args.is_none()
            && arguments
                .iter()
                .enumerate()
                .skip(first + 1)
                .any(|(index, argument)| {
                    value_args.takes(index) && ast_produces_array(argument, shapes)
                }))
}

/// The argument that gives the scalar path `value`. Blank and errors have no
/// literal of their own: a one-cell array holds them, and the scalar path
/// reads its one value.
pub(super) fn literal(value: &Value) -> Ast {
    match value {
        Value::Number(number) => Ast::Num(*number),
        Value::Text(text) => Ast::Str(Rc::clone(text)),
        Value::Bool(flag) => Ast::Bool(*flag),
        Value::Blank | Value::Error(_) => Ast::Array(Box::new(ArrayLiteral {
            columns: 1,
            values: Rc::from([value.clone()]),
            references: None,
        })),
    }
}

/// An argument of a lifted call, evaluated once for all elements.
pub(super) struct LiftedOperand {
    values: Operand,
    /// Of an argument that needs the reference itself: `values` are then the places
    /// of its entries.
    references: Option<ReferenceList>,
}

impl LiftedOperand {
    const fn of(values: Operand) -> Self {
        Self {
            values,
            references: None,
        }
    }

    fn listing(references: ReferenceList) -> Self {
        Self {
            values: Operand::Array(references.places()),
            references: Some(references),
        }
    }

    const fn source(&self) -> Source<'_> {
        self.values.source()
    }

    pub(super) const fn is_one_value(&self) -> bool {
        self.values.is_one_value()
    }

    /// The argument that stands for `value`, one of this operand's.
    fn element_node(&self, value: &Value) -> Ast {
        match &self.references {
            Some(list) => list.entry_node(value),
            None => literal(value),
        }
    }

    /// The argument at a place of the result, for a call that would take an array of
    /// one element for a list.
    pub(super) fn node_at(&self, row: usize, column: usize) -> Ast {
        match self.values.shown_at(row, column) {
            Value::Error(error) => Ast::Error(error),
            Value::Blank => Ast::Num(0.0),
            value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_)) => {
                self.element_node(&value)
            }
        }
    }
}

/// The arguments of the call for one element. [`fill_element_args`] fills in those
/// that differ from element to element.
pub(super) fn element_args(arguments: &[Ast], operands: &[Option<LiftedOperand>]) -> Box<[Ast]> {
    arguments
        .iter()
        .zip(operands)
        .map(|(argument, operand)| match operand {
            Some(_) => Ast::Missing,
            None => argument.clone(),
        })
        .collect()
}

/// Outside a smaller lifted argument the call gets `#N/A`, as the operators
/// give, and handles it as it handles any error: GETPIVOTDATA's
/// `"Product",{"A","B","A"}` beside two regions is `#REF!` in the third element
/// (verified in Excel 16.0.20625).
fn fill_element_args(
    element: &mut [Ast],
    operands: &[Option<LiftedOperand>],
    values: impl Iterator<Item = Value>,
) {
    let lifted = element.iter_mut().zip(operands);
    let places =
        lifted.filter_map(|(argument, operand)| operand.as_ref().map(|held| (argument, held)));
    for ((argument, operand), value) in places.zip(values) {
        *argument = operand.element_node(&value);
    }
}

fn first_element_args(arguments: &[Ast], operands: &[Option<LiftedOperand>]) -> Box<[Ast]> {
    let mut element = element_args(arguments, operands);
    let firsts = operands.iter().flatten().map(|held| held.values.first());
    fill_element_args(&mut element, operands, firsts);
    element
}

fn arguments_of(call: Ast) -> Box<[Ast]> {
    let Ast::Func(_, arguments, _) = call else {
        return Box::default();
    };
    arguments
}

/// The argument of `VLOOKUP` and `HLOOKUP` that numbers the columns or rows
/// to return.
const TABLE_NUMBERS: usize = 2;

/// The arguments of `VLOOKUP` and `HLOOKUP` besides the numbers that take one
/// value: the key, and whether the table is sorted. When one of them is an
/// array, only the first of the numbers counts.
const TABLE_KEYS: [usize; 2] = [0, 3];

const fn is_table_lookup(func: Func) -> bool {
    matches!(func, Func::VLookup | Func::HLookup)
}

/// The first of several column or row numbers. One that is no number names a
/// column past every table, so a found key gives `#REF!` and a missing one
/// `#N/A`.
fn first_table_number(numbers: &EvalMatrix) -> Value {
    let first = numbers.value(0, 0);
    if integer_arg(&first).is_ok() {
        first
    } else {
        Value::Number(f64::from(i32::MAX))
    }
}

/// The rows and columns that all operands are broadcast to.
pub(super) fn common_shape(operands: &[Option<LiftedOperand>]) -> (usize, usize) {
    operands
        .iter()
        .flatten()
        .map(|held| held.values.shape())
        .fold(
            (1, 1),
            |(rows, columns), (operand_rows, operand_columns)| {
                (rows.max(operand_rows), columns.max(operand_columns))
            },
        )
}

#[derive(Clone, Copy)]
pub(super) struct LiftedCall<'a> {
    pub(super) func: Func,
    pub(super) args: &'a [Ast],
    pub(super) sheet: SheetHandle,
    pub(super) depth: usize,
}

/// The arguments that the calls of all elements share.
struct SharedArguments<'a> {
    /// Every argument as written, except that the array of one that is not
    /// lifted is computed.
    arguments: Cow<'a, [Ast]>,
    /// How many cells these arrays hold.
    cells: usize,
    /// The error of a first argument whose array fails as a whole.
    source_error: Option<FormulaError>,
}

/// What the calls of all elements have cost so far.
struct ElementSteps {
    /// The cells of the shared arrays, which each call copies.
    shared_cells: usize,
    spent: usize,
}

impl ElementSteps {
    /// Adds one call that built `built` cells, `#NUM!` past the limit.
    const fn charge(&mut self, built: usize) -> Result<(), FormulaError> {
        // A call that copies the shared arrays builds nothing new by it.
        let computed = built.saturating_sub(self.shared_cells);
        self.spent = self
            .spent
            .saturating_add(self.shared_cells)
            .saturating_add(computed.saturating_mul(BUILT_CELL_STEPS));

        if self.spent > LIFT_STEP_LIMIT {
            return Err(FormulaError::Num);
        }

        Ok(())
    }
}

/// The arguments of a lifted call, `None` for one that doesn't take one value,
/// and the bytes of all of them.
pub(super) type LiftedOperands = (Vec<Option<LiftedOperand>>, usize);

impl CellStore {
    /// A lifted `call` as an array, or `None` when no argument that takes
    /// one value is an array. Out of line, like every `*_family` handler, so
    /// neither the check nor the lifted path adds to the evaluator the array
    /// dispatch is inlined into.
    #[inline(never)]
    pub(super) fn eval_lifted_family(
        &self,
        call: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        let Ast::Func(func, arguments, _) = call else {
            return None;
        };
        if !lifts(*func, arguments, pass.shapes(self.name_scope(sheet))) {
            return None;
        }
        let lifted = LiftedCall {
            func: *func,
            args: arguments,
            sheet,
            depth,
        };
        Some(self.eval_lifted(lifted, pass))
    }

    pub(super) fn lifted_bound(
        &self,
        func: Func,
        arguments: &[Ast],
        sheet: SheetHandle,
    ) -> SizeBound {
        // It gives one result for each reference, and only running it tells how many.
        if takes_reference_list(func, arguments, Shapes::top(self.name_scope(sheet))) {
            return SizeBound::UNKNOWN;
        }

        let value_args = value_args(func);
        let lifted = arguments
            .iter()
            .enumerate()
            .filter(|(index, _)| value_args.takes(*index))
            .map(|(_, argument)| argument);
        let bound = self.broadcast_bound(lifted, sheet);

        // An array function given one value in each of them gives its whole array.
        let can_give_own_array = bound.known().is_none_or(|extent| extent.cells() == 1);
        if can_give_own_array
            && (func == Func::Index
                || returns_array(func, arguments, Shapes::top(self.name_scope(sheet))))
        {
            return SizeBound::UNKNOWN;
        }

        // Several keys take only the first of the column numbers.
        if is_table_lookup(func) {
            bound.or_smaller()
        } else {
            bound
        }
    }

    /// Settles the column or row numbers of `VLOOKUP` and `HLOOKUP` when they
    /// are an array: with one key, the whole call's result; with several, the
    /// first number stands for them all.
    fn eval_table_numbers(
        &self,
        call: LiftedCall<'_>,
        operands: &mut [Option<LiftedOperand>],
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        let at = EvalAt::new(call.sheet, call.depth);
        let has_several_keys = TABLE_KEYS.into_iter().any(|index| {
            let Some(Some(LiftedOperand {
                values: key @ Operand::Array(_),
                ..
            })) = operands.get(index)
            else {
                return false;
            };

            key.shape() != (1, 1) || !self.gives_one_value(&call.args[index], at, pass)
        });
        let Some(Some(LiftedOperand {
            values: Operand::Array(numbers),
            references: None,
        })) = operands.get(TABLE_NUMBERS)
        else {
            return None;
        };

        if has_several_keys {
            let first = first_table_number(numbers);
            operands[TABLE_NUMBERS] = Some(LiftedOperand::of(Operand::Scalar(first)));
            return None;
        }

        let element = first_element_args(call.args, operands);
        let one_key = LiftedCall {
            args: &element,
            ..call
        };
        Some(self.lookup_numbers(one_key, numbers, pass))
    }

    /// The argument in `slot`, which takes one value, evaluated once for every
    /// element: its array, or its value. An array that fails as a whole is that
    /// error in every element. A list of references is its values, unless the
    /// function reads the cells behind it: one cell each where it refuses ranges.
    fn lifted_operand(
        &self,
        slot: ArgumentSlot<'_>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<LiftedOperand> {
        let value_args = value_args(slot.func);
        let refuses_range = value_args.refuses_range(slot.index);
        let reads_cells = value_args.takes_reference(slot.index);

        let values = match self.eval_argument(slot.argument, at.deeper(), pass) {
            Argument::Value(value) => Operand::Scalar(value),
            Argument::Reference(cell @ Reference::Range(range)) if is_single_cell(range) => {
                Operand::Scalar(self.eval_one_cell(&cell, at.depth + 1, pass))
            }
            Argument::Reference(_) if refuses_range => return Err(FormulaError::Value),
            Argument::References(list) if reads_cells && refuses_range => {
                Operand::Array(self.lone_cells(&list, at, pass))
            }
            Argument::References(list) if reads_cells => return Ok(LiftedOperand::listing(list)),
            array @ (Argument::Reference(_) | Argument::References(_) | Argument::Array(_)) => {
                match self.argument_matrix(array, at, pass) {
                    Ok(matrix) => Operand::Array(matrix),
                    Err(error) => Operand::Scalar(Value::Error(error)),
                }
            }
        };

        Ok(LiftedOperand::of(values))
    }

    /// An argument that needs the reference itself, evaluated once when it may be a
    /// list of them. `None` leaves the argument to the call.
    fn reference_operand(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<LiftedOperand> {
        if !may_be_reference_list(argument, pass.shapes(self.name_scope(at.sheet))) {
            return None;
        }

        match self.eval_argument(argument, at.deeper(), pass) {
            Argument::References(list) => Some(LiftedOperand::listing(list)),
            Argument::Reference(Reference::Range(range)) => {
                Some(LiftedOperand::listing(ReferenceList::one(range)))
            }
            // No part of an array is a reference.
            Argument::Array(parts) => {
                let size = parts.cells().size();
                let refused = ReferenceList::failed(size, FormulaError::Value);
                Some(LiftedOperand::listing(refused))
            }
            Argument::Value(Value::Error(error)) => {
                let failed = ReferenceList::failed(Extent::CELL, error);
                Some(LiftedOperand::listing(failed))
            }
            Argument::Value(Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                let refused = ReferenceList::failed(Extent::CELL, FormulaError::Value);
                Some(LiftedOperand::listing(refused))
            }
            Argument::Reference(Reference::Union(_)) => None,
        }
    }

    /// The arguments that take one value, each evaluated once.
    pub(super) fn lifted_operands(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<LiftedOperands> {
        let value_args = value_args(func);
        let mut operands = Vec::with_capacity(arguments.len());
        let mut bytes = 0_usize;
        for (index, argument) in arguments.iter().enumerate() {
            let operand = if matches!(argument, Ast::Missing) {
                None
            } else if value_args.takes(index) {
                let slot = ArgumentSlot {
                    func,
                    index,
                    argument,
                };
                Some(self.lifted_operand(slot, at, pass)?)
            } else if value_args.takes_reference(index) {
                self.reference_operand(argument, at, pass)
            } else {
                None
            };

            if let Some(evaluated) = &operand {
                bytes = bytes
                    .checked_add(evaluated.values.bytes())
                    .ok_or(FormulaError::Num)?;
            }
            operands.push(operand);
        }
        Ok((operands, bytes))
    }

    /// The lifted call: the arguments that take one value evaluated once and
    /// broadcast to one shape, and the function run once for each element.
    /// An empty argument stays empty, so each call reads its default.
    fn eval_lifted(
        &self,
        call: LiftedCall<'_>,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let LiftedCall {
            func,
            args: arguments,
            sheet,
            depth,
        } = call;
        let at = EvalAt::new(sheet, depth);
        if !arguments.iter().all(reads_only_cells) {
            self.lifted_bound(func, arguments, sheet)
                .refuse_too_large()?;
        }

        let (mut operands, operand_bytes) = self.lifted_operands(func, arguments, at, pass)?;
        if is_table_lookup(func) {
            if let Some(result) = self.eval_table_numbers(call, &mut operands, pass) {
                return result;
            }
        }

        let (rows, columns) = common_shape(&operands);
        let shared = self.shared_arguments(arguments, &operands, at, pass);
        if (rows, columns) == (1, 1)
            && arguments.iter().zip(&operands).all(|(argument, operand)| {
                operand.as_ref().is_none_or(LiftedOperand::is_one_value)
                    || self.gives_one_value(argument, at, pass)
            })
        {
            let element = first_element_args(&shared.arguments, &operands);
            if returns_array(func, &element, pass.shapes(self.name_scope(sheet))) {
                return self.eval_array_function(func, &element, at, pass);
            }
        }

        let mut bytes = operand_bytes;
        let source = match shared.arguments.first() {
            Some(argument) if selects_from_source(func) && func != Func::Index => {
                Some(self.listed_source(func, argument, at, pass))
            }
            _ => None,
        };
        let mut steps = ElementSteps {
            shared_cells: shared.cells,
            spent: 0,
        };
        let lifted = operands.iter().flatten();
        let sources: Vec<_> = lifted.map(LiftedOperand::source).collect();
        // Each element is another random number.
        let repeats = if func.draws_random() {
            Repeats::EachElement
        } else {
            Repeats::Once
        };
        let size = Extent { rows, columns };
        let mut element = element_args(&shared.arguments, &operands);
        let result = calculate_elements(&sources, size, repeats, &mut |elements| {
            let values = (0..sources.len()).map(|index| elements.value(index));
            fill_element_args(&mut element, &operands, values);
            let value = match &source {
                Some(listed) => listed
                    .as_ref()
                    .map_err(|&error| error)
                    .and_then(|once| self.first_of_listed(once, &element, at.deeper(), pass))
                    .unwrap_or_else(Value::Error),
                None if func == Func::Index => shared.source_error.map_or_else(
                    || self.eval_index_element(&element, at.deeper(), pass),
                    Value::Error,
                ),
                None => {
                    let element_call = Ast::call(func, std::mem::take(&mut element));
                    let value = self.charged_element(&element_call, at, &mut steps, pass)?;
                    element = arguments_of(element_call);
                    value
                }
            };
            add_text_bytes(&mut bytes, &value)?;
            Ok(value)
        })?;

        let of_single_values = operands.iter().flatten().all(LiftedOperand::is_one_value);
        Ok(EvalMatrix::from(result).as_one_value(of_single_values))
    }

    /// The call for one element, its cost added to `steps`.
    fn charged_element(
        &self,
        element: &Ast,
        at: EvalAt,
        steps: &mut ElementSteps,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let (value, built) =
            count_cells_built(|| self.eval_ast(element, at.sheet, pass, at.depth + 1));
        steps.charge(built)?;

        Ok(value)
    }

    /// The arguments for the call of every element.
    fn shared_arguments<'a>(
        &self,
        arguments: &'a [Ast],
        operands: &[Option<LiftedOperand>],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> SharedArguments<'a> {
        let mut shared = SharedArguments {
            arguments: Cow::Borrowed(arguments),
            cells: 0,
            source_error: None,
        };
        for (index, (argument, operand)) in arguments.iter().zip(operands).enumerate() {
            if operand.is_some() {
                continue;
            }

            if let Ast::Array(constant) = argument {
                shared.cells += constant.values.len();
                continue;
            }

            let names = self.name_scope(at.sheet);
            if !ast_produces_array(argument, pass.shapes(names))
                || range_from_ast(argument, names).is_some()
            {
                continue;
            }

            let evaluated = self.eval_argument(argument, at.deeper(), pass);
            if matches!(evaluated, Argument::Reference(_)) {
                shared.arguments.to_mut()[index] = evaluated.into_node();
                continue;
            }

            match self.argument_matrix(evaluated, at, pass) {
                Ok(matrix) => {
                    shared.cells += matrix.cell_count();
                    shared.arguments.to_mut()[index] = matrix.into_node();
                }
                Err(error) if index == 0 => shared.source_error = Some(error),
                Err(_) => {}
            }
        }

        shared
    }

    /// The whole array of a function that [returns one](returns_array).
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "no other core function returns an array and takes one value"
    )]
    fn eval_array_function(
        &self,
        func: Func,
        element: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let id = match func {
            Func::Sequence => {
                return self.eval_sequence_family(element, at.sheet, pass, at.depth + 1)
            }
            Func::Take | Func::Drop => {
                return self
                    .eval_cut_family(func, element, at.deeper(), pass)
                    .map(ValueRows::into_matrix)
            }
            Func::TrimRange => {
                return self.eval_trim_range(element, at.sheet, pass, at.depth + 1);
            }
            Func::Index => {
                return self.eval_index_array(element, at.sheet, pass, at.depth + 1);
            }
            Func::XLookup => return self.eval_xlookup_array(element, at.deeper(), pass),
            Func::Analysis(id) => id,
            _ => return Err(FormulaError::Value),
        };
        let shapes = pass.shapes(self.name_scope(at.sheet));
        let hooks = super::analysis::array_hooks(id, element, shapes).ok_or(FormulaError::Value)?;
        (hooks.evaluate)(self, id, element, at.deeper(), pass)
    }

    /// Whether one element of `argument` is one value to Excel. A one-cell
    /// reference is, and so is what a function or an operator makes of it; a
    /// one-element array such as `{1}` is an array. It is read from the formula
    /// alone: working a condition out again would double with every nested call.
    pub(super) fn gives_one_value(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> bool {
        let shapes = pass.shapes(self.name_scope(at.sheet));
        if at.depth > FORMULA_RECURSION_LIMIT || !ast_produces_array(argument, shapes) {
            return true;
        }
        if self.always_gives_reference(argument, at, pass) {
            return true;
        }
        let mut one = |inner: &Ast| self.gives_one_value(inner, at.deeper(), pass);
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "every other node is an array or was a value above"
        )]
        match argument {
            Ast::LetSlot { expression, .. } => one(expression),
            Ast::Func(Func::Let, arguments, _) => self
                .with_expanded_let(arguments, at.deeper(), pass, |tree, tree_pass| {
                    self.gives_one_value(&tree, at.deeper(), tree_pass)
                })
                .unwrap_or(false),
            Ast::UnknownFunc(call) => {
                let one_value: Vec<bool> = call.args.iter().skip(1).map(one).collect();
                !call_produces_array(
                    &call.args,
                    &one_value,
                    pass.shapes(self.name_scope(at.sheet)),
                )
            }
            Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => one(inner),
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => one(left) && one(right),
            Ast::Chain(chain, _) => chain.operands().all(one),
            Ast::Func(
                Func::Transpose
                | Func::If
                | Func::IfError
                | Func::IfNa
                | Func::Ifs
                | Func::Switch
                | Func::Choose,
                arguments,
                _,
            ) => arguments.iter().all(one),
            Ast::Func(func, arguments, _) => {
                let value_args = value_args(*func);
                !value_args.is_none()
                    && !returns_array(*func, arguments, pass.shapes(self.name_scope(at.sheet)))
                    && arguments.iter().enumerate().all(|(index, inner)| {
                        !value_args.takes(index) || self.gives_one_value(inner, at.deeper(), pass)
                    })
            }
            _ => false,
        }
    }

    /// Whether each result that `ast` can give is a reference, as far as the
    /// formula shows it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node and function gives an array or a value"
    )]
    fn always_gives_reference(&self, ast: &Ast, at: EvalAt, pass: &mut EvalPass<'_>) -> bool {
        if range_from_ast(ast, self.name_scope(at.sheet)).is_some() {
            return true;
        }

        if let Ast::Func(
            func @ (Func::If | Func::Ifs | Func::Switch | Func::Choose),
            arguments,
            _,
        ) = ast
        {
            let shapes = pass.shapes(self.name_scope(at.sheet));
            return !branches_are_lifted(*func, arguments, shapes)
                && returnable_arguments(*func, arguments)
                    .all(|returned| self.always_gives_reference(returned, at.deeper(), pass));
        }

        if let Ast::Func(Func::XLookup, arguments, _) = ast {
            let shapes = pass.shapes(self.name_scope(at.sheet));
            return !lifts(Func::XLookup, arguments, shapes)
                && arguments.get(2).is_some_and(|returned| {
                    self.always_gives_reference(returned, at.deeper(), pass)
                });
        }

        if let Ast::Func(func, arguments, _) = ast {
            // A lifted call gives an array of values.
            if selects_from_source(*func)
                && lifts(*func, arguments, pass.shapes(self.name_scope(at.sheet)))
            {
                return false;
            }
        }

        let mut inner = |argument: &Ast| self.always_gives_reference(argument, at.deeper(), pass);

        match ast {
            Ast::Detached(reference) => matches!(reference.target, Ast::Range(..)),
            Ast::LetSlot { expression, .. } => inner(expression),
            Ast::Parameter { .. } => parameter_reference(pass.results.call_frame(), ast).is_some(),
            Ast::Func(Func::Let, arguments, _) => self
                .with_expanded_let(arguments, at.deeper(), pass, |tree, tree_pass| {
                    self.always_gives_reference(&tree, at.deeper(), tree_pass)
                })
                .unwrap_or(false),
            Ast::Func(func, arguments, _) if selects_from_source(*func) => {
                arguments.first().is_some_and(inner)
            }
            Ast::Func(func, ..) => {
                matches!(func, Func::AnchorArray | Func::Intersect | Func::Single)
                    || is_runtime_reference(*func)
            }
            _ => false,
        }
    }
}

/// Whether `func` returns a part of its first argument, which stays a reference
/// when that is one. An element of such a call reads one value of the source, not
/// all of it.
const fn selects_from_source(func: Func) -> bool {
    matches!(
        func,
        Func::Index | Func::Take | Func::Drop | Func::TrimRange
    )
}

/// Whether a call of `func` returns an array of its own, not one value: a
/// function that does so without any argument, or a family's array hooks.
fn returns_array(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    if let Func::Analysis(id) = func {
        return super::analysis::array_hooks(id, arguments, shapes).is_some();
    }
    if func == Func::XLookup {
        return xlookup_returns_array(arguments, shapes);
    }
    if func == Func::Index {
        return index_selects_whole_axis(arguments);
    }
    call_shape(func, &[]) == Shape::Array
}
