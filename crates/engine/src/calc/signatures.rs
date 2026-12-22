//! The argument counts Excel takes for each built-in function, and the
//! arguments where it refuses a value. Excel refuses such a formula when it
//! is entered and removes it from a workbook it opens, so the parser refuses
//! it too: a call with too few or too many arguments, an incomplete pair
//! (`=COUNTIFS(A1:A9)`), or a value where a reference must be
//! (`=COUNTIF(1,1)`, `=ROW({1})`). The table comes from the formula contract
//! inventory, which formula help reads for typed entry:
//! `bun scripts/formula-signatures.ts` writes `signature_table.rs`, and lint
//! fails when it is stale.

use super::*;
use crate::convert::rem_floor;

/// No index: no repeating argument.
const NO_INDEX: u8 = u8::MAX;
/// `max` of a function whose arguments repeat without a limit of their own.
const UNBOUNDED: u8 = u8::MAX;
/// The functions whose result can be a reference, so Excel takes a call of
/// one where an argument must be a reference, with the reference operators'
/// own calls. Verified in Excel 16.0.20625 for every argument the signature
/// table marks, COUNTIF's range, DSUM's database and OFFSET's reference
/// among them: calls of these are taken, and calls of SUM, SEQUENCE,
/// IFERROR, IFNA, FILTER, SORT, UNIQUE, CHOOSEROWS, VSTACK, EXPAND, MAP,
/// SCAN, VLOOKUP, LOOKUP and HYPERLINK are refused. The range operator and
/// the trim references are references too (`=COUNTIF(A1:A2:A3,">1")`,
/// `=COUNTIF(C1:.C8,">1")`). Sorted, for a binary search.
const REFERENCE_RESULTS: [&str; 22] = [
    "ANCHORARRAY",
    "CHOOSE",
    "DROP",
    "IF",
    "IFS",
    "INDEX",
    "INDIRECT",
    "INTERSECT",
    "LAMBDA",
    "LET",
    "OFFSET",
    "RANGE",
    "REDUCE",
    "SINGLE",
    "SWITCH",
    "TAKE",
    "TRIMRANGE",
    "UNION",
    "XLOOKUP",
    "_TRO_ALL",
    "_TRO_LEADING",
    "_TRO_TRAILING",
];

/// The functions, sorted, that refuse an empty argument for a list of values:
/// `=SLOPE(,B1:B6)` is `#VALUE!`. CORREL, COVARIANCE and MODE read their lists
/// themselves and check it there (`has_lone_empty_value`).
const LIST_VALUES_NEEDED: &[&str] = &[
    "CHISQ.TEST",
    "CHITEST",
    "F.TEST",
    "FORECAST",
    "FORECAST.ETS",
    "FORECAST.ETS.CONFINT",
    "FORECAST.ETS.SEASONALITY",
    "FORECAST.ETS.STAT",
    "FORECAST.LINEAR",
    "FTEST",
    "INTERCEPT",
    "IRR",
    "MIRR",
    "PEARSON",
    "PROB",
    "RSQ",
    "SLOPE",
    "STEYX",
    "SUMX2MY2",
    "SUMX2PY2",
    "SUMXMY2",
    "T.TEST",
    "TTEST",
];

/// A function's name, and the indexes of arguments of it.
type ArgumentsOf = (&'static str, &'static [u8]);

/// The functions, sorted, that read an empty argument as one left out, and at
/// which indexes: `=CEILING.MATH(-7.3,)` rounds to a multiple of 1, not of 0.
/// The functions that return arrays read their options so too, through
/// `optional_ast`.
const LEFT_OUT_WHEN_EMPTY: &[ArgumentsOf] = &[
    ("ACCRINT", &[4]),
    ("ACCRINTM", &[3]),
    ("BETA.DIST", &[4, 5]),
    ("BETA.INV", &[3, 4]),
    ("BETADIST", &[3, 4]),
    ("BETAINV", &[3, 4]),
    ("BINOM.DIST.RANGE", &[3]),
    ("CEILING.MATH", &[1, 2]),
    ("CEILING.PRECISE", &[1]),
    ("FLOOR.MATH", &[1, 2]),
    ("FLOOR.PRECISE", &[1]),
    ("FORECAST.ETS", &[3, 4, 5]),
    ("FORECAST.ETS.CONFINT", &[3, 4, 5, 6]),
    ("FORECAST.ETS.SEASONALITY", &[2, 3]),
    ("FORECAST.ETS.STAT", &[3, 4, 5]),
    ("ISO.CEILING", &[1]),
    ("PERCENTRANK", &[2]),
    ("PERCENTRANK.EXC", &[2]),
    ("PERCENTRANK.INC", &[2]),
    ("PROB", &[3]),
    ("TEXTJOIN", &[1]),
];

/// The arguments one built-in function takes, as Excel checks them at entry.
#[derive(Clone, Copy, Debug)]
pub(super) struct Signature {
    min: u8,
    /// Most arguments, or [`UNBOUNDED`].
    max: u8,
    /// For arguments that come in complete pairs: the count of the other
    /// arguments, which the argument count minus it must leave even.
    pairs_offset: Option<u8>,
    /// Bit `i` set: argument `i`, before the repeating one, refuses a value.
    fixed_references: u32,
    /// Index of the repeating argument, or [`NO_INDEX`].
    repeat_from: u8,
    /// Arguments in one repetition: 2 for a pair, else 1.
    repeat_width: u8,
    /// Bit `j` set: argument `j` of each repetition refuses a value.
    repeat_references: u8,
}

include!("signature_table.rs");

/// How the registered upper-case name `registered` sorts against the
/// upper-case `name`, as `registered_name_cmp` sorts them, at compile time.
const fn name_order(registered: &[u8], name: &[u8]) -> Ordering {
    if registered.len() != name.len() {
        return if registered.len() < name.len() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    let mut at = 0;
    while at < registered.len() {
        if registered[at] != name[at] {
            return if registered[at] < name[at] {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        at += 1;
    }
    Ordering::Equal
}

/// The index in `PROFILES` of the shape of the function spelled `name`, upper
/// case; 0, which checks nothing, for a name the inventory does not list.
/// Only constants call it, so the names never ship.
pub(crate) const fn profile_of(name: &str) -> u8 {
    let mut low = 0;
    let mut high = PROFILE_BY_NAME.len();
    while low < high {
        let middle = low + ((high - low) >> 1);
        let (registered, profile) = PROFILE_BY_NAME[middle];
        match name_order(registered.as_bytes(), name.as_bytes()) {
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
            Ordering::Equal => return profile,
        }
    }
    0
}

impl Signature {
    fn refuses_value(self, index: usize) -> bool {
        let repeat_from = usize::from(self.repeat_from);
        if self.repeat_from == NO_INDEX || index < repeat_from {
            return index < 32 && self.fixed_references & (1 << index) != 0;
        }
        let offset = rem_floor(index - repeat_from, usize::from(self.repeat_width.max(1)));
        self.repeat_references & (1 << offset) != 0
    }
}

/// Whether `ast` can never be a reference, so Excel refuses it where an
/// argument must be one: a constant, an array constant, an argument left
/// empty (`=COUNTIF(,4)`), an arithmetic, text
/// or comparison operator, even on references (`A1:A3+0`), or a call of a
/// function whose result is never a reference (`SEQUENCE(3)`). References,
/// names, the reference operators and calls of [`REFERENCE_RESULTS`] may be.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is a reference, a name or a call whose result is not known"
)]
pub(super) fn cannot_be_reference(ast: &Ast) -> bool {
    match ast {
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Array(_)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::Bin(..)
        | Ast::Cmp(..) => true,
        Ast::Func(func, _, _) => REFERENCE_RESULTS.binary_search(&func_name(*func)).is_err(),
        _ => false,
    }
}

/// Whether `func` refuses an empty argument where it takes a list of values.
pub(crate) fn needs_list_values(func: Func) -> bool {
    LIST_VALUES_NEEDED.binary_search(&func_name(func)).is_ok()
}

/// Whether `func` reads the argument at `index` as left out when it is empty.
pub(crate) fn is_left_out_when_empty(func: Func, index: usize) -> bool {
    let name = func_name(func);
    LEFT_OUT_WHEN_EMPTY
        .binary_search_by_key(&name, |(function, _)| function)
        .is_ok_and(|at| {
            LEFT_OUT_WHEN_EMPTY[at]
                .1
                .iter()
                .any(|&position| usize::from(position) == index)
        })
}

/// Whether a call of the built-in function `func` must have the argument at
/// `index`.
pub(crate) fn is_required_argument(func: Func, index: usize) -> bool {
    PROFILES
        .get(usize::from(func_profile(func)))
        .is_some_and(|signature| index < usize::from(signature.min))
}

/// Why Excel refuses a call of the built-in function `func` with
/// `arguments` when it is entered; `None` when it takes the call or `func`
/// has no shape.
pub(super) fn entry_refusal(func: Func, arguments: &[Ast]) -> Option<String> {
    let profile = func_profile(func);
    if profile == 0 {
        return None;
    }
    let signature = PROFILES.get(usize::from(profile))?;
    let count = arguments.len();
    let pairs_broken = signature.pairs_offset.is_some_and(|offset| {
        count >= usize::from(offset) && rem_floor(count - usize::from(offset), 2) != 0
    });
    let too_many = signature.max != UNBOUNDED && count > usize::from(signature.max);
    let value_at = arguments
        .iter()
        .enumerate()
        .position(|(position, argument)| {
            signature.refuses_value(position) && cannot_be_reference(argument)
        });
    if count >= usize::from(signature.min) && !too_many && !pairs_broken && value_at.is_none() {
        return None;
    }
    Some(refusal_message(
        func_name(func),
        *signature,
        count,
        value_at.and_then(|position| arguments.get(position)),
    ))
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
    let lambda = func == Func::Analysis(crate::eval::analysis::LAMBDA_ID);
    let step = if func == Func::Let {
        2
    } else if lambda {
        1
    } else {
        return None;
    };
    let (_, names) = arguments.split_last()?;
    names
        .iter()
        .step_by(step)
        .any(|name| matches!(name, Ast::Cell(row, column, flags) if refused_as_name(*row, *column, *flags)))
        .then(|| format!("{} needs a name here, not a cell reference.", func_name(func)))
}

/// The message of a refused call, built only once the call is refused.
#[cold]
#[inline(never)]
fn refusal_message(name: &str, signature: Signature, count: usize, value: Option<&Ast>) -> String {
    let plural = |count: u8| if count == 1 { "argument" } else { "arguments" };
    if count < usize::from(signature.min) {
        format!(
            "{name} needs at least {} {}.",
            signature.min,
            plural(signature.min)
        )
    } else if signature.max != UNBOUNDED && count > usize::from(signature.max) {
        format!(
            "{name} takes at most {} {}.",
            signature.max,
            plural(signature.max)
        )
    } else if let Some(argument) = value {
        let given = if matches!(argument, Ast::Missing) {
            "an empty argument"
        } else {
            "a value"
        };
        format!("{name} needs a reference here, such as A1:A10, not {given}.")
    } else {
        format!("{name} takes its last arguments in pairs.")
    }
}
