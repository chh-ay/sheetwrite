//! The prefixes XLSX puts on function and parameter names: `_xlfn.` and
//! `_xlws.` before a future function, `_xlpm.` before a LET or LAMBDA name,
//! and `_xleta.` before a function passed by its name.

use crate::formula::lookup_func;
use crate::formula::parse_a1;
use crate::formula::Tok;
use crate::formula_help::Spanned;

// MS-XLSX §2.2.3 and §2.2.2 extend ISO/IEC 29500-1 §18.17.2.4:
// future functions use `_xlfn.`, worksheet-only functions also use `_xlws.`,
// and LET bindings and LAMBDA parameters use `_xlpm.` (parameter-name). A
// function passed by its name, an eta-reduced LAMBDA such as `SUM` in
// `GROUPBY(A1:A9,B1:B9,SUM)`, is `_xleta.SUM`: without the prefix Excel reads
// a defined name and shows `#NAME?`.
// https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/5d1b6d44-6fc1-4ecd-8fef-0b27406cc2bf
// https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/3d025add-118d-4413-9856-ab65712ec1b0
const FUTURE_FUNCTIONS: &[&str] = &[
    "ACOT",
    "ACOTH",
    "AGGREGATE",
    "ANCHORARRAY",
    "ARABIC",
    "ARRAYTOTEXT",
    "BASE",
    "BETA.DIST",
    "BETA.INV",
    "BINOM.DIST",
    "BINOM.DIST.RANGE",
    "BINOM.INV",
    "BITAND",
    "BITLSHIFT",
    "BITOR",
    "BITRSHIFT",
    "BITXOR",
    "BYCOL",
    "BYROW",
    "CEILING.MATH",
    "CEILING.PRECISE",
    "CHISQ.DIST",
    "CHISQ.DIST.RT",
    "CHISQ.INV",
    "CHISQ.INV.RT",
    "CHISQ.TEST",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "COMBINA",
    "CONCAT",
    "CONFIDENCE.NORM",
    "CONFIDENCE.T",
    "COT",
    "COTH",
    "COVARIANCE.P",
    "COVARIANCE.S",
    "CSC",
    "CSCH",
    "DAYS",
    "DECIMAL",
    "DROP",
    "ENCODEURL",
    "ERF.PRECISE",
    "ERFC.PRECISE",
    "EXPAND",
    "EXPON.DIST",
    "F.DIST",
    "F.DIST.RT",
    "F.INV",
    "F.INV.RT",
    "F.TEST",
    "FIELDVALUE",
    "FILTERXML",
    "FLOOR.MATH",
    "FLOOR.PRECISE",
    "FORECAST.ETS",
    "FORECAST.ETS.CONFINT",
    "FORECAST.ETS.SEASONALITY",
    "FORECAST.ETS.STAT",
    "FORECAST.LINEAR",
    "FORMULATEXT",
    "GAMMA",
    "GAMMA.DIST",
    "GAMMA.INV",
    "GAMMALN.PRECISE",
    "GAUSS",
    "GROUPBY",
    "HSTACK",
    "HYPGEOM.DIST",
    "IFNA",
    "IFS",
    "IMCOSH",
    "IMCOT",
    "IMCSC",
    "IMCSCH",
    "IMSEC",
    "IMSECH",
    "IMSINH",
    "IMTAN",
    "ISFORMULA",
    "ISOMITTED",
    "ISOWEEKNUM",
    "LAMBDA",
    "LET",
    "LOGNORM.DIST",
    "LOGNORM.INV",
    "MAKEARRAY",
    "MAP",
    "MAXIFS",
    "MINIFS",
    "MODE.MULT",
    "MODE.SNGL",
    "MUNIT",
    "NEGBINOM.DIST",
    "NORM.DIST",
    "NORM.INV",
    "NORM.S.DIST",
    "NORM.S.INV",
    "NUMBERVALUE",
    "PDURATION",
    "PERCENTILE.EXC",
    "PERCENTILE.INC",
    "PERCENTOF",
    "PERCENTRANK.EXC",
    "PERCENTRANK.INC",
    "PERMUTATIONA",
    "PHI",
    "PIVOTBY",
    "POISSON.DIST",
    "PQSOURCE",
    "PYTHON_STR",
    "PYTHON_TYPE",
    "PYTHON_TYPENAME",
    "QUARTILE.EXC",
    "QUARTILE.INC",
    "QUERYSTRING",
    "RANDARRAY",
    "RANK.AVG",
    "RANK.EQ",
    "REDUCE",
    "REGEXEXTRACT",
    "REGEXREPLACE",
    "REGEXTEST",
    "RRI",
    "SCAN",
    "SEC",
    "SECH",
    "SEQUENCE",
    "SHEET",
    "SHEETS",
    "SKEW.P",
    "SORTBY",
    "STDEV.P",
    "STDEV.S",
    "SWITCH",
    "T.DIST",
    "T.DIST.2T",
    "T.DIST.RT",
    "T.INV",
    "T.INV.2T",
    "T.TEST",
    "TAKE",
    "TEXTAFTER",
    "TEXTBEFORE",
    "TEXTJOIN",
    "TEXTSPLIT",
    "TOCOL",
    "TOROW",
    "TRIMRANGE",
    "UNICHAR",
    "UNICODE",
    "UNIQUE",
    "VALUETOTEXT",
    "VAR.P",
    "VAR.S",
    "VSTACK",
    "WEBSERVICE",
    "WEIBULL.DIST",
    "WRAPCOLS",
    "WRAPROWS",
    "XLOOKUP",
    "XMATCH",
    "XOR",
    "Z.TEST",
];

/// The prefix of a LAMBDA parameter that a call can leave out, where it is
/// declared: Excel shows `_xlop.b` as `[b]`, and its uses are `_xlpm.b`.
pub(super) const OPTIONAL_PREFIX: &str = "_xlop.";

pub(super) fn strip_optional_prefix(name: &str) -> Option<&str> {
    let (head, bare) = name.split_at_checked(OPTIONAL_PREFIX.len())?;
    head.eq_ignore_ascii_case(OPTIONAL_PREFIX).then_some(bare)
}

pub(super) fn strip_prefix(name: &str) -> &str {
    let mut bare = name;
    for prefix in ["_xlfn.", "_xlws.", "_xlpm.", OPTIONAL_PREFIX, "_xleta."] {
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
        && lookup_func(bare).is_some()
}

/// The XLSX prefix of a call of the function `bare`: `_xlfn._xlws.` for a
/// worksheet-only future function, `_xlfn.` for another future function.
pub(super) fn future_prefix(bare: &str) -> &'static str {
    if ["FILTER", "SORT", "PY"]
        .iter()
        .any(|function| function.eq_ignore_ascii_case(bare))
    {
        "_xlfn._xlws."
    } else if FUTURE_FUNCTIONS
        .binary_search_by(|function| {
            function
                .bytes()
                .cmp(bare.bytes().map(|byte| byte.to_ascii_uppercase()))
        })
        .is_ok()
    {
        "_xlfn."
    } else {
        ""
    }
}
