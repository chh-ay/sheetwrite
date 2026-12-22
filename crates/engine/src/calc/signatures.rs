//! Which calls Excel refuses when they are entered: too few or too many
//! arguments, an incomplete pair (`=COUNTIFS(A1:A9)`), or a value where a
//! reference must be (`=COUNTIF(1,1)`). It also removes such a formula from a
//! workbook it opens.

use super::*;
use crate::convert::rem_floor;

/// Whether `ast` can never be a reference: a value, an operator's result, even
/// of references (`A1:A3+0`), or a call that never gives one.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is a reference, a name or a call whose result is not known"
)]
pub(super) const fn cannot_be_reference(ast: &Ast) -> bool {
    match ast {
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Array(_)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Bin(..)
        | Ast::Cmp(..) => true,
        Ast::Func(func, _, _) => !func.behaviour().may_be_reference,
        _ => false,
    }
}

enum Refusal {
    TooFew(usize),
    TooMany(usize),
    NeedsReference,
    HalfPair,
}

/// Why Excel refuses a call of `func` with `arguments` when it is entered.
pub(super) fn entry_refusal(func: Func, arguments: &[Ast]) -> Option<String> {
    let Declaration {
        spelling,
        arguments: declared,
        ..
    } = func.declaration();
    if matches!(spelling, Spelling::Operator) {
        return None;
    }
    let count = arguments.len();
    let least = declared.required.len();
    let most = least + declared.optional.len();
    let refusal = if count < least {
        Refusal::TooFew(least)
    } else if count > most && declared.repeated == Repeated::Never {
        Refusal::TooMany(most)
    } else if arguments.iter().enumerate().any(|(index, argument)| {
        declared.at(index).refuses_value() && cannot_be_reference(argument)
    }) {
        Refusal::NeedsReference
    } else if matches!(declared.repeated, Repeated::Complete(list)
        if count > most && rem_floor(count - most, list.len()) != 0)
    {
        Refusal::HalfPair
    } else {
        return None;
    };

    Some(refusal_message(func.name(), &refusal))
}

/// The column of `C`, the R1C1 column marker, read as A1 letters.
const COLUMN_C: u32 = 2;
/// The column of `R`, the R1C1 row marker, read as A1 letters.
const COLUMN_R: u32 = 17;
/// The column of `RC`, a relative row and a column number, read as A1 letters.
const COLUMN_RC: u32 = 18 * 26 + 2;

/// Whether Excel takes the cell reference written as a LET or LAMBDA name
/// for a reference and so refuses it: one with a `$`, or one that reads as
/// an R1C1 reference inside the sheet (`C1`, `R5`, `RC1`). Other A1-like
/// text, such as `A1` or `R1C1`, is a name to Excel.
const fn refused_as_name(row: u32, column: u32, flags: RefFlags) -> bool {
    let number = row + 1;
    flags.row_abs()
        || flags.col_abs()
        || column == COLUMN_R
        || ((column == COLUMN_C || column == COLUMN_RC) && number <= SHEET_COLS)
}

/// Why Excel refuses a LET or LAMBDA call when it is entered because one of
/// its names reads as a reference (see [`refused_as_name`]); `None` for any
/// other call. Verified in Excel 16.0.20625: `=LET(C1,1,2)` is refused,
/// `=LET(A1,1,2)` and `=LET(R1C1,1,2)` are taken.
pub(super) fn binding_name_refusal(func: Func, arguments: &[Ast]) -> Option<String> {
    let step = if func == Func::Let {
        2
    } else if func == Func::LAMBDA {
        1
    } else {
        return None;
    };
    let (_, names) = arguments.split_last()?;
    names
        .iter()
        .step_by(step)
        .any(|name| matches!(name, Ast::Cell(row, column, flags) if refused_as_name(*row, *column, *flags)))
        .then(|| format!("{} needs a name here, not a cell reference.", func.name()))
}

#[cold]
#[inline(never)]
fn refusal_message(name: &str, refusal: &Refusal) -> String {
    let arguments = |count: usize| {
        let noun = if count == 1 { "argument" } else { "arguments" };
        format!("{count} {noun}")
    };

    match refusal {
        Refusal::TooFew(least) => format!("{name} needs at least {}.", arguments(*least)),
        Refusal::TooMany(most) => format!("{name} takes at most {}.", arguments(*most)),
        Refusal::NeedsReference => {
            format!("{name} needs a reference here, such as A1:A10, not a value.")
        }
        Refusal::HalfPair => format!("{name} takes its last arguments in pairs."),
    }
}
