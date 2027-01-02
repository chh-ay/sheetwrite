//! Statistics results checked against Excel: the legacy names, the hypothesis tests, the distributions and the descriptive statistics.

use super::*;

/// The legacy statistics names: their examples, closed forms worked by
/// hand, their remarks, and references read like their successors.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn legacy_statistics_names() {
    assert_results(&[
        ("=BETADIST(2,8,10,1,3)", "~0.6854706"),
        ("=BETAINV(0.685470581,8,10,1,3)", "~2"),
        ("=BINOMDIST(6,10,0.5,0)", "~0.2050781"),
        ("=CHIDIST(18.307,10)", "~0.0500006"),
        ("=CHIINV(0.050001,10)", "~18.306973"),
        ("=CONFIDENCE(0.05,2.5,50)", "0.6929519121748386"),
        ("=CRITBINOM(6,0.5,0.75)", "4"),
        ("=EXPONDIST(0.2,10,1)", "~0.86466472"),
        ("=EXPONDIST(0.2,10,0)", "~1.35335283"),
        ("=FDIST(15.2069,6,4)", "~0.01"),
        ("=FINV(0.01,6,4)", "~15.206865"),
        ("=GAMMADIST(10.00001131,9,2,0)", "~0.032639"),
        ("=GAMMADIST(10.00001131,9,2,1)", "~0.068094"),
        ("=GAMMAINV(0.068094,9,2)", "~10.0000112"),
        ("=HYPGEOMDIST(1,4,8,20)", "~0.3633"),
        ("=LOGINV(0.039084,3.5,1.2)", "4.000025218680638"),
        ("=LOGNORMDIST(4,3.5,1.2)", "~0.0390836"),
        ("=NEGBINOMDIST(10,5,0.25)", "~0.05504866"),
        ("=NORMDIST(42,40,1.5,1)", "~0.9087888"),
        ("=NORMDIST(42,40,1.5,0)", "~0.10934"),
        ("=NORMINV(0.908789,40,1.5)", "42.00000200956616"),
        ("=NORMSDIST(1.333333)", "~0.908788726"),
        ("=NORMSINV(0.908789)", "1.3333346730441071"),
        ("=POISSON(2,5,1)", "~0.124652"),
        ("=POISSON(2,5,0)", "~0.084224"),
        ("=TDIST(1.959999998,60,2)", "~0.054645"),
        ("=TDIST(1.959999998,60,1)", "~0.027322"),
        ("=TINV(0.05464493,60)", "~1.96"),
        ("=WEIBULL(105,20,100,1)", "~0.929581"),
        ("=WEIBULL(105,20,100,0)", "~0.035589"),
        // Tensile strength samples of the STDEV, STDEVP, VAR and VARP pages.
        (
            "=STDEV({1345,1301,1368,1322,1310,1370,1318,1350,1303,1299})",
            "~27.46392",
        ),
        (
            "=STDEVP({1345,1301,1368,1322,1310,1370,1318,1350,1303,1299})",
            "~26.05456",
        ),
        (
            "=VAR({1345,1301,1368,1322,1310,1370,1318,1350,1303,1299})",
            "~754.2667",
        ),
        (
            "=VARP({1345,1301,1368,1322,1310,1370,1318,1350,1303,1299})",
            "~678.84",
        ),
        ("=MODE({5.6,4,4,3,2,4})", "4"),
        // C(4,2) C(6,1) / C(10,3) = 36 / 120; one failure before the second
        // success is C(2,1) 0.5^3 = 1/4.
        ("=HYPGEOMDIST(2,3,4,10)", "~0.300000000000"),
        ("=NEGBINOMDIST(1,2,0.5)", "~0.250000000000"),
        // Recorded in Excel 16.0.20625: a certain or impossible success.
        ("=NEGBINOMDIST(2,4,1)", "#NUM!"),
        ("=NEGBINOMDIST(2,4,0)", "#NUM!"),
        ("=CRITBINOM(10,1,0.3)", "#NUM!"),
        // With probability 1/2 and 4 trials the cumulative probabilities are
        // 1/16, 5/16, 11/16, 15/16 and 1.
        ("=CRITBINOM(4,0.5,0.0625)", "0"),
        ("=CRITBINOM(4,0.5,0.07)", "1"),
        ("=CRITBINOM(4,0.5,0.7)", "3"),
        ("=CRITBINOM(4,0.5,0.9999)", "4"),
        ("=CRITBINOM(1E9,0.5,0.5)", "500000000"),
        ("=BETADIST(0.5,0,2)", "#NUM!"),
        ("=BETADIST(0.5,2,2,1,1)", "#NUM!"),
        ("=BETADIST(3.5,8,10,1,3)", "#NUM!"),
        ("=CRITBINOM(-1,0.5,0.5)", "#NUM!"),
        ("=CRITBINOM(4,1.5,0.5)", "#NUM!"),
        ("=CRITBINOM(4,0.5,-0.5)", "#NUM!"),
        ("=CRITBINOM(4,0.5,0)", "#NUM!"),
        ("=CRITBINOM(4,0.5,1)", "#NUM!"),
        ("=HYPGEOMDIST(5,4,8,20)", "0"),
        ("=HYPGEOMDIST(1,21,8,20)", "#NUM!"),
        ("=HYPGEOMDIST(1,4,0,20)", "0"),
        ("=HYPGEOMDIST(1,-0.002,8,20)", "#NUM!"),
        ("=HYPGEOMDIST(0,15,8,20)", "0"),
        ("=LOGNORMDIST(0,3.5,1.2)", "#NUM!"),
        ("=LOGNORMDIST(4,3.5,0)", "#NUM!"),
        ("=NEGBINOMDIST(-1,5,0.25)", "#NUM!"),
        ("=NEGBINOMDIST(10,0.5,0.25)", "#NUM!"),
        ("=NEGBINOMDIST(10,5,1.5)", "#NUM!"),
        ("=TDIST(1,0.5,1)", "#NUM!"),
        ("=CHIDIST(-1,10)", "#NUM!"),
        ("=FINV(1.5,6,4)", "#NUM!"),
        ("=TINV(0,60)", "#NUM!"),
        ("=NORMSDIST(\"one\")", "#VALUE!"),
        ("=TDIST(1,2,TRUE)=TDIST(1,2,1)", "TRUE"),
        ("=STDEV({1})", "#DIV/0!"),
        ("=STDEV(Data!A1:A3)", "1"),
        ("=VAR(Report:Data!C1:C3)", "1"),
        ("=MODE((Data!A1:A2,Data!A2:A3))", "2"),
        ("=VARP(Data!D1:D3,Data!A1)", "4"),
        ("=ZTEST(Data!D2:D3,1)", "#N/A"),
        ("=CHITEST(Data!A1:A3,Data!B1:B2)", "#N/A"),
        // Verified in Excel 16.0.20625.
        ("=BETAINV(1,8,10)", "#NUM!"),
        ("=PERCENTILE(Data!D2,0.3)", "#NUM!"),
        ("=QUARTILE(Data!D2,1)", "#NUM!"),
        ("=PERCENTRANK(Data!D2,2)", "#N/A"),
    ]);
}

/// The CHISQ.TEST, F.TEST, T.TEST and Z.TEST pages publish the same examples
/// as the Excel 2007 names, so each example checks both names.
#[test]
fn hypothesis_tests() {
    // A1:B3 observed and C1:D3 expected counts (CHITEST), E and F the FTEST
    // samples, G and H the TTEST samples, I the ZTEST sample.
    let data: &[&[&str]] = &[
        &["58", "35", "45.35", "47.65", "6", "20", "3", "6", "3"],
        &["11", "25", "17.56", "18.44", "7", "28", "4", "19", "6"],
        &["10", "23", "16.09", "16.91", "9", "31", "5", "3", "7"],
        &["", "", "", "", "15", "38", "8", "2", "8"],
        &["", "", "", "", "21", "40", "9", "14", "6"],
        &["", "", "", "", "", "", "1", "4", "5"],
        &["", "", "", "", "", "", "2", "5", "4"],
        &["", "", "", "", "", "", "4", "17", "2"],
        &["", "", "", "", "", "", "5", "1", "1"],
        &["", "", "", "", "", "", "", "", "9"],
    ];
    assert_results_on(
        data,
        &[
            ("=CHITEST(A1:B3,C1:D3)", "~0.0003082"),
            ("=CHISQ.TEST(A1:B3,C1:D3)", "~0.0003082"),
            ("=FTEST(E1:E5,F1:F5)", "~0.64831785"),
            ("=F.TEST(E1:E5,F1:F5)", "~0.64831785"),
            ("=TTEST(G1:G9,H1:H9,2,1)", "~0.196016"),
            ("=T.TEST(G1:G9,H1:H9,2,1)", "~0.196016"),
            ("=ZTEST(I1:I10,4)", "~0.090574"),
            ("=Z.TEST(I1:I10,4)", "~0.090574"),
            ("=ZTEST(I1:I10,6)", "~0.863043"),
            ("=Z.TEST(I1:I10,6)", "~0.863043"),
            // Means 2 and 5, variances 1 and 4: the pooled statistic 3 /
            // sqrt(5/3) has 4 degrees of freedom and Welch's 50/17. The
            // two-tailed values come from a quadrature of the t density.
            ("=TTEST({1,2,3},{3,5,7},2,2)", "~0.0808001372189"),
            ("=TTEST({1,2,3},{3,5,7},2,3)", "~0.1044788866847"),
            ("=TTEST({1,2,3},{1,2},2,1)", "#N/A"),
            ("=TTEST(G1:G9,H1:H9,3,1)", "#NUM!"),
            ("=TTEST(G1:G9,H1:H9,2,4)", "#NUM!"),
            ("=TTEST(G1:G9,H1:H9,0,2)", "#NUM!"),
            (
                "=CHITEST(A1:B3,{45.35,47.65,17.56;18.44,16.09,16.91})",
                "#N/A",
            ),
            ("=FTEST({1},F1:F5)", "#DIV/0!"),
            ("=FTEST({2,2},F1:F5)", "#DIV/0!"),
        ],
    );
}

/// The example of each distribution function's Microsoft Support page.
/// `distributions.rs` checks that every function in the family has one.
pub(in crate::eval) const DISTRIBUTION_EXAMPLES: &[(&str, &str)] = &[
    ("=BETA.DIST(2,8,10,1,1,3)", "~0.6854706"),
    ("=BETA.DIST(2,8,10,0,1,3)", "~1.4837646"),
    ("=BETA.INV(0.685470581,8,10,1,3)", "~2"),
    ("=BINOM.DIST(6,10,0.5,0)", "~0.2050781"),
    ("=CHISQ.DIST(0.5,1,1)", "~0.52049988"),
    ("=CHISQ.DIST(2,3,0)", "~0.20755375"),
    ("=CHISQ.DIST.RT(18.307,10)", "~0.0500006"),
    ("=CHISQ.INV(0.93,1)", "~3.283020286"),
    ("=CHISQ.INV(0.6,2)", "~1.832581464"),
    ("=CHISQ.INV.RT(0.050001,10)", "~18.306973"),
    ("=CONFIDENCE.NORM(0.05,2.5,50)", "0.6929519121748386"),
    ("=CONFIDENCE.T(0.05,1,50)", "~0.284196855"),
    ("=EXPON.DIST(0.2,10,1)", "~0.86466472"),
    ("=EXPON.DIST(0.2,10,0)", "~1.35335283"),
    ("=F.DIST(15.2069,6,4,1)", "~0.99"),
    ("=F.DIST(15.2069,6,4,0)", "~0.0012238"),
    ("=F.DIST.RT(15.2068649,6,4)", "~0.01"),
    ("=F.INV(0.01,6,4)", "~0.10930991"),
    ("=F.INV.RT(0.01,6,4)", "~15.20686"),
    ("=FISHER(0.75)", "~0.9729551"),
    ("=FISHERINV(0.972955)", "~0.75"),
    ("=GAMMA(2.5)", "~1.329"),
    ("=GAMMA(-3.75)", "~0.268"),
    ("=GAMMA.DIST(10.00001131,9,2,0)", "~0.032639"),
    ("=GAMMA.DIST(10.00001131,9,2,1)", "~0.068094"),
    ("=GAMMA.INV(0.068094,9,2)", "~10.0000112"),
    ("=GAMMALN(4)", "~1.7917595"),
    ("=GAMMALN.PRECISE(4)", "~1.7917595"),
    ("=GAUSS(2)", "~0.47725"),
    ("=LOGNORM.DIST(4,3.5,1.2,1)", "~0.0390836"),
    ("=LOGNORM.DIST(4,3.5,1.2,0)", "~0.0176176"),
    ("=LOGNORM.INV(0.039084,3.5,1.2)", "4.000025218680638"),
    ("=NORM.DIST(42,40,1.5,1)", "~0.9087888"),
    ("=NORM.DIST(42,40,1.5,0)", "~0.10934"),
    ("=NORM.INV(0.908789,40,1.5)", "42.00000200956616"),
    ("=NORM.S.DIST(1.333333,1)", "~0.908788726"),
    ("=NORM.S.DIST(1.333333,0)", "~0.164010148"),
    ("=NORM.S.INV(0.908789)", "1.3333346730441071"),
    ("=PHI(0.75)", "~0.301137432"),
    ("=POISSON.DIST(2,5,1)", "~0.124652"),
    ("=POISSON.DIST(2,5,0)", "~0.084224"),
    ("=STANDARDIZE(42,40,1.5)", "~1.33333333"),
    ("=T.DIST(60,1,1)", "~0.99469533"),
    ("=T.DIST(8,3,0)", "~0.00073691"),
    ("=T.DIST.2T(1.959999998,60)", "~0.054645"),
    ("=T.DIST.RT(1.959999998,60)", "~0.027322"),
    ("=T.INV(0.75,2)", "~0.8164966"),
    ("=T.INV.2T(0.546449,60)", "~0.606533076"),
    ("=WEIBULL.DIST(105,20,100,1)", "~0.929581"),
    ("=WEIBULL.DIST(105,20,100,0)", "~0.035589"),
];

/// Closed forms in the far tails and at inverse endpoints of the
/// distribution functions, and the domain rules of the remarks.
#[test]
fn distribution_functions() {
    assert_results(DISTRIBUTION_EXAMPLES);
    assert_results(&[
        // Independent closed forms: df=2 chi-square and shape=1 gamma are
        // exponential; df=1 Student is Cauchy; unit beta parameters are uniform.
        ("=ABS(CHISQ.DIST.RT(100,2)-EXP(-50))<=1E-35", "TRUE"),
        ("=ABS(CHISQ.INV.RT(1E-20,2)+2*LN(1E-20))<=1E-11", "TRUE"),
        ("=ABS(GAMMA.INV(0.25,1,3)+3*LN(0.75))<=1E-12", "TRUE"),
        ("=ABS(T.INV(0.75,1)-1)<=1E-13", "TRUE"),
        ("=T.INV.2T(1,3)", "0"),
        ("=ABS(BETA.INV(1E-20,1,1)-1E-20)<=1E-32", "TRUE"),
        ("=NORM.S.INV(0.5)", "0"),
        ("=ABS(GAMMA(-0.5)+2*SQRT(PI()))<=1E-13", "TRUE"),
        ("=ABS(BINOM.DIST(2.9,4.8,0.5,0)-0.375)<=1E-14", "TRUE"),
        ("=POISSON.DIST(0,0,1)", "1"),
        ("=WEIBULL.DIST(0,1,2,0)", "0"),
        ("=ABS(T.DIST.RT(-1,1)-0.75)<=1E-15", "TRUE"),
        ("=NORM.S.DIST(\"0\",\"TRUE\")", "0.5"),
        ("=PHI(#REF!)", "#REF!"),
        ("=NORM.S.DIST(\"one\",TRUE)", "#VALUE!"),
        ("=NORM.DIST(0,0,0,1)", "#NUM!"),
        ("=NORM.INV(1,0,1)", "#NUM!"),
        ("=T.DIST(1,0.5,1)", "#NUM!"),
        ("=T.DIST.2T(-1,3)", "#NUM!"),
        ("=T.INV(0,2)", "#NUM!"),
        ("=T.INV.2T(0,2)", "#NUM!"),
        ("=CHISQ.DIST(-1,2,1)", "#NUM!"),
        ("=CHISQ.DIST.RT(1,1E11)", "#NUM!"),
        ("=CHISQ.INV(1.5,2)", "#NUM!"),
        ("=CHISQ.INV.RT(-0.5,2)", "#NUM!"),
        ("=F.DIST(1,0.9,2,1)", "#NUM!"),
        ("=F.DIST.RT(-1,2,2)", "#NUM!"),
        ("=F.INV(1.5,2,2)", "#NUM!"),
        ("=F.INV.RT(0.5,2,0)", "#NUM!"),
        ("=BINOM.DIST(5,4,0.5,1)", "#NUM!"),
        ("=BINOM.DIST(1,4,1.5,1)", "#NUM!"),
        ("=POISSON.DIST(1,-1,1)", "#NUM!"),
        ("=EXPON.DIST(1,0,1)", "#NUM!"),
        ("=GAMMA.DIST(-1,1,1,1)", "#NUM!"),
        ("=GAMMA.INV(0.5,1,0)", "#NUM!"),
        ("=BETA.DIST(0.5,2,2)", "#VALUE!"),
        ("=BETA.DIST(0.5,2,2,1,1,1)", "#NUM!"),
        ("=BETA.INV(0,2,2)", "#NUM!"),
        ("=LOGNORM.DIST(0,0,1,1)", "#NUM!"),
        ("=LOGNORM.INV(1,0,1)", "#NUM!"),
        ("=WEIBULL.DIST(1,0,1,1)", "#NUM!"),
        ("=CONFIDENCE.NORM(1,1,10)", "#NUM!"),
        ("=CONFIDENCE.T(0.05,1,1)", "#DIV/0!"),
        ("=STANDARDIZE(1,0,0)", "#NUM!"),
        ("=FISHER(1)", "#NUM!"),
        ("=GAMMA(0)", "#NUM!"),
        ("=GAMMA(-2)", "#NUM!"),
        ("=GAMMALN(0)", "#NUM!"),
        ("=NORM.S.INV(0)", "#NUM!"),
        // Verified in Excel 16.0.20625: a probability of 1 is refused.
        ("=BETA.INV(1,8,10,1,3)", "#NUM!"),
    ]);
}

/// The normal quantile is Wichura's AS 241, which gives Excel's NORM.S.INV bit
/// for bit at these probabilities: both tails (where it agrees with Excel on
/// 99% of 1,018 measured probabilities, the rest within 3 units in the last
/// place), both sides of the switch to the central formula at 0.075 and
/// 0.925, near 0.5, and the usual confidence levels. In the central region
/// Excel uses its own method; AS 241 agrees there on 20% of 4,687 measured
/// probabilities and is otherwise within 28 units in the last place.
#[test]
fn normal_quantile_matches_excel() {
    assert_results(&[
        ("=NORM.S.INV(1E-15)", "-7.941345326170995"),
        ("=NORM.S.INV(1E-12)", "-7.034483825301132"),
        ("=NORM.S.INV(0.0001)", "-3.71901648545568"),
        ("=NORM.S.INV(0.00011)", "-3.694869212332253"),
        ("=NORM.S.INV(0.025)", "-1.9599639845400538"),
        ("=NORM.S.INV(0.0701)", "-1.4750466575465173"),
        ("=NORM.S.INV(0.4509)", "-0.12338782202522477"),
        ("=NORM.S.INV(0.923)", "1.4255440370804517"),
        ("=NORM.S.INV(0.95)", "1.6448536269514715"),
        ("=NORM.S.INV(0.975)", "1.9599639845400536"),
        ("=NORM.S.INV(0.99)", "2.3263478740408408"),
        ("=NORM.INV(0.975,10,2)", "13.919927969080106"),
        ("=CONFIDENCE.NORM(0.1,1,4)", "0.8224268134757358"),
    ]);
}

/// The BINOM.DIST.RANGE, BINOM.INV, HYPGEOM.DIST and NEGBINOM.DIST
/// examples, sums worked by hand (a fair coin tossed 4 times gives 1, 4, 6,
/// 4, 1 sixteenths for 0 to 4 heads) and the remarks.
#[test]
fn discrete_distribution_functions() {
    assert_results(&[
        ("=BINOM.DIST.RANGE(60,0.75,48)", "0.084±0.0005"),
        ("=BINOM.DIST.RANGE(60,0.75,45,50)", "0.524±0.0005"),
        ("=BINOM.INV(6,0.5,0.75)", "4"),
        // Past 2^53 not every whole number is a double; the search for the
        // smallest count still ends.
        (
            "=BINOM.INV(2^60,0.9999999999999999,0.5)",
            "~1.15292150460685E+18",
        ),
        ("=HYPGEOM.DIST(1,4,8,20,TRUE)", "0.4654±0.00005"),
        ("=HYPGEOM.DIST(1,4,8,20,FALSE)", "0.3633±0.00005"),
        ("=NEGBINOM.DIST(10,5,0.25,TRUE)", "0.3135141±0.00000005"),
        ("=NEGBINOM.DIST(10,5,0.25,FALSE)", "0.0550487±0.00000005"),
        ("=BINOM.DIST.RANGE(4,0.5,1,3)", "~0.875000000000"),
        ("=BINOM.DIST.RANGE(4,0.5,0,4)", "~1.000000000000"),
        ("=BINOM.DIST.RANGE(4,0,0)", "~1.000000000000"),
        ("=NEGBINOM.DIST(1,1,0.5,TRUE)", "~0.750000000000"),
        ("=HYPGEOM.DIST(2,2,2,4,TRUE)", "~1.000000000000"),
        ("=BINOM.DIST.RANGE(4,1.5,1)", "#NUM!"),
        ("=BINOM.DIST.RANGE(4,0.5,5)", "#NUM!"),
        ("=BINOM.DIST.RANGE(4,0.5,3,2)", "#NUM!"),
        ("=BINOM.INV(6,0,0.75)", "#NUM!"),
        ("=BINOM.INV(6,0.5,1)", "#NUM!"),
        ("=HYPGEOM.DIST(5,4,8,20,TRUE)", "1"),
        ("=NEGBINOM.DIST(1,0,0.5,TRUE)", "#NUM!"),
    ]);
}

/// Every digit as recorded from Excel, which adds the deviations from both
/// means. Columns C to E hold numbers whose squares are too large and too
/// small. CORREL and the covariances read the typed numbers of F and G in
/// place, and those of H, which holds a formula, cell by cell.
#[test]
fn regression_matches_excel_to_the_last_digit() {
    assert_results_on(
        &[
            &["47", "59", "1E+160", "1E-160", "1", "35.4", "1", "1"],
            &["72", "95", "2E+160", "2E-160", "4", "33.9", "32.5", "=65/2"],
            &["95", "26", "3E+160", "3E-160", "2", "27.4", "27.3", "27.3"],
            &["", "", "5E+160", "5E-160", "7", "", "", ""],
        ],
        &[
            ("=FORECAST.LINEAR(96.5,B1:B3,A1:A3)", "43.4720936957779"),
            ("=FORECAST(17.39,B1:B3,A1:A3)", "95.42663678426837"),
            ("=SLOPE(B1:B3,A1:A3)", "-0.6567379988432621"),
            ("=INTERCEPT(B1:B3,A1:A3)", "106.8473105841527"),
            ("=PEARSON(B1:B3,A1:A3)", "-0.45684947883941796"),
            ("=RSQ(B1:B3,A1:A3)", "0.20871144631584784"),
            ("=STEYX(B1:B3,A1:A3)", "43.41485154731789"),
            ("=SLOPE(E1:E4,C1:C4)", "#NUM!"),
            ("=SLOPE(E1:E4,D1:D4)", "#DIV/0!"),
            ("=STEYX(D1:D4,E1:E4)", "0"),
            ("=CORREL(B1:B3,A1:A3)", "-0.45684947883941796"),
            ("=CORREL(G1:G3,F1:F3)", "-0.5195409248415163"),
            ("=COVARIANCE.S(G1:G3,F1:F3)", "-37.30833333333334"),
            ("=COVARIANCE.P(G1:G3,F1:F3)", "-24.872222222222224"),
            ("=COVAR(G1:G3,F1:F3)", "-24.872222222222224"),
            ("=CORREL(H1:H3,F1:F3)", "-0.5195409248415163"),
            ("=COVARIANCE.P(H1:H3,F1:F3)", "-24.872222222222224"),
            ("=CORREL(E1:E4,C1:C4)", "#NUM!"),
            ("=CORREL(E1:E4,D1:D4)", "#DIV/0!"),
        ],
    );
}

/// The same order as for the regression functions below.
#[test]
fn paired_lists_check_values_then_sizes_then_entries() {
    assert_results(&[
        ("=CHISQ.TEST(#NUM!,{1;2;3})", "#NUM!"),
        ("=CHISQ.TEST({1;2;3},#NUM!)", "#NUM!"),
        ("=CHISQ.TEST({#VALUE!;1},{1;2;3})", "#N/A"),
        ("=CHISQ.TEST({1;2;3},{1;#VALUE!})", "#N/A"),
        ("=CHISQ.TEST({#VALUE!;1;2},{1,2,3})", "#VALUE!"),
        ("=CHISQ.TEST({1;#NUM!;3},{#DIV/0!;2;3})", "#NUM!"),
        ("=T.TEST({1;2;3},#NUM!,1/0,1)", "#NUM!"),
        ("=T.TEST({#VALUE!;1},{1;2;3},1/0,1)", "#DIV/0!"),
        ("=T.TEST({#VALUE!;1},{1;2;3},2,1)", "#N/A"),
        ("=T.TEST({#VALUE!;1},{1;2;3},2,2)", "#VALUE!"),
        ("=T.TEST({1;#NUM!;3},{#DIV/0!;2;3},2,1)", "#DIV/0!"),
        ("=T.TEST({1;#NUM!;3},{#DIV/0!;2;3},2,3)", "#NUM!"),
        ("=XIRR(#NUM!,{1;2;3})", "#NUM!"),
        ("=XIRR({#VALUE!;1},{1;2;3})", "#NUM!"),
        ("=XIRR({1;#NUM!;3},{#DIV/0!;2;3})", "#DIV/0!"),
        ("=XNPV(0.1,{1;2;3},{1;#VALUE!})", "#NUM!"),
        ("=XNPV(0.1,{#VALUE!;1;2},{1,2,3})", "#VALUE!"),
    ]);
}

/// Which error Excel shows: an argument of one value first, then different
/// sizes, then an error in the cells. An omitted x is 0.
#[test]
fn regression_checks_values_then_sizes_then_cells() {
    assert_results_on(
        &[
            &["1", "3", "3", "", "1", "1"],
            &["2", "7", "7", "", "2", "=1/0"],
            &["3", "4", "4", "", "3", "3"],
            &["4", "8", "8", "", "4", "4"],
            &["5", "6", "=NOSUCHNAME", "", "=1/0", "5"],
            &["6", "9", "9", "", "6", "6"],
            &["7", "5", "5", "", "7", "7"],
            &["8", "11", "11", "", "8", "8"],
        ],
        &[
            ("=FORECAST.LINEAR(,B1:B8,A1:A8)", "3.4642857142857144"),
            ("=FORECAST.LINEAR(NA(),1/0,A1:A8)", "#N/A"),
            ("=FORECAST.LINEAR(1/0,D1,A1:A8)", "#DIV/0!"),
            ("=FORECAST.LINEAR(9,D1,A1:A8)", "#VALUE!"),
            ("=FORECAST.LINEAR(9,B1:B8,)", "#VALUE!"),
            ("=FORECAST.LINEAR(9,C1:C7,A1:A8)", "#N/A"),
            ("=FORECAST.LINEAR(9,C1:C8,1/0)", "#DIV/0!"),
            ("=SLOPE(,1/0)", "#VALUE!"),
            ("=SLOPE(1/0,)", "#DIV/0!"),
            ("=RSQ(C1:C8,A1:A7)", "#N/A"),
            ("=RSQ(C1:C8,A1:A8)", "#NAME?"),
            ("=SLOPE(C1:C8,E1:E8)", "#NAME?"),
            ("=SLOPE(E1:E8,C1:C8)", "#DIV/0!"),
            // An array that fails as a whole is one error.
            ("=FORECAST.LINEAR(NA(),MMULT(A1:A2,B1:B3),A1:A8)", "#N/A"),
            ("=COUNT(MMULT(A1:A2,B1:B3),B1:B3)", "3"),
            // A size the engine refuses is no error to count, but it doesn't
            // hide an earlier argument's error either.
            ("=COUNT(SEQUENCE(1048576,2))", "#NUM!"),
            ("=COUNTA(SEQUENCE(1048576,20))", "#NUM!"),
            ("=FORECAST.LINEAR(9,1/0,SEQUENCE(1048576,2))", "#DIV/0!"),
            ("=STEYX(D1:D8,A1:A8)", "#DIV/0!"),
            ("=CORREL(C1:C8,A1:A7)", "#N/A"),
            ("=CORREL(B1:B8,)", "#VALUE!"),
            ("=CORREL(D1:D1,A1:A1)", "#VALUE!"),
            ("=CORREL(NA(),MMULT(A1:A2,B1:B3))", "#N/A"),
            // The errors go pair by pair, so the one in row 2 comes first.
            ("=CORREL(C1:C8,F1:F8)", "#DIV/0!"),
            ("=COVAR(C1:C8,F1:F8)", "#DIV/0!"),
            ("=COVARIANCE.S(C1:C8,E1:E8)", "#NAME?"),
            ("=COVARIANCE.P(A1:A1,B1:B1)", "0"),
        ],
    );
}

/// Values recorded in Excel, except where a hand calculation is given. The
/// work must not follow the counts: `HYPGEOM.DIST` once added up a mass for
/// each success, over ten seconds here.
#[test]
fn large_counts_take_no_longer() {
    const CASES: &[(&str, &str)] = &[
        ("=HYPGEOM.DIST(1E7,2E7,2E7,4E7,TRUE)", "~0.50012615662"),
        ("=HYPGEOM.DIST(1E8,2E8,2E8,4E8,TRUE)", "~0.50003989422"),
        // A half, and half the mass sqrt(8 / (2 pi 2E9)) of the middle count.
        ("=HYPGEOM.DIST(5E8,1E9,1E9,2E9,TRUE)", "~0.50001784124"),
        ("=HYPGEOM.DIST(0,10,20,2147483646,TRUE)", "~0.99999990686"),
        ("=HYPGEOM.DIST(1E9,2E9,2E9,4E9,TRUE)", "#NUM!"),
        ("=HYPGEOMDIST(1E6,2E6,2E6,4E6)", "~0.0007978844111"),
        ("=BINOM.DIST(5,2147483646,1E-9,TRUE)", "~0.977506"),
        ("=BINOM.DIST.RANGE(2147483646,1E-9,5)", "~0.044445"),
        ("=BINOM.INV(1E9,0.5,0.3)", "499991708"),
        ("=CRITBINOM(2147483646,1E-9,0.5)", "2"),
        ("=NEGBINOM.DIST(2147483647,5,1E-9,TRUE)", "~0.066939"),
        ("=POISSON.DIST(1E6,1E6,TRUE)", "~0.500265961"),
        ("=CHISQ.INV(0.5,2E6)", "~1999999.33333"),
        ("=F.INV(0.3,1E8,1E8)", "~0.99989512"),
        ("=BETA.INV(0.3,1E8,1E8)", "~0.499981459"),
        ("=T.INV(0.2,1E6)", "~-0.84162159"),
        // The products pass the largest number.
        ("=PERMUT(1E9,1E8)", "#NUM!"),
        ("=COMBIN(1E9,5E8)", "#NUM!"),
    ];
    const TIME_EACH: std::time::Duration = std::time::Duration::from_millis(50);

    let start = std::time::Instant::now();
    assert_results(CASES);

    assert!(start.elapsed() < TIME_EACH * CASES.len() as u32);
}

/// The examples of SKEW to RANK.AVG, their domain and shape errors, and
/// SLOPE and INTERCEPT skipping pairs that hold a non-number.
#[test]
fn descriptive_statistics() {
    assert_results_on(
        &[&["2", "1"], &["n/a", "2"], &["6", "3"]],
        &[
            ("=SKEW({3,4,5,2,3,4,5,6,4,7})", "~0.359543"),
            ("=SKEW.P({3,4,5,2,3,4,5,6,4,7})", "~0.303193"),
            ("=KURT({3,4,5,2,3,4,5,6,4,7})", "~-0.151799637"),
            ("=AVEDEV({4,5,6,7,5,4,3})", "~1.020408163"),
            ("=DEVSQ({4,5,8,7,11,4,3})", "48"),
            ("=HARMEAN({4,5,8,7,11,4,3})", "~5.028376"),
            ("=TRIMMEAN({4,5,6,7,2,3,4,5,1,2,3},0.2)", "~3.777777778"),
            ("=SLOPE({2,3,9,1,8,7,5},{6,5,11,7,5,4,4})", "~0.305556"),
            ("=RSQ({2,3,9,1,8,7,5},{6,5,11,7,5,4,4})", "~0.05795"),
            ("=STEYX({2,3,9,1,8,7,5},{6,5,11,7,5,4,4})", "~3.305719"),
            ("=INTERCEPT({2,3,9,1,8},{6,5,11,7,5})", "~0.0483871"),
            ("=PEARSON({9,7,5,3,1},{10,6,1,5,3})", "~0.699379"),
            (
                "=FORECAST.LINEAR(30,{6,7,9,15,21},{20,28,31,38,40})",
                "~10.607253",
            ),
            ("=PERCENTILE.EXC({1,2,3,6,6,6,7,8,9},0.25)", "2.5"),
            ("=QUARTILE.EXC({6,7,15,36,39,40,41,42,43,47,49},1)", "15"),
            ("=QUARTILE.EXC({6,7,15,36,39,40,41,42,43,47,49},3)", "43"),
            ("=PERCENTRANK.INC({13,12,11,8,4,3,2,1,1,1},2)", "0.333"),
            ("=PERCENTRANK.INC({13,12,11,8,4,3,2,1,1,1},4)", "0.555"),
            ("=PERCENTRANK.INC({13,12,11,8,4,3,2,1,1,1},8)", "0.666"),
            ("=PERCENTRANK.INC({13,12,11,8,4,3,2,1,1,1},5)", "0.583"),
            ("=PERCENTRANK.EXC({1,2,3,6,6,6,7,8,9},7)", "0.7"),
            ("=PERCENTRANK.EXC({1,2,3,6,6,6,7,8,9},5.43)", "0.381"),
            ("=PERCENTRANK.EXC({1,2,3,6,6,6,7,8,9},5.43,1)", "0.3"),
            // RANK.AVG averages the ranks of ties; Excel refuses an array constant as `ref`.
            ("=RANK.AVG(2,A1:B3)", "3.5"),
            ("=RANK.AVG(6,A1:A3)", "1"),
            ("=RANK.AVG(9,B1:B3)", "#N/A"),
            ("=SKEW({1,2})", "#DIV/0!"),
            ("=KURT({1,2,3})", "#DIV/0!"),
            ("=SKEW.P({4,4,4})", "#DIV/0!"),
            ("=SKEW.P({1,2})", "#DIV/0!"),
            ("=HARMEAN({1,0})", "#NUM!"),
            ("=TRIMMEAN({1,2},1)", "#NUM!"),
            ("=PERCENTILE.EXC({1,2,3},0.1)", "#NUM!"),
            ("=QUARTILE.EXC({1,2,3},4)", "#NUM!"),
            ("=PERCENTRANK.INC({1,2},9)", "#N/A"),
            ("=PERCENTRANK.INC({1,2},1,0)", "#NUM!"),
            // Text in a referenced data cell is ignored, which leaves no data.
            ("=TRIMMEAN(A2,0.2)", "#NUM!"),
            ("=PERCENTILE.EXC(A2,0.5)", "#NUM!"),
            ("=PERCENTRANK.INC(A2,1)", "#N/A"),
            ("=SLOPE({1,2},{1})", "#N/A"),
            ("=SLOPE({1,2},{3,3})", "#DIV/0!"),
            ("=STEYX({1,2},{1,2})", "#DIV/0!"),
            // Only (1, 2) and (3, 6) remain: slope 2, intercept 0.
            ("=SLOPE(A1:A3,B1:B3)", "~2.000000000000"),
            ("=INTERCEPT(A1:A3,B1:B3)", "~0.000000000000"),
        ],
    );
}
