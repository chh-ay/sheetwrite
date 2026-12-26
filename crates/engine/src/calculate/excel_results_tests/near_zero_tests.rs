//! Sums of which almost nothing is left, and numbers just beside a whole one.
//! Recorded in Excel 16.0.20625.

use super::*;

const LEFT_OVER: &str = "0.00000000000000005551115123125783";
const BELOW_ZERO: &str = "-0.000000000000000027755575615628914";

/// `A1` = 0.1+0.2 and `A2` = 0.3, one bit apart; `B1:B3` add up to one bit
/// below 0, and `B4` is empty.
const CELLS: &[&[&str]] = &[&["=0.1+0.2", "0.3"], &["0.3", "-0.1"], &["", "-0.2"], &[""]];

/// Excel drops what is left only where a formula, or a LAMBDA's body, ends in
/// `+` or `-` without parentheses around it.
#[test]
fn only_the_last_operator_of_a_formula_drops_what_is_left() {
    assert_results_on(
        CELLS,
        &[
            ("=A1-A2", "0"),
            ("=(A1-A2)", LEFT_OVER),
            ("=0.5-0.4-0.1", "0"),
            ("=A1-A2+0", LEFT_OVER),
            ("=0+(A1-A2)", LEFT_OVER),
            ("=(A1)-(A2)", "0"),
            ("=A1+-0.3", "0"),
            ("=-A2+A1", "0"),
            ("=-(A1-A2)", "-0.00000000000000005551115123125783"),
            ("=A1-A2&\"\"", "5.55111512312578E-17"),
            ("=A1-A2=0", "FALSE"),
            ("=IF(TRUE,A1-A2)", LEFT_OVER),
            ("=LET(x,A1,x-A2)", LEFT_OVER),
            ("=LAMBDA(x,x-A2)(A1)", "0"),
            ("=LAMBDA(x,x-A2)(A1)*1", "0"),
            ("=LAMBDA(x,LET(y,1,x-A2))(A1)", LEFT_OVER),
            ("=SUM(MAP(A1:A2,LAMBDA(x,(x-A2))))", LEFT_OVER),
            ("=SUM(MAP(A1:A2,LAMBDA(x,x-A2)))", "0"),
            ("=REDUCE(0,B1:B3,LAMBDA(a,b,a+b))", "0"),
            ("=REDUCE(0,B1:B3,LAMBDA(a,b,(a+b)))", BELOW_ZERO),
            ("=A1:A1-A2:A2", "0"),
            ("=SUM(LAMBDA(x,x-A2)({1;1}*A1))", "0"),
        ],
    );
}

/// The step lies at a power of two, counted from the left operand.
#[test]
fn what_is_left_counts_from_fifty_powers_of_two_below_the_left_operand() {
    assert_results_on(
        CELLS,
        &[
            ("=(1+7*2^-52)-1", "0"),
            ("=(1+8*2^-52)-1", "0.0000000000000017763568394002505"),
            ("=2-(2-15*2^-52)", "0"),
            ("=(2-15*2^-52)-2", "-0.0000000000000033306690738754696"),
            ("=1E15+0.3-1E15", "0"),
            ("=4.1-4-0.1", "-0.0000000000000003608224830031759"),
            ("=43.1-43.2+1", "0.8999999999999986"),
            ("=SUM(2,-(2-15*2^-52))", "0"),
            ("=SUM(2-15*2^-52,-2)", "-0.0000000000000033306690738754696"),
        ],
    );
}

/// SUM and the averages look at the last number they add, wherever they
/// stand; the sums with conditions don't.
#[test]
fn sums_drop_what_their_last_number_leaves() {
    assert_results_on(
        CELLS,
        &[
            ("=(SUM(B1:B3))", "0"),
            ("=SUM(B1:B4)", "0"),
            ("=SUM(B1:B3,0)", BELOW_ZERO),
            ("=SUM(0,B1:B3)", "0"),
            ("=SUM(B1,B2,B3)", "0"),
            ("=SUM({0.3,-0.1,-0.2})", "0"),
            ("=SUM({1,-1},2^-52)", "0.0000000000000002220446049250313"),
            ("=(AVERAGE(B1:B3))", "0"),
            ("=(AVERAGEA(B1:B3))", "0"),
            ("=(SUBTOTAL(9,B1:B3))", "0"),
            ("=(SUBTOTAL(1,B1:B3))", "0"),
            ("=(AGGREGATE(9,4,B1:B3))", "0"),
            ("=SUM(GROUPBY({1;1;1},B1:B3,SUM,0,0))", "1"),
            ("=SUMPRODUCT(B1:B3)", BELOW_ZERO),
            ("=SUMIF(B1:B3,\"<9\")", BELOW_ZERO),
            (
                "=AVERAGEIF(B1:B3,\"<9\")",
                "-0.00000000000000000925185853854297",
            ),
        ],
    );
}

/// INT and TRUNC read 15 digits, as ROUNDDOWN does; QUOTIENT doesn't, and MOD
/// gives the exact remainder.
#[test]
fn numbers_just_below_a_whole_number() {
    assert_results(&[
        ("=INT(100*1.15)", "115"),
        ("=TRUNC(100*1.15)", "115"),
        ("=TRUNC(0.29*100,1)", "29"),
        ("=TRUNC(-(0.1+0.7)*10,1)", "-8"),
        ("=INT(8-2*2^-49)", "8"),
        ("=INT(8-3*2^-49)", "7"),
        ("=INT(-(2^-60))", "-1"),
        ("=QUOTIENT(100*1.15,1)", "114"),
        ("=MOD(7,0.7)", "0.0000000000000004440892098500626"),
        ("=MOD(0.9,0.1)", "0.09999999999999998"),
        ("=MOD(0.3,-0.1)", BELOW_ZERO),
        ("=MOD(-1E-20,1)", "0"),
        ("=MOD(-5,3)", "1"),
        ("=MOD(1125899999999,1)", "0"),
        ("=MOD(1125900000000,1)", "#NUM!"),
    ]);
}
