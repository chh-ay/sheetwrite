//! Whether an expression evaluates to an array, and the shape its tree
//! decides, before anything is evaluated: the checks every argument and
//! every spill decision start from.

use crate::calc::{Ast, Func, Shape};

use crate::eval::index::index_selects_whole_axis;
use crate::eval::matrix::range_from_ast;

pub(crate) use crate::eval::analysis::lambda::Shapes;

/// Whether `ast` evaluates to an array. A LAMBDA parameter's shape comes
/// from `shapes`: [`Shapes::top`] outside every call. A value, a cell or a
/// written range, what most arguments are, is decided inline; every other
/// node takes [`node_produces_array`].
#[inline]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node takes the full walk; listing them here would only repeat it"
)]
pub(crate) fn ast_produces_array(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Num(_) | Ast::Str(_) | Ast::Bool(_) | Ast::Cell(..) | Ast::AbsCell(..) => false,
        Ast::Range(..) | Ast::AbsRange(..) => true,
        _ => node_produces_array(ast, shapes),
    }
}

/// [`ast_produces_array`] for the hot argument checks: `shapes` is built only
/// when the node can't answer alone, because it writes a frame to the stack.
#[inline]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node takes the full walk; listing them here would only repeat it"
)]
pub(crate) fn produces_array_with<'a>(ast: &Ast, shapes: impl FnOnce() -> Shapes<'a>) -> bool {
    match ast {
        Ast::Num(_) | Ast::Str(_) | Ast::Bool(_) | Ast::Cell(..) | Ast::AbsCell(..) => false,
        Ast::Range(..) | Ast::AbsRange(..) => true,
        Ast::Func(_, _, shape)
        | Ast::Bin(_, _, _, shape)
        | Ast::Cmp(_, _, _, shape)
        | Ast::Neg(_, shape)
        | Ast::Pos(_, shape)
        | Ast::Percent(_, shape)
            if shape.get() != Shape::Dynamic =>
        {
            shape.get() == Shape::Array
        }
        _ => node_produces_array(ast, shapes()),
    }
}

/// [`ast_produces_array`] of any other node. A call or operator whose
/// [`Shape`] was decided when it was built answers without a walk; the
/// rest are decided here.
#[expect(clippy::wildcard_enum_match_arm, reason = "no other node is an array")]
fn node_produces_array(ast: &Ast, _shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Func(_, _, shape)
        | Ast::Bin(_, _, _, shape)
        | Ast::Cmp(_, _, _, shape)
        | Ast::Neg(_, shape)
        | Ast::Pos(_, shape)
        | Ast::Percent(_, shape)
            if shape.get() != Shape::Dynamic =>
        {
            shape.get() == Shape::Array
        }
        Ast::Func(
            Func::AnchorArray
            | Func::Offset
            | Func::Indirect
            | Func::RangeOp
            | Func::TrimRef(_)
            | Func::Intersect
            | Func::Filter
            | Func::Sort
            | Func::Unique
            | Func::Transpose
            | Func::Sequence
            | Func::Take
            | Func::Drop
            | Func::ChooseCols
            | Func::ChooseRows
            | Func::TrimRange,
            ..,
        )
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::Array(_) => true,
        // LAMBDA parameters, calls and the analysis functions whose shape is
        // decided when asked take one call out of line.
        Ast::Parameter { .. } | Ast::UnknownFunc(_) | Ast::Func(Func::Analysis(_), ..) => {
            analysis_produces_array_family(ast, _shapes)
        }
        Ast::DefinedName(_, produces_array) => *produces_array,
        Ast::Structured(reference) => reference.row_start != reference.row_end,
        Ast::LetSlot { expression, .. } => ast_produces_array(expression, _shapes),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            ast_produces_array(left, _shapes) || ast_produces_array(right, _shapes)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
            ast_produces_array(inner, _shapes)
        }
        Ast::Func(Func::Let, arguments, _) => arguments
            .iter()
            .any(|argument| ast_produces_array(argument, _shapes)),
        Ast::Func(Func::Index, arguments, _) => index_selects_whole_axis(arguments),
        Ast::Func(func @ Func::XLookup, arguments, _) => {
            xlookup_returns_array(arguments, _shapes)
                || crate::eval::lift::lifts(*func, arguments, _shapes)
        }
        Ast::Func(Func::FormulaText | Func::IsFormula, arguments, _) => arguments
            .first()
            .is_some_and(|reference| ast_produces_array(first_area(reference), _shapes)),
        // A selecting argument that is an array lifts the call; an array in
        // another argument is what the call can return.
        Ast::Func(
            Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Choose,
            arguments,
            _,
        ) => arguments
            .iter()
            .any(|argument| ast_produces_array(argument, _shapes)),
        // A function that takes one value, given an array there.
        Ast::Func(func, arguments, _) => crate::eval::lift::lifts(*func, arguments, _shapes),
        _ => false,
    }
}

/// Out of line, so the checks of built-in calls stay small; the name's suffix
/// keeps wasm-opt from inlining it back.
#[inline(never)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only LAMBDA parameters, calls of a name and analysis calls reach here"
)]
fn analysis_produces_array_family(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Parameter { depth, index, .. } => shapes.parameter_is_array(*depth, *index),
        Ast::UnknownFunc(call) if call.name == crate::eval::analysis::lambda::CALL => {
            crate::eval::analysis::lambda::produces_array(
                crate::eval::analysis::lambda::Invocation::Call,
                &call.args,
                shapes,
            )
        }
        Ast::Func(func @ Func::Analysis(id), arguments, _) => {
            crate::eval::analysis::array_hooks(*id, arguments, shapes).is_some()
                || crate::eval::lift::lifts(*func, arguments, shapes)
        }
        _ => false,
    }
}

/// The [`Shape`] of `ast` as far as the tree decides it: the shape a call or
/// operator was built with, and for any other node the one its kind gives.
/// A node that binding or a rewrite can still turn into an array (a name, a
/// structured or detached reference, a LET name, a LAMBDA parameter, an
/// unknown call) is [`Shape::Dynamic`].
pub(crate) fn node_shape(ast: &Ast) -> Shape {
    match ast {
        Ast::Range(..) | Ast::AbsRange(..) | Ast::Array(_) => Shape::Array,
        Ast::Func(_, _, shape)
        | Ast::Bin(_, _, _, shape)
        | Ast::Cmp(_, _, _, shape)
        | Ast::Neg(_, shape)
        | Ast::Pos(_, shape)
        | Ast::Percent(_, shape) => shape.get(),
        Ast::LetSlot { expression, .. } => node_shape(expression),
        Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::SheetRange(_)
        | Ast::SheetSpan(_)
        | Ast::UnknownFunc(_)
        | Ast::LetName { .. }
        | Ast::Parameter { .. } => Shape::Dynamic,
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::SheetCell(_)
        | Ast::InvalidRef
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => Shape::Scalar,
    }
}

/// The first area of a union, or `reference` itself.
pub(in crate::eval) fn first_area(reference: &Ast) -> &Ast {
    if let Ast::Func(Func::Union, areas, _) = reference {
        areas.first().map_or(reference, first_area)
    } else {
        reference
    }
}

pub(in crate::eval) fn static_integer(ast: Option<&Ast>) -> Option<i64> {
    match ast? {
        Ast::Num(value)
            if value.is_finite() && *value >= i64::MIN as f64 && *value <= i64::MAX as f64 =>
        {
            Some(value.trunc() as i64)
        }
        Ast::Neg(inner, _) => static_integer(Some(inner)).and_then(i64::checked_neg),
        Ast::Pos(inner, _) => static_integer(Some(inner)),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Percent(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => None,
    }
}

/// The [`Shape`] of a call of `func` with `args`, decided once when the call
/// is built ([`Ast::call`]). It follows `node_produces_array` arm by arm:
/// OFFSET, INDIRECT, `A1#` and a family with array hooks are decided when
/// asked, the array functions are arrays, LET and the branch functions are
/// arrays when an argument is, INDEX when it selects a whole row or column,
/// XLOOKUP when it can return several cells or its fourth argument is an array,
/// and every other function when an argument that takes one value is.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other function's shape comes from its arguments; listing them all would only repeat the registry"
)]
pub(crate) fn call_shape(func: Func, arguments: &[Ast]) -> Shape {
    match func {
        Func::AnchorArray | Func::Offset | Func::Indirect | Func::RangeOp | Func::TrimRef(_) => {
            Shape::Dynamic
        }
        Func::Analysis(id) if crate::eval::analysis::family(id).array.is_some() => Shape::Dynamic,
        Func::Intersect
        | Func::Filter
        | Func::Sort
        | Func::Unique
        | Func::Transpose
        | Func::Sequence
        | Func::Take
        | Func::Drop
        | Func::ChooseCols
        | Func::ChooseRows
        | Func::TrimRange => Shape::Array,
        Func::Let
        | Func::If
        | Func::IfError
        | Func::IfNa
        | Func::Ifs
        | Func::Switch
        | Func::Choose => Shape::any(arguments.iter().map(node_shape)),
        Func::Index if index_selects_whole_axis(arguments) => Shape::Array,
        Func::Index => Shape::Scalar,
        Func::XLookup => Shape::any([value_args_shape(func, arguments), xlookup_shape(arguments)]),
        // One result for each cell of the reference, or of a union's first
        // area.
        Func::FormulaText | Func::IsFormula => arguments
            .first()
            .map_or(Shape::Scalar, |reference| node_shape(first_area(reference))),
        _ => value_args_shape(func, arguments),
    }
}

/// An array when an argument of `func` that takes one value is.
fn value_args_shape(func: Func, arguments: &[Ast]) -> Shape {
    let value_args = crate::calc::value_args(func);
    Shape::any(
        arguments
            .iter()
            .enumerate()
            .filter(|&(index, _)| value_args.takes(index))
            .map(|(_, argument)| node_shape(argument)),
    )
}

#[derive(Clone, Copy)]
struct Size {
    rows: usize,
    columns: usize,
}

impl Size {
    /// The size of `ast` when the tree tells it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "any other node that isn't one value has a size only after binding or evaluation"
    )]
    fn written(ast: &Ast) -> Option<Self> {
        match ast {
            Ast::Range(row_start, column_start, row_end, column_end, _)
            | Ast::AbsRange(_, row_start, column_start, row_end, column_end, _) => Some(Self {
                rows: row_start.abs_diff(*row_end) as usize + 1,
                columns: column_start.abs_diff(*column_end) as usize + 1,
            }),
            Ast::Array(literal) => Some(Self {
                rows: literal
                    .values
                    .len()
                    .div_ceil(literal.columns.max(1) as usize),
                columns: literal.columns as usize,
            }),
            _ => (node_shape(ast) == Shape::Scalar).then_some(Self {
                rows: 1,
                columns: 1,
            }),
        }
    }
}

/// Whether XLOOKUP gives one cell of `returned` for a key in `list`: a column
/// beside a column, or a row under a row. A list of one cell returns all of
/// `returned`.
const fn gives_one_cell(list: Size, returned: Size) -> bool {
    let is_beside = list.rows > 1 && list.columns == 1 && returned.columns == 1;
    let is_under = list.columns > 1 && list.rows == 1 && returned.rows == 1;
    is_beside || is_under || (returned.rows == 1 && returned.columns == 1)
}

/// The [`Shape`] of an XLOOKUP call apart from its key: an array when its
/// return range can give several cells, or its fourth argument is an array.
fn xlookup_shape(arguments: &[Ast]) -> Shape {
    let [_, list, returned, optional @ ..] = arguments else {
        return Shape::Scalar;
    };

    let returned_shape = match (Size::written(list), Size::written(returned)) {
        (Some(list_size), Some(returned_size)) if gives_one_cell(list_size, returned_size) => {
            Shape::Scalar
        }
        (Some(_), Some(_)) => Shape::Array,
        _ if [list, returned]
            .iter()
            .any(|argument| node_shape(argument) == Shape::Dynamic) =>
        {
            Shape::Dynamic
        }
        _ => Shape::Array,
    };
    let fallback_shape = optional.first().map_or(Shape::Scalar, node_shape);

    Shape::any([returned_shape, fallback_shape])
}

/// [`xlookup_shape`] once names and table columns are known.
pub(in crate::eval) fn xlookup_returns_array(arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    let [_, list, returned, optional @ ..] = arguments else {
        return false;
    };

    let size = |argument| {
        Size::written(argument).or_else(|| {
            range_from_ast(argument, shapes.names()).map(|range| Size {
                rows: (range.row_end - range.row_start) as usize + 1,
                columns: (range.col_end - range.col_start) as usize + 1,
            })
        })
    };
    let is_one_cell = size(list)
        .zip(size(returned))
        .is_some_and(|(list_size, returned_size)| gives_one_cell(list_size, returned_size));

    !is_one_cell
        || optional
            .first()
            .is_some_and(|fallback| ast_produces_array(fallback, shapes))
}
