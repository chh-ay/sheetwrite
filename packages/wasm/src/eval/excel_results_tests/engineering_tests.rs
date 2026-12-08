//! Engineering, complex-number, Bessel and CONVERT results checked against Excel.

use super::*;

/// The examples of the base, bit, step and error function pages, the
/// ten-digit two's-complement range, and arguments read from cells.
#[cfg(feature = "analysis")]
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn engineering_functions() {
    assert_results(&[
        ("=BIN2DEC(1100100)", "100"),
        ("=BIN2DEC(1111111111)", "-1"),
        ("=BIN2HEX(11111011,4)", "00FB"),
        ("=BIN2HEX(1110)", "E"),
        ("=BIN2HEX(1111111111)", "FFFFFFFFFF"),
        ("=BIN2OCT(1001,3)", "011"),
        ("=BIN2OCT(1100100)", "144"),
        ("=BIN2OCT(1111111111)", "7777777777"),
        ("=DEC2BIN(9,4)", "1001"),
        ("=DEC2BIN(-100)", "1110011100"),
        ("=DEC2HEX(100,4)", "0064"),
        ("=DEC2HEX(-54)", "FFFFFFFFCA"),
        ("=DEC2HEX(28)", "1C"),
        ("=DEC2HEX(64,1)", "#NUM!"),
        ("=DEC2OCT(58,3)", "072"),
        ("=DEC2OCT(-100)", "7777777634"),
        ("=HEX2BIN(\"F\",8)", "00001111"),
        ("=HEX2BIN(\"B7\")", "10110111"),
        ("=HEX2BIN(\"FFFFFFFFFF\")", "1111111111"),
        ("=HEX2DEC(\"A5\")", "165"),
        ("=HEX2DEC(\"FFFFFFFF5B\")", "-165"),
        ("=HEX2DEC(\"3DA408B9\")", "1034160313"),
        // Base conversions give text; conversions to decimal give numbers.
        ("=TYPE(DEC2BIN(9,4))", "2"),
        ("=TYPE(HEX2DEC(\"A5\"))", "1"),
        ("=HEX2OCT(\"F\",3)", "017"),
        ("=HEX2OCT(\"3B4E\")", "35516"),
        ("=HEX2OCT(\"FFFFFFFF00\")", "7777777400"),
        ("=OCT2BIN(3,3)", "011"),
        ("=OCT2BIN(7777777000)", "1000000000"),
        ("=OCT2DEC(54)", "44"),
        ("=OCT2DEC(7777777533)", "-165"),
        ("=OCT2HEX(100,4)", "0040"),
        ("=OCT2HEX(7777777533)", "FFFFFFFF5B"),
        // Values outside the ten-digit range, places and digits.
        ("=BIN2DEC(12)", "#NUM!"),
        ("=BIN2DEC(\"10000000000\")", "#NUM!"),
        ("=DEC2BIN(512)", "#NUM!"),
        ("=DEC2BIN(-513)", "#NUM!"),
        ("=DEC2OCT(536870912)", "#NUM!"),
        ("=DEC2HEX(549755813888)", "#NUM!"),
        ("=DEC2BIN(1,0)", "#NUM!"),
        ("=DEC2BIN(1,11)", "#NUM!"),
        ("=HEX2BIN(\"200\")", "#NUM!"),
        ("=HEX2BIN(\"FFFFFFFDFF\")", "#NUM!"),
        ("=HEX2OCT(\"FFDFFFFFFF\")", "#NUM!"),
        ("=OCT2BIN(1000)", "#NUM!"),
        ("=HEX2DEC(\"G1\")", "#NUM!"),
        ("=BIN2DEC(1.5)", "#NUM!"),
        ("=BIN2DEC(TRUE)", "#VALUE!"),
        ("=DEC2BIN(\"x\")", "#VALUE!"),
        ("=HEX2DEC(\"ff\")", "255"),
        ("=DEC2BIN(9.9)", "1001"),
        ("=DEC2BIN(-1,2)", "1111111111"),
        ("=BIN2DEC(Data!A1&Data!A2-Data!A2)", "2"),
        ("=BITAND(1,5)", "1"),
        ("=BITAND(13,25)", "9"),
        ("=BITOR(23,10)", "31"),
        ("=BITXOR(5,3)", "6"),
        ("=BITLSHIFT(4,2)", "16"),
        ("=BITRSHIFT(13,2)", "3"),
        ("=BITLSHIFT(16,-2)", "4"),
        ("=BITRSHIFT(1,-3)", "8"),
        ("=BITAND(-1,5)", "#NUM!"),
        ("=BITOR(1.5,5)", "#NUM!"),
        ("=BITXOR(2^48,1)", "#NUM!"),
        ("=BITLSHIFT(1,54)", "#NUM!"),
        ("=BITLSHIFT(2^47,1)", "#NUM!"),
        ("=DELTA(5,4)", "0"),
        ("=DELTA(5,5)", "1"),
        ("=DELTA(0.5)", "0"),
        ("=GESTEP(5,4)", "1"),
        ("=GESTEP(-4,-5)", "1"),
        ("=GESTEP(-1)", "0"),
        ("=DELTA(\"a\",1)", "#VALUE!"),
        ("=ERF(0.745)", "~0.70792892"),
        ("=ERF(1,2)", "~0.15262147"),
        ("=ERF.PRECISE(0.745)", "~0.70792892"),
        ("=ERF.PRECISE(1)", "~0.84270079"),
        ("=ERFC(1)", "~0.15729921"),
        ("=ERFC.PRECISE(1)", "~0.15729921"),
        ("=ERF(Data!F1)", "0"),
    ]);
}

/// The IM function examples, parsed text forms and errors.
#[cfg(feature = "analysis")]
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn complex_functions() {
    assert_results(&[
        ("=COMPLEX(3,4)", "3+4i"),
        ("=COMPLEX(3,4,\"j\")", "3+4j"),
        ("=COMPLEX(0,1)", "i"),
        ("=COMPLEX(1,0)", "1"),
        ("=IMABS(\"5+12i\")", "13"),
        // Squaring parts past 1E154 overflows; the modulus does not.
        ("=IMABS(\"3E+200+4E+200i\")", "~5.00000000000000E+200"),
        ("=IMABS(\"3E-200+4E-200i\")", "~5.00000000000000E-200"),
        ("=IMAGINARY(\"3+4i\")", "4"),
        ("=IMAGINARY(\"0-j\")", "-1"),
        ("=IMAGINARY(4)", "0"),
        ("=IMCONJUGATE(\"3+4i\")", "3-4i"),
        ("=IMDIV(\"-238+240i\",\"10+24i\")", "5+12i"),
        ("=IMPRODUCT(\"3+4i\",\"5-3i\")", "27+11i"),
        ("=IMPRODUCT(\"1+2i\",30)", "30+60i"),
        ("=IMREAL(\"6-9i\")", "6"),
        ("=IMSUB(\"13+4i\",\"5+3i\")", "8+i"),
        ("=IMSUM(\"3+4i\",\"5-3i\")", "8+i"),
        ("=IMARGUMENT(\"3+4i\")", "~0.92729522"),
        // The published IMCSCH and IMSECH examples share one real and one
        // imaginary part: IMCSCH has the right imaginary part and IMSECH the
        // right real part. The other parts are the reciprocals of the
        // published IMSINH and IMCOSH examples.
        (
            "=ABS(IMAGINARY(IMCSCH(\"4+3i\"))+0.0051744731840194)<=1E-15",
            "TRUE",
        ),
        (
            "=ABS(IMREAL(IMCSCH(\"4+3i\"))/IMREAL(IMDIV(1,\"-27.0168132580039+3.85373803791938i\"))-1)<=1E-13",
            "TRUE",
        ),
        (
            "=ABS(IMREAL(IMSECH(\"4+3i\"))+0.0362534969158689)<=1E-15",
            "TRUE",
        ),
        (
            "=ABS(IMAGINARY(IMSECH(\"4+3i\"))/IMAGINARY(IMDIV(1,\"-27.0349456030742+3.85115333481178i\"))-1)<=1E-13",
            "TRUE",
        ),
        ("=IMSUM(\"i\")", "i"),
        ("=IMSUM(\"-j\")", "-j"),
        ("=IMSUM(\"3\")", "3"),
        ("=IMSUM(\"2.5e3-1.5E-2i\")", "2500-0.015i"),
        ("=IMSUM(\"-4+i\")", "-4+i"),
        ("=IMSUM(\"1e+2+3i\")", "100+3i"),
        // Parsed parts are exact.
        ("=IMREAL(\"2.5e3-1.5E-2i\")=2500", "TRUE"),
        ("=IMAGINARY(\"2.5e3-1.5E-2i\")=-0.015", "TRUE"),
        ("=IMREAL(\"1e+2+3i\")=100", "TRUE"),
        ("=IMAGINARY(\"1e+2+3i\")=3", "TRUE"),
        ("=IMSUM(\"3+4k\")", "#NUM!"),
        ("=IMSUM(\"3 + 4i\")", "#NUM!"),
        ("=IMSUM(\"i3\")", "#NUM!"),
        ("=IMSUM(\"--1\")", "#NUM!"),
        ("=IMSUM(\"1+2i+3i\")", "#NUM!"),
        ("=IMSUM(\"inf\")", "#NUM!"),
        ("=IMSUM(\"4I\")", "#NUM!"),
        ("=IMSUM(\"1+i\",\"1+j\")", "#VALUE!"),
        ("=IMSUM(\"1+j\",2)", "3+j"),
        ("=COMPLEX(1,1,\"k\")", "#VALUE!"),
        ("=IMABS(TRUE)", "#VALUE!"),
        ("=IMDIV(\"1\",\"0\")", "#NUM!"),
        ("=IMLN(\"0\")", "#NUM!"),
        ("=IMARGUMENT(\"0\")", "#DIV/0!"),
        ("=IMSUB(\"1+2i\",\"1+2i\")", "0"),
        // Complex results are text; parts and sizes are numbers.
        ("=TYPE(IMSUB(\"1+2i\",\"1+2i\"))", "2"),
        ("=TYPE(IMABS(\"5+12i\"))", "1"),
        ("=IMSUM(Data!A1:A3)", "6"),
        ("=IMSUM(Data!D1:D3)", "#NUM!"),
        ("=IMPRODUCT(Data!A2:A3,COMPLEX(0,1))", "6i"),
    ]);

    let rounded = [
        ("IMCOS(\"1+i\")", "0.833730025131149-0.988897705762865i"),
        ("IMCOSH(\"4+3i\")", "-27.0349456030742+3.85115333481178i"),
        ("IMCOT(\"4+3i\")", "0.0049011823943045-0.999266927805902i"),
        ("IMCSC(\"4+3i\")", "-0.0754898329158637+0.0648774713706355i"),
        ("IMEXP(\"1+i\")", "1.46869393991589+2.28735528717884i"),
        ("IMLN(\"3+4i\")", "1.6094379124341+0.927295218001612i"),
        ("IMLOG10(\"3+4i\")", "0.698970004336019+0.402719196273373i"),
        ("IMLOG2(\"3+4i\")", "2.32192809488736+1.33780421245098i"),
        ("IMPOWER(\"2+3i\",3)", "-46+9.00000000000001i"),
        ("IMSEC(\"4+3i\")", "-0.0652940278579471-0.0752249603027732i"),
        ("IMSIN(\"4+3i\")", "-7.61923172032141-6.548120040911i"),
        ("IMSINH(\"4+3i\")", "-27.0168132580039+3.85373803791938i"),
        ("IMSQRT(\"1+i\")", "1.09868411346781+0.455089860562227i"),
        ("IMTAN(\"4+3i\")", "0.00490825806749606+1.00070953606723i"),
    ];
    // Published results with 15 significant digits can differ in the last
    // digit with the order of operations, so each part matches to 1E-13 of
    // its own size.
    let cases: Vec<(String, &str)> = rounded
        .iter()
        .flat_map(|(call, published)| {
            ["IMREAL", "IMAGINARY"].map(|part| {
                let near = format!(
                    "=ABS({part}({call})-{part}(\"{published}\"))<=1E-13*ABS({part}(\"{published}\"))"
                );
                (near, "TRUE")
            })
        })
        .collect();
    assert_results_on(&[], &cases);
}

/// The BESSEL examples, values from Abramowitz and Stegun (Tables 9.1 and
/// 9.8) on both sides of each approximation's branch limit, and the remarks.
#[cfg(feature = "analysis")]
#[test]
fn bessel_functions() {
    assert_results(&[
        ("=BESSELI(1.5,1)", "0.981666428±5E-10"),
        ("=BESSELJ(1.9,2)", "0.329925829±5E-10"),
        ("=BESSELK(1.5,1)", "0.277387804±5E-10"),
        ("=BESSELY(2.5,1)", "0.145918138±5E-10"),
        // Within 1E-7, relative to the value when it is above 1.
        ("=BESSELJ(1,0)", "0.7651976865579666±1E-7"),
        ("=BESSELJ(10,0)", "-0.2459357644513483±1E-7"),
        ("=BESSELJ(10,3)", "0.05837937930518681±1E-7"),
        ("=BESSELJ(1,10)", "2.630615123687453E-10±1E-7"),
        ("=BESSELY(1,0)", "0.08825696421567696±1E-7"),
        ("=BESSELY(1,1)", "-0.7812128213002887±1E-7"),
        ("=BESSELY(10,1)", "0.2490154242069539±1E-7"),
        ("=BESSELI(1,0)", "1.2660658777520084±1.2660658777520084E-7"),
        ("=BESSELI(10,1)", "2670.9883037012547±2.6709883037012547E-4"),
        ("=BESSELI(1,3)", "0.0221684249243319±1E-7"),
        ("=BESSELK(1,0)", "0.4210244382407083±1E-7"),
        ("=BESSELK(10,0)", "1.778006231616917E-5±1E-7"),
        ("=BESSELK(0.5,2)", "7.550183551240869±7.550183551240869E-7"),
        ("=BESSELJ(1.9,2.9)=BESSELJ(1.9,2)", "TRUE"),
        ("=BESSELJ(1,-1)", "#NUM!"),
        ("=BESSELY(0,1)", "#NUM!"),
        ("=BESSELK(-1,1)", "#NUM!"),
        ("=BESSELJ(0,2)", "0"),
        ("=BESSELI(0,2)", "0"),
        ("=BESSELJ(-2,1)=-BESSELJ(2,1)", "TRUE"),
        ("=BESSELI(-2,3)=-BESSELI(2,3)", "TRUE"),
        ("=BESSELI(-2,2)=BESSELI(2,2)", "TRUE"),
        ("=BESSELI(Data!F1,0)", "1"),
    ]);
}

/// The CONVERT examples.
#[cfg(feature = "analysis")]
#[test]
fn convert_function() {
    assert_results(&[
        // Within 1E-12 of the value.
        ("=CONVERT(1,\"lbm\",\"kg\")", "0.45359237±4.5359237E-13"),
        ("=CONVERT(68,\"F\",\"C\")", "20±2E-11"),
        ("=CONVERT(2.5,\"ft\",\"sec\")", "#N/A"),
        (
            "=CONVERT(CONVERT(100,\"ft\",\"m\"),\"ft\",\"m\")",
            "9.290304±9.290304E-12",
        ),
        ("=CONVERT(6,\"C\",\"F\")", "42.8±4.28E-11"),
        ("=CONVERT(6,\"tsp\",\"tbs\")", "2±2E-12"),
        ("=CONVERT(6,\"mi\",\"km\")", "9.656064±9.656064E-12"),
        (
            "=CONVERT(6,\"km\",\"mi\")",
            "3.728227153424004±3.728227153424004E-12",
        ),
        ("=CONVERT(6,\"in\",\"ft\")", "0.5±5E-13"),
        (
            "=CONVERT(6,\"cm\",\"in\")",
            "2.362204724409449±2.362204724409449E-12",
        ),
        ("=CONVERT(Data!A1,\"m\",\"cm\")", "100"),
    ]);
}
