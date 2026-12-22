//! Math, rounding, numeral and trigonometric results checked against Excel.

use super::*;

/// The examples of the rounding, factorial, combinatorics, sum-of-squares
/// and series functions, and results beyond the double range.
#[test]
fn analysis_math_functions() {
    assert_results(&[
        ("=CEILING.MATH(24.3,5)", "25"),
        ("=CEILING.MATH(6.7)", "7"),
        ("=CEILING.MATH(-8.1,2)", "-8"),
        ("=CEILING.MATH(-5.5,2,-1)", "-6"),
        ("=FLOOR.MATH(24.3,5)", "20"),
        ("=FLOOR.MATH(6.7)", "6"),
        ("=FLOOR.MATH(-8.1,2)", "-10"),
        ("=FLOOR.MATH(-5.5,2,-1)", "-4"),
        ("=FLOOR.MATH(7,0)", "0"),
        ("=SQRTPI(1)", "~1.772454"),
        ("=SQRTPI(2)", "~2.506628"),
        ("=SQRTPI(-1)", "#NUM!"),
        ("=FACT(5)", "120"),
        ("=FACT(1.9)", "1"),
        ("=FACT(0)", "1"),
        ("=FACT(1)", "1"),
        ("=FACT(-1)", "#NUM!"),
        ("=FACTDOUBLE(6)", "48"),
        ("=FACTDOUBLE(7)", "105"),
        ("=COMBIN(8,2)", "28"),
        ("=COMBIN(2,3)", "#NUM!"),
        ("=COMBINA(4,3)", "20"),
        ("=COMBINA(10,3)", "220"),
        ("=PERMUT(100,3)", "970200"),
        ("=PERMUT(3,2)", "6"),
        ("=PERMUT(2,3)", "#NUM!"),
        ("=PERMUTATIONA(3,2)", "9"),
        ("=PERMUTATIONA(2,2)", "4"),
        ("=MULTINOMIAL(2,3,4)", "1260"),
        ("=MULTINOMIAL(-1)", "#NUM!"),
        ("=GCD(3,4,4,5,TRUE)", "#VALUE!"),
        ("=LCM(3,4,4,5,\"2\")", "60"),
        ("=FACT(170)", "~7.2574156153080E306"),
        ("=FACT(171)", "#NUM!"),
        ("=FACT()", "#VALUE!"),
        ("=FACTDOUBLE(301)", "#NUM!"),
        ("=COMBIN(1E9,5E8)", "#NUM!"),
        ("=PERMUT(1E9,1E6)", "#NUM!"),
        ("=PERMUTATIONA(10,400)", "#NUM!"),
        ("=SUMSQ(3,4)", "25"),
        ("=SUMX2MY2({2,3,9,1,8,7,5},{6,5,11,7,5,4,4})", "-55"),
        ("=SUMX2PY2({2,3,9,1,8,7,5},{6,5,11,7,5,4,4})", "521"),
        ("=SUMXMY2({2,3,9,1,8,7,5},{6,5,11,7,5,4,4})", "79"),
        ("=SUMXMY2({2,\"skip\"},{6,5})", "16"),
        ("=SUMXMY2({2,3,9,1,8,7,5},{6,5,11,7,5,4})", "#N/A"),
        (
            "=SERIESSUM(PI()/4,0,2,{1,-0.5,0.0416666666666667,-0.00138888888888889})",
            "~0.707103",
        ),
        // Verified in Excel 16.0.20625: each term is x^power as POWER gives it.
        ("=SERIESSUM(0,0,1,{1,2})", "#NUM!"),
        ("=SERIESSUM(0,1,1,{1,2})", "0"),
    ]);
}

/// The ROMAN, ARABIC, BASE and DECIMAL examples, every Roman form read
/// back, and the remarks.
#[test]
fn numeral_functions() {
    assert_results(&[
        ("=ROMAN(499,0)", "CDXCIX"),
        ("=ROMAN(499,1)", "LDVLIV"),
        ("=ROMAN(499,2)", "XDIX"),
        ("=ROMAN(499,3)", "VDIV"),
        ("=ARABIC(\"mcmxii\")", "1912"),
        ("=ARABIC(\"mxmvii\")", "1997"),
        ("=BASE(100,16)", "64"),
        ("=BASE(16,2)", "10000"),
        ("=BASE(16,2,8)", "00010000"),
        ("=DECIMAL(\"zap\",36)", "45745"),
        ("=DECIMAL(111,2)", "7"),
        ("=ROMAN(499,TRUE)", "CDXCIX"),
        ("=ROMAN(499,FALSE)", "ID"),
        ("=ROMAN(0)", ""),
        ("=ARABIC(\" -MMXI \")", "-2011"),
        ("=ROMAN(-1)", "#VALUE!"),
        ("=ROMAN(4000)", "#VALUE!"),
        ("=ARABIC(12)", "#VALUE!"),
        ("=ARABIC(\"XIIZ\")", "#VALUE!"),
        ("=ARABIC(REPT(\"M\",256))", "#VALUE!"),
        ("=BASE(-1,2)", "#NUM!"),
        ("=BASE(2^53,2)", "#NUM!"),
        ("=BASE(7,1)", "#NUM!"),
        ("=BASE(7,37)", "#NUM!"),
        ("=BASE(7,2,256)", "#NUM!"),
        ("=DECIMAL(\"2\",2)", "#NUM!"),
        ("=DECIMAL(\"FF\",37)", "#NUM!"),
        ("=BASE(Data!B2,16,4)", "0014"),
        ("=DECIMAL(\"ff\",Data!A2*8)", "255"),
    ]);
    // Every number from 0 to 3999 reads back from each of its five forms.
    let read_back: Vec<(String, &str)> = (0..=3999)
        .map(|number| {
            let forms: Vec<String> = (0..=4)
                .map(|form| format!("ARABIC(ROMAN({number},{form}))={number}"))
                .collect();
            (format!("=AND({})", forms.join(",")), "TRUE")
        })
        .collect();
    assert_results_on(&[], &read_back);
}

/// The examples of the trigonometric functions, rounded as published, and
/// the domain rules of the remarks.
/// A base, an exponent and the result.
type Power = (&'static str, &'static str, &'static str);

/// Recorded in Excel 16.0.20625, which gives `^` and `POWER` one rule.
#[test]
fn powers_of_zero_and_of_negative_numbers() {
    const POWERS: &[Power] = &[
        ("0", "0", "#NUM!"),
        ("0", "-1", "#DIV/0!"),
        ("0", "0.5", "0"),
        ("5", "0", "1"),
        ("-8", "3", "-512"),
        ("-8", "1/3", "~-2.000000000000"),
        ("-8", "-1/3", "~-0.500000000000"),
        ("-8", "0.333333333333333", "~-2.000000000000"),
        ("-8", "0.33333333333333", "#NUM!"),
        ("-8", "2/3", "#NUM!"),
        ("-8", "1/2", "#NUM!"),
        ("-1", "1/999999999", "-1"),
        ("-1", "1/2147483647", "#NUM!"),
        ("-1", "4294967293", "-1"),
        ("-1", "4294967295", "#NUM!"),
        ("2", "-1023", "0"),
    ];

    let cases: Vec<(String, &str)> = POWERS
        .iter()
        .flat_map(|&(base, exponent, result)| {
            [
                (format!("=({base})^({exponent})"), result),
                (format!("=POWER({base},{exponent})"), result),
            ]
        })
        .collect();
    let (mut store, report) = data_workbook(2, cases.len());
    assert_formulas(&mut store, report, 0, &cases);

    assert_results(&[
        ("=SUM({0,1}^0)", "#NUM!"),
        ("=PV(-1,0,100)", "#NUM!"),
        ("=FV(-1,0,100)", "#NUM!"),
    ]);
}

#[test]
fn trigonometric_functions() {
    assert_results(&[
        ("=ACOS(-0.5)", "2.094395102±0.0000000005"),
        ("=ACOSH(10)", "2.9932228±0.00000005"),
        ("=ACOT(2)", "0.4636±0.00005"),
        ("=ACOTH(6)", "0.168±0.0005"),
        ("=ASIN(-0.5)", "-0.523598776±0.0000000005"),
        ("=ASINH(-2.5)", "-1.647231146±0.0000000005"),
        ("=ASINH(10)", "2.99822295±0.000000005"),
        ("=ATAN2(-1,-1)", "-2.35619449±0.000000005"),
        ("=ATANH(0.76159416)", "1.00000001±0.000000005"),
        ("=ATANH(-0.1)", "-0.100335348±0.0000000005"),
        ("=COS(1.047)", "0.5001711±0.00000005"),
        ("=COS(60*PI()/180)", "0.5±0.000005"),
        ("=COSH(4)", "27.308233±0.0000005"),
        ("=COSH(EXP(1))", "7.6101251±0.00000005"),
        ("=COT(30)", "-0.156±0.0005"),
        ("=COT(45)", "0.617±0.0005"),
        ("=COTH(2)", "1.037±0.0005"),
        ("=CSC(15)", "1.538±0.0005"),
        ("=CSCH(1.5)", "0.4696±0.00005"),
        ("=RADIANS(270)", "4.712389±0.0000005"),
        ("=SEC(45)", "1.90359±0.000005"),
        ("=SEC(30)", "6.48292±0.000005"),
        ("=SIN(PI())", "0±0.000005"),
        ("=SIN(30*PI()/180)", "0.5±0.000005"),
        ("=TAN(0.785)", "0.99920±0.000005"),
        ("=TANH(-2)", "-0.964028±0.0000005"),
        ("=TANH(0.5)", "0.462117±0.0000005"),
        ("=ACOS(1.5)", "#NUM!"),
        ("=ASIN(-1.5)", "#NUM!"),
        ("=ACOSH(0.5)", "#NUM!"),
        ("=ATANH(1)", "#NUM!"),
        ("=ACOTH(0.5)", "#NUM!"),
        ("=ACOTH(-1)", "#NUM!"),
        ("=ATAN2(0,0)", "#DIV/0!"),
        ("=COT(0)", "#DIV/0!"),
        ("=CSC(0)", "#DIV/0!"),
        ("=COTH(0)", "#DIV/0!"),
        ("=CSCH(0)", "#DIV/0!"),
        ("=COT(2^27)", "#NUM!"),
        ("=SEC(-2^27)", "#NUM!"),
        ("=SECH(2^27)", "#NUM!"),
        ("=SINH(1000)", "#NUM!"),
        ("=COSH(-1000)", "#NUM!"),
        ("=SIN(2^27)", "#NUM!"),
        ("=TAN(-2^27)", "#NUM!"),
        ("=SINH(710)", "#NUM!"),
        ("=COSH(710)", "#NUM!"),
        ("=ASINH(1E155)", "#NUM!"),
        ("=ACOSH(1E155)", "#NUM!"),
        ("=SIN(Data!F1)", "0"),
        ("=CEILING.PRECISE(-Data!A3-0.5,Data!A2)", "-2"),
    ]);
}

/// Domains, arities, rounding with negative and extreme digits, PRODUCT and
/// SUMPRODUCT over scalars and ranges, and parity and multiple rounding at
/// the integer limits.
#[test]
fn math_functions() {
    assert_results_on(
        &[
            &["2", "3", "1", "1"],
            &["=TRUE()", "4", "2", "=#REF!"],
            &["'9", "5", "", ""],
            &["", "6"],
            &["'4"],
        ],
        &[
            ("=LN(0)", "#NUM!"),
            ("=LOG(10,1)", "#NUM!"),
            ("=LOG(100)", "2"),
            ("=QUOTIENT(1,0)", "#DIV/0!"),
            ("=POWER(-2,0.5)", "#NUM!"),
            ("=EXP(1000)", "#NUM!"),
            ("=ROUNDUP(149,-2)", "200"),
            ("=ROUNDDOWN(-149,-2)", "-100"),
            ("=ROUNDDOWN(2,308)", "2"),
            ("=ROUNDUP(1,309)", "#NUM!"),
            // Scalar TRUE and "3" count; logical and text cells do not.
            ("=PRODUCT(TRUE,\"3\",A1:A4)", "6"),
            ("=SUMPRODUCT(A1:A4,B1:B4)", "6"),
            // The SUMPRODUCT page: a non-numeric entry, here text in A3, is 0.
            ("=SUMPRODUCT(A3,2)", "0"),
            ("=SUMPRODUCT(C1:C2,B1)", "#VALUE!"),
            ("=SUMPRODUCT(C1:D1,C1:C2)", "#VALUE!"),
            ("=SUMPRODUCT(D1:D2,C1:C2)", "#REF!"),
            ("=MROUND(0,-3)", "0"),
            ("=MROUND(6,4)", "8"),
            ("=MROUND(6,-4)", "#NUM!"),
            // A formula's number keeps 15 significant digits, so these read
            // 9223372036854770000, inside the integer range (Excel 16).
            ("=EVEN(9223372036854775808)", "9223372036854770000"),
            ("=ODD(-9223372036854775808)", "-9223372036854770000"),
            ("=MROUND(9E307,1E-300)", "#NUM!"),
            // Verified in Excel 16.0.20625: a text or logical value given
            // directly counts as 0.
            ("=SUMPRODUCT(\"2\",3)", "0"),
            ("=SUMPRODUCT(TRUE)", "0"),
        ],
    );
}

/// Unary plus returns its operand unchanged: text stays text and a blank
/// stays blank. TYPE of a range, or of a call that makes an array, is 64.
/// Each result was read from Excel 16.0.20625.
#[test]
fn unary_plus_and_type_of_arrays() {
    assert_results(&[
        ("=ISTEXT(+Data!D2)", "TRUE"),
        ("=+Data!D2", "x"),
        ("=ISTEXT(+\"2\")", "TRUE"),
        ("=ISBLANK(+Data!F1)", "TRUE"),
        ("=ISLOGICAL(+TRUE)", "TRUE"),
        ("=+Data!D2=2", "FALSE"),
        ("=TYPE(ABS(Data!A1:A2))", "64"),
        ("=TYPE(Data!A1:A2)", "64"),
        ("=TYPE(LEN(Data!A1:A2))", "64"),
        ("=TYPE(Data!A1:A2+0)", "64"),
        ("=TYPE(ABS(Data!A1))", "1"),
    ]);
}
