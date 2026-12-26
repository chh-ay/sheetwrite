//! Whether a part of a formula can give several values. Excel cuts such a part to one value where
//! only one is taken, unless the formula has the array mark.
//!
//! "No" needs a reason: a part that isn't known counts as several, as in Excel, which shows
//! `=@Double(A1)` for a function it can't look into. The rules for single functions were recorded
//! in Excel 16.0.20625.

use super::produces::{ast_produces_array, call_shape, Shapes};
use crate::calc::{Ast, Func, Shape, TableColumns};
use crate::eval::analysis::{LAMBDA_ID, REDUCE_ID};

/// Whether `ast` can give several values. Every kind of node is listed, so a new one has to be
/// decided here.
pub(crate) fn gives_several(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::InvalidRef
        | Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => false,
        Ast::UnresolvedStructured(reference) => {
            reference.brackets.rows.spans_rows()
                || !matches!(reference.brackets.columns, TableColumns::One(_))
        }
        Ast::Array(array) => array.values.len() > 1,
        Ast::Detached(reference) => gives_several(&reference.target, shapes),
        Ast::LetSlot { expression, .. } => gives_several(expression, shapes),
        Ast::DefinedName(_, is_array) => *is_array,
        Ast::Structured(reference) => reference.covers_many(),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            gives_several(left, shapes) || gives_several(right, shapes)
        }
        Ast::Neg(operand, _) | Ast::Pos(operand, _) | Ast::Percent(operand, _) => {
            gives_several(operand, shapes)
        }
        Ast::Chain(chain, _) => chain
            .operands()
            .any(|operand| gives_several(operand, shapes)),
        Ast::Func(func, arguments, _) => call_gives_several(ast, *func, arguments, shapes),
        // Also `A1:A1`, which Excel shows as `@A1:A1`.
        Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::Name(_)
        | Ast::SheetSpan(_)
        | Ast::UnknownFunc(_)
        | Ast::LetName { .. }
        | Ast::Parameter { .. } => true,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the engine declares the result of every other function; listing them would only repeat the registry"
)]
fn call_gives_several(call: &Ast, func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    match func {
        // The names of a LET stand for cells by now, see `NameUses`.
        Func::Let => arguments
            .last()
            .is_some_and(|result| gives_several(result, shapes)),
        // Excel says so even for `CHOOSE({1,2},A1,B1)`, whose choices are single cells.
        Func::If | Func::Choose | Func::IfError | Func::IfNa | Func::Hyperlink => arguments
            .iter()
            .any(|argument| gives_several(argument, shapes)),
        // `SWITCH(1,1,"a","c")` gets the array mark in Excel, and `REDUCE(…)` even if its LAMBDA
        // gives one number.
        Func::Ifs | Func::Switch | Func::Indirect | Func::Cell | Func::Analysis(REDUCE_ID) => true,
        Func::Row | Func::Column => arguments
            .iter()
            .any(|argument| gives_several(argument, shapes)),
        Func::Index => !index_gives_one_cell(arguments, shapes),
        Func::XLookup if looks_down_table_columns(arguments) => {
            let mut others = arguments.iter().take(1).chain(arguments.iter().skip(3));
            others.any(|argument| gives_several(argument, shapes))
        }
        Func::Offset => !matches!(arguments, [start, _, _] if !gives_several(start, shapes)),

        // A LAMBDA that isn't called. Excel saves `LAMBDA(x,x)` without the mark.
        Func::Analysis(LAMBDA_ID) => false,
        _ => {
            let is_open = call_shape(func, arguments) == Shape::Dynamic;
            ast_produces_array(call, shapes) || (is_open && arguments.iter().any(is_unknown))
        }
    }
}

const fn is_unknown(argument: &Ast) -> bool {
    matches!(
        argument,
        Ast::Name(_) | Ast::UnknownFunc(_) | Ast::SheetSpan(_)
    )
}

/// A table's column is one column wide, so it gives one cell for each value looked up, whatever
/// table it is. The ranges of the tables aren't known here.
fn looks_down_table_columns(arguments: &[Ast]) -> bool {
    let is_column = |area: &Ast| {
        matches!(
            area,
            Ast::UnresolvedStructured(reference)
                if matches!(reference.brackets.columns, TableColumns::One(_))
        )
    };

    matches!(arguments, [_, list, returned, ..] if is_column(list) && is_column(returned))
}

/// Whether INDEX names one cell of a range. A row or column of 0 is all of them, and a cell can
/// hold a 0, so only a number and a MATCH, which never gives 0, are sure.
fn index_gives_one_cell(arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    let is_cells = |area: &Ast| {
        written_extent(area).is_some()
            || matches!(
                area,
                Ast::Func(Func::TrimRef(_) | Func::Union, ..)
                    | Ast::Structured(_)
                    | Ast::UnresolvedStructured(_)
            )
    };
    match arguments {
        [area, position] => is_cells(area) && is_one_position(position, shapes),
        [area, row, column] | [area, row, column, _] => {
            is_cells(area) && is_one_position(row, shapes) && is_one_position(column, shapes)
        }
        _ => false,
    }
}

fn is_one_position(position: &Ast, shapes: Shapes<'_>) -> bool {
    if let Ast::Num(number) = position {
        return number.trunc() != 0.0;
    }
    matches!(position, Ast::Func(Func::Match | Func::XMatch, ..))
        && !gives_several(position, shapes)
}

/// The rows and columns of a written range or cell. `None` for anything else.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "no other node is a written range"
)]
pub(crate) fn written_extent(area: &Ast) -> Option<(u32, u32)> {
    match area {
        Ast::Range(row_start, col_start, row_end, col_end, _)
        | Ast::AbsRange(_, row_start, col_start, row_end, col_end, _) => {
            Some((row_end - row_start + 1, col_end - col_start + 1))
        }
        Ast::Cell(..) | Ast::AbsCell(..) => Some((1, 1)),
        Ast::Detached(reference) => written_extent(&reference.target),
        _ => None,
    }
}
