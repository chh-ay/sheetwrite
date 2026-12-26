//! Formula help's tokens and syntax errors (`formula_tokens.rs`).

use crate::formula::parse;
use crate::formula_help::check_formula_syntax;
use crate::formula_help::formula_tokens;
use crate::formula_help::local_names;
use crate::formula_help::TokenKind;

/// One decoded token: kind, UTF-16 `from` and `to`, and whitespace before it.
type Token = (TokenKind, u32, u32, bool);
type TokenCase = (&'static str, &'static [Token]);
/// A source and the kinds of the tokens it gives.
type KindCase = (&'static str, &'static [TokenKind]);

const KINDS: [TokenKind; 18] = [
    TokenKind::Number,
    TokenKind::String,
    TokenKind::Bool,
    TokenKind::ErrorLiteral,
    TokenKind::Ident,
    TokenKind::QuotedSheet,
    TokenKind::StructuredRef,
    TokenKind::Operator,
    TokenKind::Colon,
    TokenKind::Bang,
    TokenKind::Hash,
    TokenKind::Comma,
    TokenKind::Semicolon,
    TokenKind::LParen,
    TokenKind::RParen,
    TokenKind::LBrace,
    TokenKind::RBrace,
    TokenKind::Bad,
];

fn tokens(source: &str) -> Vec<Token> {
    let packed = formula_tokens(source);
    let (fields, rest) = packed.as_chunks::<4>();
    assert!(rest.is_empty(), "{source}: a partial token");

    fields
        .iter()
        .map(|&[kind, from, to, space]| (KINDS[kind as usize], from, to, space == 1))
        .collect()
}

fn kinds(source: &str) -> Vec<TokenKind> {
    tokens(source).into_iter().map(|(kind, ..)| kind).collect()
}

/// Asserts that `source` has a syntax error over UTF-16 `from..to` with `message`.
fn assert_error(source: &str, from: u32, to: u32, incomplete: bool, message: &str) {
    let found = check_formula_syntax(source).map(|error| {
        (
            error.from(),
            error.to(),
            error.incomplete(),
            error.message(),
        )
    });
    assert_eq!(
        found,
        Some((from, to, incomplete, message.to_owned())),
        "{source}"
    );
}

/// Offsets count UTF-16 units (the emoji takes two, and four UTF-8 bytes);
/// leading space and one `=` are skipped; text that cannot be read is one
/// `Bad` token, and an open quote runs it to the end.
#[test]
fn tokens_carry_utf16_offsets_and_the_space_before_them() {
    use TokenKind::*;

    let cases: &[TokenCase] = &[
        (
            "=\"😀\"&A1",
            &[
                (String, 1, 5, false),
                (Operator, 5, 6, false),
                (Ident, 6, 8, false),
            ],
        ),
        ("  =1", &[(Number, 3, 4, false)]),
        ("= 1", &[(Number, 2, 3, true)]),
        (
            "=1 ~ 2",
            &[
                (Number, 1, 2, false),
                (Bad, 3, 4, true),
                (Number, 5, 6, true),
            ],
        ),
        (
            "=1&\"ab",
            &[
                (Number, 1, 2, false),
                (Operator, 2, 3, false),
                (Bad, 3, 6, false),
            ],
        ),
    ];
    for &(source, expected) in cases {
        assert_eq!(tokens(source), expected, "{source}");
    }
}

#[test]
fn tells_every_kind_apart() {
    use TokenKind::*;

    let cases: &[KindCase] = &[
        ("1+2", &[Number, Operator, Number]),
        ("=TRUE", &[Bool]),
        ("=false", &[Bool]),
        ("=TRUE()", &[Ident, LParen, RParen]),
        ("=TRUE!A1", &[Ident, Bang, Ident]),
        (
            "='My sheet'!A1#+Table1[Col]&#N/A",
            &[
                QuotedSheet,
                Bang,
                Ident,
                Hash,
                Operator,
                Ident,
                StructuredRef,
                Operator,
                ErrorLiteral,
            ],
        ),
        (
            "={1,2;3,4}<>1",
            &[
                LBrace, Number, Comma, Number, Semicolon, Number, Comma, Number, RBrace, Operator,
                Number,
            ],
        ),
    ];
    for &(source, expected) in cases {
        assert_eq!(kinds(source), expected, "{source}");
    }
}

/// An open quote or bracket and a missing end are incomplete; the end of
/// the text is where the missing part goes.
#[test]
fn reports_the_span_and_message_of_a_syntax_error() {
    let cases = [
        ("=\"😀\"&)", (6, 7, false, "Enter a value before this.")),
        ("=1 ~ 2", (3, 4, false, "~ is not allowed in a formula.")),
        ("=1&\"ab", (3, 6, true, "Add \" to close the text.")),
        ("='Q1", (1, 4, true, "Add ' to close the sheet name.")),
        (
            "=T[Col",
            (2, 6, true, "Add ] to close the table reference."),
        ),
        ("=SUM(1", (6, 6, true, "Add ) to close the (.")),
        (
            "=1+",
            (3, 3, true, "Enter a value to complete the formula."),
        ),
        ("=", (1, 1, true, "Enter a value to complete the formula.")),
        ("={1,2", (5, 5, true, "Add } to close the array constant.")),
        ("=A1:", (4, 4, true, "Enter a cell, column or row after :.")),
    ];
    for (source, (from, to, incomplete, message)) in cases {
        assert_error(source, from, to, incomplete, message);
    }

    // Excel refuses a call with more than 255 arguments when it is entered.
    let too_many = format!("=SUM({})", vec!["1"; 256].join(","));
    let last = too_many.len() as u32 - 2;
    assert_error(
        &too_many,
        last,
        last + 1,
        false,
        "A function takes at most 255 arguments.",
    );
    assert!(check_formula_syntax(&format!("=SUM({})", vec!["1"; 255].join(","))).is_none());

    // A cell can hold #SPILL! and #CALC!, but Excel refuses them in a
    // formula; #GETTING_DATA is a formula constant (Excel 16.0.20625).
    assert!(check_formula_syntax("=#SPILL!").is_some());
    assert!(check_formula_syntax("=IF(A1,#calc!)").is_some());
    assert!(check_formula_syntax("=#getting_data").is_none());
}

#[test]
fn rejects_exactly_what_the_parser_rejects() {
    let sources = [
        "=SUM(A1:B2)",
        "=IF(A1>0,\"yes\",)",
        "=Sheet1!A1:Sheet1!B2",
        "='Q 1:Q 3'!A1",
        "=Sheet1:Sheet3!A1",
        "=A1#",
        "=(A1,B2)",
        "={1,-2;\"a\",TRUE}",
        "=Table1[[#Headers],[Col]]",
        "=1%%",
        "=-+-1",
        "=SUM(",
        "=SUM(1,,",
        "=)",
        "={1,2;3}",
        "={A1}",
        "=Sheet1!A1:Sheet2!B2",
        "=Sheet1!A",
        "=1 2",
        "=\"a\"\"b\"",
        "=1E999",
    ];

    for source in sources {
        let syntax_error = check_formula_syntax(source);
        assert_eq!(syntax_error.is_none(), parse(source).is_ok(), "{source}");
        if let (Some(found), Err(message)) = (syntax_error, parse(source)) {
            assert_eq!(found.message(), message, "{source}");
        }
    }
}

#[test]
fn names_are_local_where_the_engine_binds_them_to_a_parameter() {
    for (source, names) in [
        ("=LET(x,1,rate,x*2,rate+Rate2)", "x rate"),
        ("=LAMBDA(a,[b],IF(ISOMITTED(b),a,a+b))(1)", "a b"),
        ("=LET(double,LAMBDA(n,n*2),double(4))", "double n"),
        ("=LET(x,x+1,x)", ""),
        ("=LET(zz,1,zz)+ZZ", ""),
        ("=LET(f,LAMBDA(n,n),f(1))+f(2)", "n"),
        ("=LET(x,1,x)+Data!x", "x"),
        ("=Rate+SUM(A1)", ""),
        ("=LET(x,1", ""),
    ] {
        assert_eq!(local_names(source).join(" "), names, "{source}");
    }
}
