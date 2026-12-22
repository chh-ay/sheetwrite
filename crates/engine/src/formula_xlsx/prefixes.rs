//! The prefixes XLSX puts on function and parameter names: `_xlfn.` and
//! `_xlws.` before a future function, `_xlpm.` before a LET or LAMBDA name,
//! and `_xleta.` before a function passed by its name.

use crate::calc::{parse_a1, Func, Spelling, Tok};
use crate::formula_tokens::Spanned;

/// Future functions (MS-XLSX 2.2.3) that the engine doesn't have.
const FUTURE_FUNCTIONS_WITHOUT_CODE: &[&str] = &[
    "ANCHORARRAY",
    "FIELDVALUE",
    "PQSOURCE",
    "PYTHON_STR",
    "PYTHON_TYPE",
    "PYTHON_TYPENAME",
    "QUERYSTRING",
    "WEBSERVICE",
];

pub(super) fn strip_prefix(name: &str) -> &str {
    let mut bare = name;
    for prefix in ["_xlfn.", "_xlws.", "_xlpm.", "_xleta."] {
        if bare
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            bare = &bare[prefix.len()..];
        }
    }
    bare
}

/// Whether the name at token `index`, `bare` without its prefixes, passes a
/// built-in function as an argument, as `SUM` in `GROUPBY(A1:A9,B1:B9,SUM)`
/// or `MAP(A1:A3,ABS)`: a whole argument that names a function and is no
/// cell reference (`LOG10` is a cell) and no logical value.
pub(super) fn is_eta_lambda(tokens: &[Spanned<'_>], index: usize, bare: &str) -> bool {
    let opens = index.checked_sub(1).is_some_and(|previous| {
        matches!(
            tokens[previous].tok,
            Ok(Tok::LParen | Tok::Comma | Tok::Semicolon)
        )
    });
    let closes = matches!(
        tokens.get(index + 1).map(|token| &token.tok),
        Some(Ok(Tok::RParen | Tok::Comma | Tok::Semicolon))
    );
    opens
        && closes
        && !bare.eq_ignore_ascii_case("TRUE")
        && !bare.eq_ignore_ascii_case("FALSE")
        && parse_a1(bare).is_none()
        && Func::named(bare).is_some()
}

/// The prefix of a call of the function `bare` in an XLSX file.
pub(super) fn future_prefix(bare: &str) -> &'static str {
    const WORKSHEET: &str = "_xlfn._xlws.";
    const FUTURE: &str = "_xlfn.";
    let is_one_of = |names: &[&str]| names.iter().any(|name| name.eq_ignore_ascii_case(bare));

    match Func::named(bare).map(|func| func.declaration().spelling) {
        Some(Spelling::Name | Spelling::Operator) => "",
        Some(Spelling::Future) => FUTURE,
        Some(Spelling::FutureWorksheet) => WORKSHEET,
        None if is_one_of(&["PY"]) => WORKSHEET,
        None if is_one_of(FUTURE_FUNCTIONS_WITHOUT_CODE) => FUTURE,
        None => "",
    }
}
