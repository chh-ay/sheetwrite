//! A list of references, which `OFFSET(A1,{0;1},0)` gives: an array whose entries
//! are references. SUBTOTAL of it is one total for each entry, and as values each
//! entry is `#VALUE!`.

use std::rc::Rc;

use crate::calc::{lifted_args, ArrayLiteral, Ast, Func, Shape, LAMBDA_CALL};
use crate::convert::{f64_from_usize, u32_from_usize, usize_from_u32};
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value};

use super::argument::{can_be_reference, Argument, Reference, ReferenceCall};
use super::array::{ast_produces_array, node_shape, Shapes};
use super::lift::{common_shape, element_args};
use super::matrix::{EvalMatrix, SPILL_MAX_CELLS};
use super::operators::Operand;
use super::reference::reference_ast;
use super::shape::Extent;
use super::{EvalAt, EvalPass};

/// An entry that names no cells is its error.
#[derive(Clone)]
pub(crate) struct ReferenceList {
    size: Extent,
    entries: Rc<[FormulaResult<CellRange>]>,
}

impl ReferenceList {
    /// A reference where a list could have been.
    pub(super) fn one(range: CellRange) -> Self {
        Self {
            size: Extent::CELL,
            entries: Rc::from([Ok(range)]),
        }
    }

    /// A list of `size` without any cells.
    pub(super) fn failed(size: Extent, error: FormulaError) -> Self {
        Self {
            size,
            entries: std::iter::repeat_n(Err(error), size.cells()).collect(),
        }
    }

    pub(super) fn written_in(literal: &ArrayLiteral) -> Option<Self> {
        literal.references.as_ref().map(|entries| Self {
            size: Extent {
                rows: literal.rows(),
                columns: literal.columns(),
            },
            entries: Rc::clone(entries),
        })
    }

    pub(super) const fn size(&self) -> Extent {
        self.size
    }

    pub(super) fn entries(&self) -> &[FormulaResult<CellRange>] {
        &self.entries
    }

    fn map(&self, mut value: impl FnMut(CellRange) -> Value) -> EvalMatrix {
        let values = self
            .entries
            .iter()
            .map(|entry| entry.map_or_else(Value::Error, &mut value))
            .collect();
        EvalMatrix::new(self.size.rows, self.size.columns, values)
    }

    pub(super) fn first(&self) -> FormulaResult<CellRange> {
        self.entries[0]
    }

    pub(super) fn values(&self) -> EvalMatrix {
        self.map(|_| Value::Error(FormulaError::Value))
    }

    /// The place of each entry in the list, in the list's shape.
    pub(super) fn places(&self) -> EvalMatrix {
        let places = (0..self.entries.len())
            .map(|place| Value::Number(f64_from_usize(place)))
            .collect();
        EvalMatrix::new(self.size.rows, self.size.columns, places)
    }

    /// The argument that stands for the entry at `place`, one of [`Self::places`].
    pub(super) fn entry_node(&self, place: &Value) -> Ast {
        let entry = match place {
            Value::Number(number) => self.entries[*number as usize],
            // Outside a list that is shorter than another argument.
            Value::Error(error) => Err(*error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
        };
        entry.map_or_else(Ast::Error, reference_ast)
    }

    /// The entries of one row or column, which BYROW and BYCOL pass on.
    pub(super) fn line(&self, index: usize, by_row: bool) -> Self {
        let Extent { rows, columns } = self.size;
        let (size, first, step) = if by_row {
            (Extent { rows: 1, columns }, index * columns, 1)
        } else {
            (Extent { rows, columns: 1 }, index, columns)
        };
        let line = self.entries.iter().skip(first).step_by(step);

        Self {
            size,
            entries: line.take(size.cells()).copied().collect(),
        }
    }

    /// The entries that `INDEX(list,0,1)` or `TAKE(list,1)` picks, from what the same
    /// call gives for [`Self::places`].
    pub(super) fn chosen(&self, picked: Argument) -> Argument {
        let entry = |place: &Value| match place {
            Value::Number(number) => self.entries[*number as usize],
            Value::Error(error) => Err(*error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
        };
        match picked {
            Argument::Array(places) => Argument::References(Self {
                size: places.cells().size(),
                entries: places.written_out().iter().map(entry).collect(),
            }),
            Argument::Value(place) => entry(&place).map_or_else(Argument::error, |range| {
                Argument::Reference(Reference::Range(range))
            }),
            other @ (Argument::Reference(_) | Argument::References(_)) => other,
        }
    }

    pub(super) fn into_node(self) -> Ast {
        Ast::Array(Box::new(ArrayLiteral {
            columns: u32_from_usize(self.size.columns),
            values: self.values().written_out().into(),
            references: Some(self.entries),
        }))
    }
}

/// The arguments of `func` of which an array makes a list of references, when
/// `func` gives references at all: `(source, positions)`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other function returns values, or one of its arguments whole"
)]
fn listing_arguments(func: Func, arguments: &[Ast]) -> Option<(Option<&Ast>, &[Ast])> {
    match func {
        Func::Indirect => Some((None, arguments)),
        Func::Offset | Func::Take | Func::Drop | Func::TrimRange => {
            let (source, positions) = arguments.split_first()?;
            Some((Some(source), positions))
        }
        _ => None,
    }
}

/// The arguments of INDEX and XLOOKUP of which an array gives several values, though
/// one position gives a reference.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other function gives the same for one position and for several"
)]
fn value_positions(func: Func, arguments: &[Ast]) -> &[Ast] {
    match (func, arguments) {
        (Func::Index, [_, positions @ ..]) => positions,
        (Func::XLookup, [key, ..]) => std::slice::from_ref(key),
        _ => &[],
    }
}

/// Whether a call of `func` works out one reference for each entry of an array.
pub(super) fn lists_references(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    has_several_positions(func, arguments, shapes)
        && listing_arguments(func, arguments)
            .and_then(|(source, _)| source)
            .is_none_or(|start| can_be_reference(start, shapes.names()))
}

/// What INDEX picks from, when that may be a list of references.
fn picked_from<'a>(func: Func, arguments: &'a [Ast], shapes: Shapes<'_>) -> Option<&'a Ast> {
    let source = arguments.first().filter(|_| func == Func::Index)?;
    may_be_reference_list(source, shapes).then_some(source)
}

fn gives_several_values(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    value_positions(func, arguments)
        .iter()
        .any(|position| ast_produces_array(position, shapes))
}

/// Whether a call of `func` is INDEX of one entry of what may be a list of references.
pub(super) fn picks_reference(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    picked_from(func, arguments, shapes)
        .is_some_and(|source| can_be_reference(source, shapes.names()))
        && !gives_several_values(func, arguments, shapes)
}

/// Whether a call of `func` gives something for each entry of an array: references,
/// or the parts of an array, `TAKE({4,7;6,9},{1;2})`.
fn has_several_positions(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    listing_arguments(func, arguments).is_some_and(|(source, positions)| {
        source.is_some_and(|start| may_be_reference_list(start, shapes))
            || positions
                .iter()
                .any(|position| ast_produces_array(position, shapes))
    })
}

/// Whether `ast` may stand for a list of references, or for values in the place of
/// one, which a function that takes references refuses one by one:
/// `COUNTIF(INDEX(A1:A4,{4;1}),4)` is `#VALUE!` twice. `false` is certain.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is one reference, or gives values"
)]
pub(super) fn may_be_reference_list(ast: &Ast, shapes: Shapes<'_>) -> bool {
    let any = |arguments: &[Ast]| {
        arguments
            .iter()
            .any(|argument| may_be_reference_list(argument, shapes))
    };

    match ast {
        Ast::Array(constant) => constant.references.is_some(),
        Ast::LetSlot { expression, .. } => may_be_reference_list(expression, shapes),
        Ast::Parameter { depth, index, .. } => shapes.parameter_is_reference_list(*depth, *index),
        Ast::DefinedName(used, _) => shapes
            .names()
            .read(*used)
            .with_formula(|formula| may_be_reference_list(formula, shapes))
            .unwrap_or_default(),
        Ast::UnknownFunc(call) => call.name == LAMBDA_CALL && any(&call.args),
        Ast::Func(Func::Let | Func::If | Func::Ifs | Func::Switch | Func::Choose, arguments, _) => {
            any(arguments)
        }
        Ast::Func(func, arguments, _) => {
            has_several_positions(*func, arguments, shapes)
                || gives_several_values(*func, arguments, shapes)
                || picked_from(*func, arguments, shapes).is_some()
        }
        _ => false,
    }
}

/// [`may_be_reference_list`] as far as the tree decides it: [`Shape::Array`] for a
/// list, and [`Shape::Scalar`] for what is never one.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is one reference, or gives values"
)]
pub(super) fn reference_list_shape(ast: &Ast) -> Shape {
    match ast {
        Ast::Array(constant) if constant.references.is_some() => Shape::Array,
        Ast::LetSlot { expression, .. } => reference_list_shape(expression),
        Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::LetName { .. }
        | Ast::Parameter { .. }
        | Ast::UnknownFunc(_) => Shape::Dynamic,
        Ast::Func(Func::Let | Func::If | Func::Ifs | Func::Switch | Func::Choose, arguments, _) => {
            Shape::any(arguments.iter().map(reference_list_shape))
        }
        Ast::Func(func, arguments, _) => match listing_arguments(*func, arguments) {
            Some((source, positions)) => Shape::any(
                source
                    .map(reference_list_shape)
                    .into_iter()
                    .chain(positions.iter().map(node_shape)),
            ),
            None if *func == Func::Index => Shape::any(
                arguments
                    .first()
                    .map(reference_list_shape)
                    .into_iter()
                    .chain(value_positions(*func, arguments).iter().map(node_shape)),
            ),
            None => Shape::any(value_positions(*func, arguments).iter().map(node_shape)),
        },
        _ => Shape::Scalar,
    }
}

impl CellStore {
    /// What a call that [lists references](lists_references) gives: a list, or one
    /// reference when no position turns out to be an array.
    pub(super) fn listed_references(
        &self,
        call: ReferenceCall<'_>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        self.reference_entries(call, at, pass)
            .unwrap_or_else(Argument::error)
    }

    fn reference_entries(
        &self,
        call: ReferenceCall<'_>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Argument> {
        let ReferenceCall {
            func, arguments, ..
        } = call;
        let (operands, _) = self.lifted_operands(func, arguments, at, pass)?;
        let (rows, columns) = common_shape(&operands);
        let size = Extent { rows, columns };
        if size.cells() > SPILL_MAX_CELLS {
            return Err(FormulaError::Num);
        }

        let mut element = element_args(arguments, &operands);
        let mut entry = |row, column| {
            for (argument, operand) in element.iter_mut().zip(&operands) {
                let Some(held) = operand else {
                    continue;
                };
                // A one-element array would make a list of this entry.
                *argument = match held.values.shown_at(row, column) {
                    Value::Error(error) => Ast::Error(error),
                    Value::Blank => Ast::Num(0.0),
                    value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_)) => {
                        held.element_node(&value)
                    }
                };
            }
            let one = Ast::call(func, element.clone());
            self.eval_argument(&one, at.deeper(), pass)
        };
        let is_list = operands
            .iter()
            .flatten()
            .any(|operand| !matches!(operand.values, Operand::Scalar(_)));
        if !is_list {
            return Ok(entry(0, 0));
        }

        let entries = (0..rows)
            .flat_map(|row| (0..columns).map(move |column| (row, column)))
            .map(|(row, column)| match entry(row, column).into_reference()? {
                Reference::Range(range) => Ok(range),
                Reference::Union(_) => Err(FormulaError::Value),
            })
            .collect();

        Ok(Argument::References(ReferenceList { size, entries }))
    }

    /// The first cell of each reference.
    pub(super) fn first_cells(
        &self,
        list: &ReferenceList,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalMatrix {
        list.map(|range| {
            self.eval_at(
                EvalAt::new(range.sheet, at.depth + 1),
                usize_from_u32(range.row_start),
                usize_from_u32(range.col_start),
                pass,
            )
        })
    }

    /// The cell of each reference, `#VALUE!` for one to several cells.
    pub(super) fn lone_cells(
        &self,
        list: &ReferenceList,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalMatrix {
        list.map(|range| self.eval_one_cell(&Reference::Range(range), at.depth + 1, pass))
    }
}

/// Whether an argument of `func` that takes references may be a list of them.
pub(super) fn takes_reference_list(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    let lifted = lifted_args(func);
    arguments.iter().enumerate().any(|(index, argument)| {
        lifted.takes_reference(index) && may_be_reference_list(argument, shapes)
    })
}
