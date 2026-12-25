//! Security, depreciation and finance results checked against Excel.

use super::*;

/// The examples of the security and depreciation functions (dates are
/// serials) and the remarks.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn security_functions() {
    assert_results(&[
        (
            "=ACCRINT(39508,39691,39569,0.1,1000,2,0)",
            "16.666667±0.0000005",
        ),
        (
            "=ACCRINT(39512,39691,39569,0.1,1000,2,0,0)",
            "15.555556±0.0000005",
        ),
        (
            "=ACCRINT(39543,39691,39569,0.1,1000,2,0,1)",
            "7.2222222±0.00000005",
        ),
        (
            "=ACCRINTM(39539,39614,0.1,1000,3)",
            "20.54794521±0.000000005",
        ),
        ("=AMORDEGRC(2400,39679,39813,300,1,0.15,1)", "776"),
        ("=AMORLINC(2400,39679,39813,300,1,0.15,0.15)", "360"),
        ("=COUPDAYBS(40568,40862,2,1)", "71"),
        ("=COUPDAYS(40568,40862,2,1)", "181"),
        ("=COUPDAYSNC(40568,40862,2,1)", "110"),
        ("=COUPNCD(40568,40862,2,1)", "40678"),
        ("=COUPNUM(39107,39767,2,1)", "4"),
        ("=COUPPCD(40568,40862,2,1)", "40497"),
        // The page lists maturity 1/1/2048, but its result 0.001038 is the
        // result for 1/1/2038 (serial 50406); 1/1/2048 gives 0.000686. The
        // DURATION page uses the same dates with 1/1/2048, and that example
        // matches.
        ("=DISC(43282,50406,97.975,100,1)", "0.001038±0.0000005"),
        ("=DOLLARDE(1.02,16)", "1.125±0.0005"),
        ("=DOLLARDE(1.1,32)", "1.3125±0.00005"),
        ("=DOLLARFR(1.125,16)", "1.02±0.005"),
        ("=DOLLARFR(1.125,32)", "1.04±0.005"),
        (
            "=DURATION(43282,54058,0.08,0.09,2,1)",
            "10.9191453±0.00000005",
        ),
        (
            "=INTRATE(39493,39583,1000000,1014420,2)",
            "0.05768±0.000005",
        ),
        ("=MDURATION(39448,42370,0.08,0.09,2,1)", "5.736±0.0005"),
        (
            "=ODDFPRICE(39763,44256,39736,39873,0.0785,0.0625,100,2,1)",
            "113.60±0.005",
        ),
        (
            "=ODDFYIELD(39763,44256,39736,39873,0.0575,84.5,100,2,0)",
            "0.0772±0.00005",
        ),
        (
            "=ODDLPRICE(39485,39614,39370,0.0375,0.0405,100,2,0)",
            "99.88±0.005",
        ),
        (
            "=ODDLYIELD(39558,39614,39440,0.0375,99.875,100,2,0)",
            "0.04519±0.000005",
        ),
        ("=PRICE(39493,43054,0.0575,0.065,100,2,0)", "94.63±0.005"),
        ("=PRICEDISC(39494,39508,0.0525,100,2)", "99.80±0.005"),
        ("=PRICEMAT(39493,39551,39397,0.061,0.061,0)", "99.98±0.005"),
        (
            "=RECEIVED(39493,39583,1000000,0.0575,2)",
            "1014584.65±0.005",
        ),
        ("=TBILLEQ(39538,39600,0.0914)", "0.09415±0.000005"),
        ("=TBILLPRICE(39538,39600,0.09)", "98.45±0.005"),
        ("=TBILLYIELD(39538,39600,98.45)", "0.0914±0.00005"),
        ("=VDB(2400,300,3650,0,1)", "1.32±0.005"),
        ("=VDB(2400,300,120,0,1)", "40.00±0.005"),
        ("=VDB(2400,300,10,0,1)", "480.00±0.005"),
        ("=VDB(2400,300,120,6,18)", "396.31±0.005"),
        ("=VDB(2400,300,120,6,18,1.5)", "311.81±0.005"),
        ("=VDB(2400,300,10,0,0.875,1.5)", "315.00±0.005"),
        (
            "=YIELD(39493,42689,0.0575,95.04287,100,2,0)",
            "0.065±0.0005",
        ),
        ("=YIELDDISC(39494,39508,99.795,100,2)", "0.052823±0.0000005"),
        (
            "=YIELDMAT(39522,39755,39394,0.0625,100.0123,0)",
            "0.060954±0.0000005",
        ),
        ("=ISPMT(Data!A1/10,Data!A1,Data!A3,Data!B3)", "-2"),
        (
            "=COUPDAYS(DATE(2011,1,25),DATE(2011,11,15),2,Data!F1)",
            "180",
        ),
        ("=COUPPCD(\"2011-01-25\",\"2011-11-15\",2,1)", "40497"),
        ("=COUPDAYS(40862,40568,2,1)", "#NUM!"),
        ("=COUPDAYS(40568,40862,3,1)", "#NUM!"),
        ("=COUPDAYS(40568,40862,2,5)", "#NUM!"),
        ("=COUPDAYS(-1,40862,2,1)", "#NUM!"),
        ("=PRICE(39493,43054,-0.01,0.065,100,2)", "#NUM!"),
        ("=PRICE(39493,43054,0.0575,0.065,0,2)", "#NUM!"),
        ("=YIELD(39493,42689,0.0575,0,100,2)", "#NUM!"),
        ("=ACCRINT(39569,39691,39508,0.1,1000,2)", "#NUM!"),
        ("=ACCRINTM(39539,39614,0,1000)", "#NUM!"),
        ("=DISC(43282,54058,0,100)", "#NUM!"),
        ("=RECEIVED(39493,39583,1000,4,2)", "#NUM!"),
        ("=TBILLPRICE(39538,39904,0.09)", "#NUM!"),
        ("=TBILLYIELD(39538,39600,0)", "#NUM!"),
        (
            "=ODDFPRICE(39763,44256,39736,39872,0.0785,0.0625,100,2,1)",
            "#NUM!",
        ),
        ("=ODDLPRICE(39370,39614,39485,0.0375,0.0405,100,2)", "#NUM!"),
        ("=DOLLARDE(1.02,0.5)", "#DIV/0!"),
        ("=DOLLARFR(1.02,-1)", "#NUM!"),
        ("=ISPMT(0.1,1,0,1000)", "#DIV/0!"),
        ("=VDB(2400,300,10,2,1)", "#NUM!"),
        ("=AMORDEGRC(2400,39679,39813,300,1,0.5)", "#NUM!"),
        // Microsoft's page calls these lives, 5 and 2.9 years, errors.
        ("=AMORDEGRC(2400,39679,39813,300,1,0.2,1)", "820"),
        ("=AMORDEGRC(2400,39679,39813,300,0,0.35,4)", "459"),
        ("=AMORLINC(2400,39679,39813,300,1,0.15,2)", "#NUM!"),
        // Verified in Excel 16.0.20625: serial 0 is a settlement date, a
        // coupon date before 1900 stops at serial 0 in COUPPCD and COUPDAYBS
        // while COUPDAYS counts the real period, and the functions that
        // need the whole schedule are #NUM!. The actual year length counts
        // 1900 as 365 days.
        ("=COUPPCD(1,DATE(2011,11,15),2,1)", "0"),
        ("=COUPDAYBS(1,DATE(2011,11,15),2,1)", "1"),
        ("=COUPDAYBS(59,DATE(2011,11,15),2,0)", "58"),
        ("=COUPDAYS(0,DATE(2011,11,15),2,1)", "181"),
        ("=COUPDAYS(0,DATE(2011,11,15),2,3)", "182.5"),
        ("=COUPDAYSNC(0,DATE(2011,11,15),2,0)", "135"),
        ("=COUPNCD(0,DATE(2011,11,15),2,1)", "136"),
        ("=COUPNUM(61,DATE(2011,11,15),2,1)", "#NUM!"),
        ("=PRICE(1,DATE(2011,1,15),0.05,0.06,100,2,1)", "#NUM!"),
        (
            "=ACCRINT(2,DATE(2011,1,15),DATE(2011,5,1),0.1,1000,2,0)",
            "#NUM!",
        ),
        ("=DISC(0,DATE(2011,1,15),97,100,1)", "~0.000270162043071"),
        ("=DISC(61,DATE(2011,1,15),97,100,1)", "~0.000270568983946"),
        (
            "=ACCRINTM(0,DATE(2011,1,15),0.1,1000,1)",
            "~11104.4466717188",
        ),
        // Verified in Excel 16.0.20625: the issue must come before settlement.
        (
            "=PRICEMAT(DATE(2008,2,15),DATE(2008,4,13),DATE(2008,2,15),0.061,0.061,0)",
            "#NUM!",
        ),
        (
            "=YIELDMAT(DATE(2008,3,15),DATE(2008,11,3),DATE(2008,4,8),0.0625,100.0123,0)",
            "#NUM!",
        ),
    ]);
}

/// One recorded result (Excel 16.0.20625) for each rule of the bond functions
/// and their day counts.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn bond_periods_and_day_counts() {
    assert_results(&[
        // ACCRINT without the early periods: calc_method FALSE.
        (
            "=ACCRINT(39046,39583,39623,0.1,1000,2,0,FALSE)",
            "108.05555555555554±1E-9",
        ),
        (
            "=ACCRINT(38487,39583,39563,0.1,1000,1,0,FALSE)",
            "94.44444444444444±1E-9",
        ),
        (
            "=ACCRINT(39827,39872,40168,0.1,1000,4,0,FALSE)",
            "93.61111111111111±1E-9",
        ),
        // Whole periods, and the length of those after the first interest date.
        (
            "=ACCRINT(39227,39583,40086,0.1,1000,1,1,TRUE)",
            "234.9726775956284±1E-9",
        ),
        (
            "=ACCRINT(38487,39583,40770,0.1,1000,1,2,TRUE)",
            "625.5555555555555±1E-9",
        ),
        (
            "=ACCRINT(39401,39583,40176,0.1,1000,2,3,TRUE)",
            "212.05479452054794±1E-9",
        ),
        (
            "=ACCRINT(39507,39691,40284,0.1,1000,2,4,TRUE)",
            "213.33333333333334±1E-9",
        ),
        // A first interest date before the issue date.
        (
            "=ACCRINT(40663,40052,41342,0.1,1000,2,1,TRUE)",
            "185.6353591160221±1E-9",
        ),
        (
            "=ACCRINT(42993,41847,44066,0.1,1000,4,1,FALSE)",
            "294.7802197802198±1E-9",
        ),
        // Maturities on the 30th: a coupon date in February does not move the others.
        ("=COUPNCD(46295,46903,4,4)", "46356"),
        ("=COUPPCD(46033,46263,4,0)", "45990"),
        ("=COUPDAYSNC(45060,45899,2,4)", "106"),
        ("=COUPDAYS(44727,45716,2,1)", "181"),
        (
            "=PRICE(46109,47725,0.05,0.04,100,4,1)",
            "104.03415558098214±1E-9",
        ),
        (
            "=DURATION(46109,47725,0.05,0.04,4,1)",
            "3.991474283914145±1E-9",
        ),
        (
            "=ODDFPRICE(44772,45899,44570,44803,0.05,0.04,100,2,4)",
            "102.8636410138865±1E-9",
        ),
        (
            "=ODDFPRICE(45577,45806,45539,45625,0.05,0.04,100,4,4)",
            "100.61842425131863±1E-9",
        ),
        (
            "=ODDLPRICE(46295,46903,46170,0.05,0.04,100,4,4)",
            "101.45659722222221±1E-9",
        ),
        // The last coupon period.
        (
            "=YIELD(47833,47907,0.05,97,100,1,0)",
            "0.19944979367262763±1E-9",
        ),
        (
            "=YIELD(46684,46691,0.05,97,100,2,3)",
            "1.6368840967403049±1E-9",
        ),
        (
            "=YIELD(46106,46280,0.05,97,100,2,2)",
            "0.11679339091714123±1E-9",
        ),
        // The ends of the calendar, and numbers too large for a discount.
        (
            "=ACCRINT(2958085,2958115,2958297,0.1,1000,2,0,TRUE)",
            "#NUM!",
        ),
        (
            "=ACCRINT(2958085,2958115,2958297,0.1,1000,2,0,FALSE)",
            "58.333333333333336±1E-9",
        ),
        ("=ACCRINT(44000,0,44300,0.05,1000,2,0,TRUE)", "#NUM!"),
        (
            "=ODDFPRICE(39763,44256,60,39873,0.0785,0.0625,100,2,1)",
            "#NUM!",
        ),
        (
            "=ODDFPRICE(39763,44256,61,39873,0.0785,0.0625,100,2,1)",
            "97.79993559253±1E-9",
        ),
        ("=ODDLPRICE(39485,39614,107,0.0375,0.0405,100,2,0)", "#NUM!"),
        (
            "=ODDLPRICE(39485,39614,167,0.0375,0.0405,100,2,0)",
            "94.164563617245±1E-9",
        ),
        (
            "=ODDLPRICE(2958155,2958297,2958115,0.0375,0.0405,100,2,0)",
            "#NUM!",
        ),
        (
            "=PRICE(44000,45000,0.05,1E55,100,2,0)",
            "-1.2916666666666667±1E-9",
        ),
        ("=PRICE(44000,45000,0.05,1E60,100,2,0)", "#NUM!"),
        ("=DURATION(44000,45000,0.05,1E60,2,0)", "#NUM!"),
        (
            "=ODDFPRICE(39763,44256,39736,39873,0.0785,0.0625,0,2,1)",
            "#NUM!",
        ),
        ("=ODDLPRICE(39485,39614,39370,0.0375,0.0405,0,2,0)", "#NUM!"),
        // Day counts: February, 1900, the order of the dates, and rounding to the second.
        ("=DAYS360(44985,45351)", "359"),
        ("=DAYS360(44985,45291)", "300"),
        ("=DAYS360(45351,45351)", "-1"),
        ("=DAYS360(45000,45100+0.9999943)", "99"),
        ("=DAY(45000+0.9999942)", "15"),
        ("=DAY(45000+0.9999943)", "16"),
        ("=DAY(-0.000001)", "#NUM!"),
        ("=YEARFRAC(45000,45100+0.999999)", "0.2722222222222222±1E-9"),
        ("=YEARFRAC(0,45400,1)", "124.29910636060978±1E-9"),
        ("=YEARFRAC(45474,45292,1)", "0.4972677595628415±1E-9"),
        // Which argument is read first.
        ("=DISC(1234567890123456,44300,95,100,\"abc\")", "#VALUE!"),
        ("=COUPDAYS(1234567890123456,45000,\"abc\",0)", "#NUM!"),
    ]);
}

/// The examples of the annuity, depreciation and cash-flow functions,
/// dates and references read as numbers, and the domain and convergence
/// errors of the remarks.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn finance_functions() {
    assert_results(&[
        ("=NPER(0.12/12,-100,-1000,10000,1)", "~59.6738657"),
        ("=NPER(0.12/12,-100,-1000,10000)", "~60.0821229"),
        ("=NPER(0.12/12,-100,-1000)", "~-9.57859404"),
        ("=CUMIPMT(0.09/12,30*12,125000,13,24,0)", "~-11135.23213"),
        ("=CUMIPMT(0.09/12,30*12,125000,1,1,0)", "~-937.50000000"),
        ("=CUMPRINC(0.09/12,30*12,125000,13,24,0)", "~-934.1071234"),
        ("=CUMPRINC(0.09/12,30*12,125000,1,1,0)", "~-68.27827118"),
        ("=DB(1000000,100000,6,1,7)", "186083.33±0.005"),
        ("=DB(1000000,100000,6,2,7)", "259639.42±0.005"),
        ("=DB(1000000,100000,6,7,7)", "15845.10±0.005"),
        ("=DDB(2400,300,10,1)", "~480.000000000000"),
        ("=DDB(2400,300,10,10)", "~22.12254720"),
        ("=EFFECT(0.0525,4)", "~0.0535427"),
        ("=NOMINAL(0.053543,4)", "~0.05250032"),
        ("=RRI(96,10000,11000)", "~0.0009933"),
        ("=PDURATION(0.025,2000,2200)", "3.86±0.005"),
        ("=SLN(30000,7500,10)", "~2250.000000000000"),
        ("=SYD(30000,7500,10,1)", "4090.91±0.005"),
        ("=SYD(30000,7500,10,10)", "409.09±0.005"),
        ("=NPER(0,-10,100)", "~10.000000000000"),
        ("=EFFECT(0.0525,4.9)", "~0.0535427"),
        ("=CUMIPMT(0.1,3,100,1,1,1)", "~0.000000000000"),
        ("=DDB(100,20,2,2,4)", "~0.000000000000"),
        ("=RRI(2,-100,-121)", "~0.100000000000"),
        ("=NPER(0,0,100)", "#DIV/0!"),
        ("=NPER(0.1,0,100,100)", "#NUM!"),
        ("=CUMIPMT(0,12,100,1,12,0)", "#NUM!"),
        ("=CUMPRINC(0.1,0,100,1,1,0)", "#NUM!"),
        ("=CUMIPMT(0.1,12,-100,1,12,0)", "#NUM!"),
        ("=CUMPRINC(0.1,12,100,0,12,0)", "#NUM!"),
        ("=CUMIPMT(0.1,12,100,4,3,0)", "#NUM!"),
        ("=CUMPRINC(0.1,12,100,1,13,0)", "#NUM!"),
        ("=CUMIPMT(0.1,12,100,1,12,2)", "#NUM!"),
        ("=DB(100,10,5,1,13)", "#NUM!"),
        ("=DB(-100,10,5,1)", "#NUM!"),
        ("=DDB(100,10,5,6)", "#NUM!"),
        ("=DDB(100,10,5,1,0)", "#NUM!"),
        ("=EFFECT(0,4)", "#NUM!"),
        ("=NOMINAL(0.1,0.9)", "#NUM!"),
        ("=RRI(0,100,110)", "#NUM!"),
        ("=RRI(2,0,100)", "#NUM!"),
        ("=RRI(2,100,-110)", "#NUM!"),
        ("=PDURATION(0,100,110)", "#NUM!"),
        ("=PDURATION(0.1,100,0)", "#NUM!"),
        ("=SLN(100,10,0)", "#DIV/0!"),
        ("=SYD(100,10,5,6)", "#NUM!"),
        ("=EFFECT(\"bad\",4)", "#VALUE!"),
        ("=SLN(100,10)", "#VALUE!"),
    ]);
    // The XNPV, XIRR, MIRR and FVSCHEDULE examples.
    assert_results_on(
        &[
            &["-10000", "39448", "-120000", "0.09"],
            &["2750", "39508", "39000", "0.11"],
            &["4250", "39751", "30000", "0.1"],
            &["3250", "39859", "21000"],
            &["2750", "39904", "37000"],
            &["", "", "46000"],
        ],
        &[
            ("=XNPV(0.09,A1:A5,B1:B5)", "2086.65±0.005"),
            ("=XIRR(A1:A5,B1:B5)", "0.373362535±1E-8"),
            ("=XIRR(A1:A5,B1:B5,0.1)", "0.373362535±1E-8"),
            ("=MIRR(C1:C6,0.1,0.12)", "0.1260941304±1E-9"),
            ("=FVSCHEDULE(1,D1:D4)", "~1.33090"),
        ],
    );
    // Dates are truncated to whole days; text in a cash flow range is
    // skipped and a logical value is refused.
    assert_results_on(
        &[
            &["-100", "1.9", "-100", "1", "-100", "-100"],
            &["110", "366.9", "55", "366", "90", "ignored"],
            &["", "", "55", "366", "", "=TRUE()"],
            &["", "", "", "", "", "121"],
        ],
        &[
            ("=XNPV(0.1,A1:A2,B1:B2)", "~0.000000000"),
            ("=XNPV(0.1,C1:C3,D1:D3)", "~0.000000000"),
            ("=XIRR(E1:E2,D1:D2)", "~-0.100000000"),
            ("=MIRR(F1:F5,0.1,0.1)", "~0.210000000000"),
            ("=FVSCHEDULE(1,F1:F5)", "#VALUE!"),
        ],
    );
    assert_results_on(
        &[
            &["-100", "1", "2", "1", "1", "100", "1", "0.1", "", "0.1"],
            &[
                "110", "366", "1", "2958466", "bad", "110", "1", "=TRUE()", "", "=1/0",
            ],
        ],
        &[
            ("=FVSCHEDULE(1,H1:H2)", "#VALUE!"),
            ("=MIRR(F1:F2,0.1,0.1)", "#DIV/0!"),
            ("=XNPV(0.1,A1:A2,C1:C2)", "#NUM!"),
            ("=XNPV(0.1,A1:A2,B1)", "#NUM!"),
            ("=XNPV(0.1,A1:A2,D1:D2)", "#VALUE!"),
            ("=XNPV(0.1,A1:A2,E1:E2)", "#VALUE!"),
            ("=XIRR(F1:F2,B1:B2)", "#NUM!"),
            ("=XIRR(A1:A2,G1:G2)", "#NUM!"),
            ("=XIRR(A1:A2,B1:B2,-1)", "#NUM!"),
            ("=XIRR(A1:A2,B1:B2,10^100)", "#NUM!"),
            ("=FVSCHEDULE(1,J1:J2)", "#DIV/0!"),
            // Verified in Excel 16.0.20625: XNPV's rate must be positive,
            // and a salvage above the cost depreciates the whole difference
            // in the first period.
            ("=XNPV(0,{-100,110},{39448,39508})", "#NUM!"),
            ("=XNPV(-0.1,{-100,110},{39448,39508})", "#NUM!"),
            ("=VDB(0,300,10,0,1)", "-300"),
            ("=VDB(100,300,10,0,0.5)", "-100"),
            ("=VDB(100,300,10,2,3)", "0"),
            ("=VDB(250,300,10,0,10)", "-50"),
            ("=VDB(100,300,10,0,1,2,TRUE)", "0"),
        ],
    );
}

/// Recorded in Excel 16.0.20625. The largest exponent that DDB multiplies out
/// belongs to period 2^32 - 1, and the next period goes through the logarithm.
#[test]
fn depreciation_in_tiny_and_huge_periods() {
    assert_results(&[
        ("=DDB(1000,100,5,1E-17,2)", "400"),
        ("=DDB(1000,100,5,1E-300,2)", "400"),
        ("=DDB(1000,100,5,0.5,2)", "400"),
        ("=DDB(1000,100,5,1.5,2)", "309.83866769659335"),
        ("=VDB(1000,100,5,1E-17,1,2)", "400"),
        ("=VDB(1000,100,5,1E-17,1,2,TRUE)", "400"),
        (
            "=DDB(1000,0,3E9,2147483649,2)*1E7",
            "1.5927532019559949±1E-14",
        ),
        (
            "=DDB(1000,0,1E10,4294967295,2)*1E8",
            "8.47176387584473±1E-13",
        ),
        (
            "=DDB(1000,0,1E10,4294967296,2)*1E8",
            "8.471763931818514±1E-13",
        ),
    ]);
}

/// Long lives, recorded in Excel 16.0.20625, to the last digit up to a
/// million periods. The last two lives are longer than Excel runs in a
/// reasonable time: their whole depreciation is the cost less the salvage.
#[test]
fn depreciation_over_long_lives() {
    assert_results(&[
        ("=VDB(1000,10,1E6,0,1E6)", "990.0000000000532"),
        ("=VDB(1000,10,1E6,1E6-10,1E6)", "0.007154759688697672"),
        ("=VDB(1000,10,1E3,1E3/3,1E3/2,2,TRUE)", "145.56347185101544"),
        ("=DDB(1000,10,1E6,1E6/2)", "0.0007357596181264272"),
        (
            "=AMORLINC(1000,39679,39813,0,1E6,1E-6,1)",
            "0.0006338965163363922",
        ),
        ("=AMORLINC(1000,1,2,0,1E9,1E-9)", "0.0000010000000000000002"),
        ("=AMORDEGRC(1000,39679,39813,0,1E6,1E-6,1)", "0"),
        // A period below 1 gives the value left after the first one, and a
        // rate of 0 is no rate.
        ("=AMORDEGRC(1000,39679,39813,0,0.5,0.1,1)", "908"),
        ("=AMORDEGRC(1000,39679,39813,0,1,0,1)", "#NUM!"),
        ("=AMORLINC(1000,39679,39813,0,1,0,1)", "#NUM!"),
        ("=VDB(1000,10,1E12,0,1E12)", "990±0.000001"),
        ("=VDB(1000,10,1E12,0,1E12,2,TRUE)", "864.6647168±0.0000001"),
    ]);
}

/// YIELD searches from Excel's estimate, so it ends in `#NUM!` for the same
/// extreme bonds, at a coupon of 15 and not at 14.
#[test]
fn yield_gives_up_where_excel_does() {
    assert_results(&[
        (
            "=YIELD(44000,45000,14,95,100,2,0)",
            "6.45667089381456±0.0000000001",
        ),
        ("=YIELD(44000,45000,15,95,100,2,0)", "#NUM!"),
        ("=YIELD(44000,45000,20,95,100,2,0)", "#NUM!"),
        ("=YIELD(44000,45000,20,95,100,4,0)", "18.98539±0.000005"),
        // A redemption far below the price.
        (
            "=YIELD(44000,45000,0.05,95,10,2,0)",
            "-0.527444044154899±0.0000000001",
        ),
        ("=YIELD(44000,45000,0.05,95,8,2,0)", "#NUM!"),
        ("=YIELD(44000,45000,0.05,30,3,2,0)", "-0.28172±0.000005"),
        ("=YIELD(44000,45000,0.05,30,1,2,0)", "#NUM!"),
        // A price far above it.
        (
            "=YIELD(44000,45000,0.05,2000,100,2,0)",
            "-0.830066582633036±0.0000000001",
        ),
        ("=YIELD(44000,44200,0.05,95,3,2,0)", "#NUM!"),
    ]);
}

/// PV and FV go through `1 + rate` and lose the digits of a tiny rate, while
/// PMT and IPMT keep them. PPMT doesn't lose a principal that is tiny beside
/// the payment.
#[test]
fn loans_at_extreme_rates_and_terms() {
    assert_results(&[
        ("=PV(1E-300,10,-100,50,0)", "-50"),
        (
            "=PV(1E-10,10,-100,50,0)",
            "950.0000817903708±0.000000000001",
        ),
        ("=FV(1E-10,10,-100,50,0)", "950.000082690371±0.000000000001"),
        (
            "=PMT(1E-10,10,1000,50,0)",
            "-105.00000005275001±0.000000000001",
        ),
        ("=PPMT(1234,1,10,1000,0,0)", "-1.4950151157750045E-25±1E-38"),
        (
            "=PPMT(0.05,1,1234,1000,0,0)",
            "-3.5593848863442673E-25±1E-36",
        ),
        // Half a period, and what is still owed when only a sliver is left.
        (
            "=PPMT(0.05,1,0.5,1000,0,0)",
            "-2024.695076595959±0.00000000001",
        ),
        ("=IPMT(0.05,1,0.5,1000,0,0)", "-50±0.0000000000001"),
        ("=IPMT(0.05,1,0,1000,0,0)", "#NUM!"),
        ("=IPMT(0.05,1,10,1000,1E+307,0)", "0"),
        // No payment at a rate of -100% or below, but a present value.
        ("=PMT(-1,10,1000,50,0)", "#NUM!"),
        ("=PMT(-2.5,10,1000,50,0)", "#NUM!"),
        ("=IPMT(-2.5,1,10,1000,0,0)", "#NUM!"),
        ("=PV(-2.5,10,-100,50,0)", "-40.1734±0.00005"),
    ]);
}

/// RATE takes the steps of Excel's search, so it ends on the same digits and
/// finds nothing where Excel finds nothing.
#[test]
fn rate_searches_as_excel_does() {
    assert_results(&[
        ("=RATE(10,-100,800,0,0,0)", "0.0427749780347±0.000000000001"),
        ("=RATE(10,-100,800,0,0,59)", "0.04277497804213866±1E-14"),
        ("=RATE(10,-100,800,0,0,32768)", "0.04277497803511212±1E-14"),
        // The payments never pay the loan back within the numbers: 187 steps
        // towards -100%.
        ("=RATE(10,0,800,0,0,0.1)", "-0.999998742518659±1E-14"),
        // Before its first period.
        (
            "=RATE(-8.519,-120,800,-2,0,0.28820695407977653)",
            "60.00000000001478±0.000000000001",
        ),
        // One more step, as the balance is still above 1E-7.
        (
            "=RATE(48,-200,8000,0,0,0.1)",
            "0.007701472488201368±0.00000000000001",
        ),
        // The last digits of a balance this large never get below 1E-7.
        ("=RATE(360,-59955.05,10000000)", "0.005±0.00000001"),
        // There is a rate, but the search leaves its reach.
        ("=RATE(59,-100,800,0,0,0.1)", "#NUM!"),
        ("=RATE(10,-100,1,0,0,0.1)", "#NUM!"),
        ("=RATE(0.5,-100,800,0,0,0.1)", "#NUM!"),
        // It takes 210 steps, or stops where the cashflows don't cancel.
        ("=RATE(10,-100,800,0,0,2958465)", "#NUM!"),
        ("=RATE(10,-100,800,1234,0,0.1)", "#NUM!"),
        // -100% itself.
        ("=RATE(10,-120,-95.049,0,14,1)", "#NUM!"),
    ]);
}

#[test]
fn finance_functions_refuse_what_excel_refuses() {
    assert_results(&[
        ("=TBILLEQ(44000,44200,1)", "2.0901±0.00005"),
        ("=TBILLEQ(44000,44200,2)", "#NUM!"),
        ("=DB(1000,100,2147483647,1,6)", "0"),
        ("=DB(1000,100,2147483648,1,6)", "#NUM!"),
        ("=DB(1000,10,1E+12,500000000000)", "0"),
        ("=DDB(1000,100,5,1,1E+15)", "900"),
        ("=DDB(1000,100,5,1,1E+307)", "#NUM!"),
        ("=VDB(1000,100,5,0,2,1E+307,FALSE)", "#NUM!"),
        ("=SYD(1000,-1,5,1)", "#NUM!"),
        ("=ISPMT(0.05,1,1E+15,1000)", "-50±0.0000000000001"),
        ("=ISPMT(0.05,1,1E+307,1000)", "#NUM!"),
        ("=MIRR({-100;30;50;60},1E+307,0.07)", "#NUM!"),
        (
            "=XNPV(1E+307,{-100;30;50;60},{45000;45100;45300;45500})",
            "#NUM!",
        ),
        (
            "=ACCRINT(44000,44180,44300,0.05,1000,2,0,TRUE)",
            "41.11111111111111±0.0000000001",
        ),
        (
            "=ACCRINT(44000,44180,44300,0.05,1000,2,0,\"TRUE\")",
            "#VALUE!",
        ),
        ("=EFFECT(0.05,1E+15)", "0"),
        ("=EFFECT(0.05,2147483647)", "0.05127129680425857±1E-16"),
        ("=NOMINAL(0.05,2147483647)", "0.048789978004624146±1E-16"),
    ]);
}

/// Ordinary loans, recorded in Excel 16.0.20625: from 10,000 to 1E12, paid by
/// day, month and year, with payments at the start and another first guess.
/// The searches of many long loans end in `#NUM!`.
#[test]
fn rate_of_ordinary_loans() {
    let cases: Vec<_> = include_str!("recorded_loans.tsv")
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect();
    assert_eq!(cases.len(), 92);
    assert_results(&cases);
}
