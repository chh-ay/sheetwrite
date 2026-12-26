#[cfg(test)]
use super::*;

#[test]
fn operator_precedence_is_excel_compatible_and_errors_stay_explicit() {
    assert_eq!(serialize(&parse("=-1^2").unwrap()), "=(-(1)^2)");
    assert_eq!(serialize(&parse("=2^3^2").unwrap()), "=(2^3^2)");
    assert_eq!(serialize(&parse("=1&2+3").unwrap()), "=(1&(2+3))");
    assert_eq!(serialize(&parse("=2^2%").unwrap()), "=(2^(2)%)");
    assert!(parse("=%2").is_err());
    assert!(parse("=2^").is_err());
    assert!(parse("=2&&3").is_err());
}

#[test]
fn array_constants_reject_ragged_rows_references_and_expressions() {
    for source in [
        "={1,2;3}",
        "={1;2,3}",
        "={}",
        "={1,}",
        "={1;}",
        "={1,,2}",
        "={A1,2}",
        "={1+1}",
        "={(1)}",
        "={SUM(1)}",
        "={-\"a\"}",
        "={1,{2}}",
        "={1,2",
        "=1;2",
    ] {
        assert!(parse(source).is_err(), "{source} should not parse");
    }
}

#[test]
fn parse_rejects_deeply_nested_parentheses() {
    let mut src = String::new();
    for _ in 0..=PARSE_RECURSION_LIMIT {
        src.push('(');
    }
    src.push('1');
    for _ in 0..=PARSE_RECURSION_LIMIT {
        src.push(')');
    }

    assert!(parse(&src).is_err());
}

/// Each call goes around the tree so far, also in an argument or a callee.
#[test]
fn a_long_chain_of_calls_does_not_parse() {
    let calls = |count: usize| "()".repeat(count);

    for (source, parses) in [
        (format!("=LAMBDA(x,x){}", calls(40)), true),
        (format!("=LAMBDA(x,x){}", calls(4_000)), false),
        (format!("=-LAMBDA(x,x){}%", calls(4_000)), false),
        (format!("=SUM(1,LAMBDA(x,x){})", calls(4_000)), false),
        (format!("=A1:LAMBDA(x,x){}", calls(4_000)), false),
        (format!("=(LAMBDA(x,x){}){}", calls(40), calls(40)), false),
        (
            format!("=LAMBDA(x,x)(LAMBDA(x,x){}){}", calls(40), calls(40)),
            false,
        ),
        // Side by side, chains don't add up.
        (format!("=LAMBDA(x,x){0}+LAMBDA(x,x){0}", calls(40)), true),
        // Only calls count, not what nests inside them.
        (
            format!(
                "=LAMBDA(x,{}x{})(1)",
                "IF(x>9,1,1+".repeat(60),
                ")".repeat(60)
            ),
            true,
        ),
        (
            format!("=LAMBDA(x,x)({}1{})", "ABS(1+2*".repeat(60), ")".repeat(60)),
            true,
        ),
    ] {
        assert_eq!(parse(&source).is_ok(), parses, "{}", &source[..20]);
    }
}

/// A space is an intersection after a closing parenthesis and before a
/// deleted reference or a quoted sheet name, as Excel reads it.
#[test]
fn a_space_before_any_reference_form_intersects() {
    for source in ["=SUM(B2:D4 #ref!)", "=(-A1) B1"] {
        assert!(parse(source).is_ok(), "{source}");
    }
    assert!(matches!(
        parse("=A1:B2 'Other Sheet'!B1"),
        Ok(Ast::Func(Func::Intersect, operands, _)) if operands.len() == 2
    ));
}

/// The parser refuses the calls Excel refuses at entry and takes the ones it
/// takes. Each formula was entered in Excel 16.0.20625 through COM: wrong
/// argument counts, incomplete pairs and, where a reference must be, values,
/// operators on references and calls of functions that never return one
/// are refused; references, the reference operators, calls that can return
/// a reference, omitted arguments and complete pairs are not.
#[test]
fn calls_excel_refuses_at_entry_do_not_parse() {
    for source in [
        "=ABS()",
        "=ABS(1,2)",
        "=SUM()",
        "=IF(1)",
        "=NOW(1)",
        "=CHOOSE(1)",
        "=COUNTIF(A1:A2)",
        "=COUNTIFS(A1,A1,A1,A1,A1)",
        "=SUMIFS(A1,A1,A1,A1,A1,A1)",
        "=IFS(A1,A1,A1)",
        "=COUNTIF(1,1)",
        "=COUNTIF({1,2},1)",
        "=SUMIF(A1:A2,1,{1,2})",
        "=COUNTBLANK(1)",
        "=ROW({1})",
        "=COLUMN(1)",
        "=SUMIFS(A1:A2,{1,2},1)",
        "=COUNTIFS(A1,A1,1,A1)",
        "=OFFSET({1},0,0)",
        "=SUBTOTAL(9,1)",
        "=CELL(A1,1)",
        "=COUNTIF(A1:A3+0,1)",
        "=COUNTIF(-A1:A3,1)",
        "=COUNTIF(A1:A3%,1)",
        "=COUNTIF(A1:A3&\"\",1)",
        "=COUNTIF(A1:A3=1,1)",
        "=SUMIF(A1:A3,1,SUM(A1:A3))",
        "=COUNTBLANK(IFERROR(A1:A3,0))",
        "=ROW(SEQUENCE(3))",
        "=OFFSET(VLOOKUP(1,A1:B3,1),0,0)",
        "=CELL(\"address\",IFNA(A1,0))",
    ] {
        assert!(parse(source).is_err(), "{source} should not parse");
    }
    // These functions come with the analysis functions.
    for source in [
        "=TEXTSPLIT(A1)",
        "=REDUCE(A1,A1)",
        "=RANK(1,{1,2})",
        "=DSUM({1},1,A1:A2)",
        "=AGGREGATE(A1,A1,A1,A1,1)",
        "=DSUM(SEQUENCE(3,2),\"Units\",E1:E2)",
        "=DSUM(A1:B3*1,\"Units\",E1:E2)",
        "=RANK(1,FILTER(A1:A3,A1:A3))",
        "=SUBTOTAL(9,MAP(A1:A3,LAMBDA(x,x)))",
        "=COUNTIF(SCAN(0,A1:A3,LAMBDA(a,b,b)),1)",
        "=FORMULATEXT(CHOOSEROWS(A1:A3,1))",
    ] {
        assert!(parse(source).is_err(), "{source} should not parse");
    }
    for source in [
        "=SUM(A1)",
        "=IF(A1,A1)",
        "=COUNTIF(A1,A1)",
        "=COUNTIFS(A1,A1,A1,A1)",
        "=SUMIFS(A1,A1,A1)",
        "=SWITCH(A1,A1,A1,A1)",
        "=SORTBY(A1,A1)",
        "=SORTBY(A1,A1,A1,A1,A1)",
        "=GETPIVOTDATA(A1,A1,A1)",
        "=DSUM(A1:A2,1,{1})",
        "=INDEX(1,1)",
        "=ROWS(1)",
        "=AGGREGATE(9,0,1)",
        "=AGGREGATE(A1,A1,1,1)",
        "=BYROW(A1)",
        "=COUNTIF((A1:A3),1)",
        "=COUNTIF((A1:A3 A1:A2),1)",
        "=COUNTIF((A1:A3,A1:A2),1)",
        "=COUNTIF(@A1:A3,1)",
        "=COUNTIF(D1#,1)",
        "=COUNTIF(nm,1)",
        "=COUNTIF(IF(TRUE,A1:A3+0),1)",
        "=COUNTIF(CHOOSE(1,A1:A3),1)",
        "=COUNTIF(INDEX(A1:B3,0,1),1)",
        "=COUNTIF(INDIRECT(\"A1:A3\"),1)",
        "=ROW(OFFSET(A1,0,0,3))",
        "=COUNTIF(LET(x,A1:A3,x+0),1)",
        "=DSUM(A1:B3,{\"Units\"},{\"Region\";\"East\"})",
    ] {
        assert!(parse(source).is_ok(), "{source} should parse");
    }
    for source in [
        "=COUNTIF(IFS(TRUE,A1:A3),1)",
        "=COUNTIF(SWITCH(1,1,A1:A3),1)",
        "=DSUM(XLOOKUP(1,A1:A3,A1:B3),\"Units\",E1:E2)",
        "=DSUM(TAKE(A1:B3,2),\"Units\",E1:E2)",
        "=DSUM(DROP(A1:B3,1),\"Units\",E1:E2)",
        "=DSUM(TRIMRANGE(A1:B3),\"Units\",E1:E2)",
        "=COUNTIF(REDUCE(A1:A3,1,LAMBDA(a,b,a)),1)",
        "=COUNTIF(LAMBDA(x,x+0)(A1:A3),1)",
        "=COUNTIF(LAMBDA(x,x),1)",
    ] {
        assert!(parse(source).is_ok(), "{source} should parse");
    }
}

/// A LET or LAMBDA name that reads as an R1C1 reference inside the sheet
/// (`C1`, `R5`, `RC1`) is refused at entry; other names, A1-like ones too,
/// are taken. Each formula was entered in Excel 16.0.20625 through COM.
#[test]
fn binding_names_that_read_as_r1c1_references_do_not_parse() {
    for source in [
        "=LET(C1,1,2)",
        "=LET(c1,1,2)",
        "=LET(R5,1,2)",
        "=LET(RC1,1,2)",
        "=LET(rc1,1,2)",
        "=LET(C01,1,2)",
        "=LET(C16384,1,2)",
        "=LET(R1048576,1,2)",
        "=LET(RC16384,1,2)",
        "=LET($A$1,1,2)",
        "=LET(A$1,1,2)",
    ] {
        assert!(parse(source).is_err(), "{source} should not parse");
    }
    for source in ["=LAMBDA(C1,1)(2)", "=LAMBDA(C1,(5/9)*(temp-32))"] {
        assert!(parse(source).is_err(), "{source} should not parse");
    }
    for source in [
        "=LET(R1C1,1,2)",
        "=LET(R1C,1,2)",
        "=LET(RC,1,2)",
        "=LET(CR1,1,2)",
        "=LET(RRC1,1,2)",
        "=LET(C0,1,2)",
        "=LET(RC0,1,2)",
        "=LET(Cx,1,2)",
        "=LET(C16385,1,2)",
        "=LET(R1048577,1,2)",
        "=LET(RC16385,1,2)",
        "=LET(AB12,1,AB12)",
    ] {
        assert!(parse(source).is_ok(), "{source} should parse");
    }
}
