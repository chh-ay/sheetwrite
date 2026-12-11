//! One designed case for each rule inferred from Excel's results, with
//! Excel's answer for it pinned bit for bit (the rules are numbered as in
//! the experiment log on #384).

use super::recorded_tests::{assert_series, NOISY, ONE_TO_13};

/// R2 and R5: three points are extended to seven along their least-squares
/// line, and the weights are scored on the extension.
#[test]
fn three_points_extend_to_seven() {
    assert_series(
        &["1", "2", "3"],
        &["3", "7", "5"],
        &[
            ("=FORECAST.ETS.STAT(B1:B3,A1:A3,1)", "0.1"),
            ("=FORECAST.ETS.STAT(B1:B3,A1:A3,2)", "0.099"),
            (
                "=FORECAST.ETS.STAT(B1:B3,A1:A3,3)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS.STAT(B1:B3,A1:A3,4)", "0.3996666666666666"),
            ("=FORECAST.ETS.STAT(B1:B3,A1:A3,5)", "0.21937598119536403"),
            ("=FORECAST.ETS.STAT(B1:B3,A1:A3,6)", "1.1989999999999998"),
            ("=FORECAST.ETS.STAT(B1:B3,A1:A3,7)", "1.7660133068581334"),
            ("=FORECAST.ETS.STAT(B1:B3,A1:A3,8)", "1"),
            ("=FORECAST.ETS(4,B1:B3,A1:A3)", "6.775197"),
            ("=FORECAST.ETS(5,B1:B3,A1:A3)", "8.013094"),
        ],
    );
}

/// R2: the extension of a short series alternates between its first and second points.
#[test]
fn six_points_extend_from_first_and_second() {
    assert_series(
        &["1", "2", "3", "4", "5", "6"],
        &["50", "45.236", "42.139", "42.862", "42.152", "40.349"],
        &[
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,1,0)", "0.9"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,2,0)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,4,0)", "0.6402322332496129"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,6,0)", "1.420931418474191"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,7,0)", "1.8291583139881673"),
            ("=FORECAST.ETS(7,B1:B6,A1:A6,0)", "38.98659476543085"),
        ],
    );
}

/// R3: the seasonal start of 13 points with a season of 2.
#[test]
fn seasonal_start_from_two_period_slopes() {
    assert_series(
        &[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
        ],
        &[
            "9.71", "19.36", "10.55", "10.79", "10.05", "14.52", "6.11", "11.07", "10.78", "15.76",
            "5.56", "9.82", "7.54",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,1,2)", "0.126"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,2,2)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,3,2)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,6,2)", "2.492505279897661"),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,7,2)",
                "2.6955985445771455",
            ),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,2)", "10.884789014387241"),
            ("=FORECAST.ETS(15,B1:B13,A1:A13,2)", "5.4535396122880035"),
            ("=FORECAST.ETS(16,B1:B13,A1:A13,2)", "10.154212359620622"),
        ],
    );
}

/// R6: on a perfect line every candidate scores 0, and Excel keeps its
/// first, α = 0.9 and β = 0.001.
#[test]
fn perfect_line_keeps_first_candidate() {
    assert_series(
        &["1", "2", "3", "4", "5", "6", "7", "8"],
        &["10", "12", "14", "16", "18", "20", "22", "24"],
        &[
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,1,0)", "0.9"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,2,0)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B8,A1:A8,3,0)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,4,0)", "0"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,6,0)", "0"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,7,0)", "0"),
            ("=FORECAST.ETS(9,B1:B8,A1:A8,0)", "26"),
        ],
    );
}

/// R7: a season of 2 needs 10·3 ≤ 7·n, so four points fit no seasons.
#[test]
fn four_points_too_short_for_seasons() {
    assert_series(
        &["1", "2", "3", "4"],
        &["11.1", "11.83", "7.67", "12.39"],
        &[
            (
                "=FORECAST.ETS.STAT(B1:B4,A1:A4,3,2)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS.STAT(B1:B4,A1:A4,1,2)", "0.002"),
        ],
    );
}

/// R7: five points fit a season of 2.
#[test]
fn five_points_fit_a_season_of_two() {
    assert_series(
        &["1", "2", "3", "4", "5"],
        &["11.55", "11.88", "11.44", "14.97", "7.82"],
        &[
            ("=FORECAST.ETS.STAT(B1:B5,A1:A5,3,2)", "0.125"),
            ("=FORECAST.ETS.STAT(B1:B5,A1:A5,1,2)", "0.002"),
        ],
    );
}

/// R9 and R12: a timeline in steps of 3, forecast at whole and fractional steps.
#[test]
fn timeline_in_steps_of_three() {
    assert_series(
        &["0", "3", "6", "9", "12", "15", "18", "21"],
        &[
            "19.33", "23.08", "21.94", "18.89", "19.46", "22.63", "26.37", "23.66",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,8,0)", "3"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,2,0)", "0.001"),
            ("=FORECAST.ETS(21,B1:B8,A1:A8,0)", "23.46969556491396"),
            ("=FORECAST.ETS(22,B1:B8,A1:A8,0)", "23.66711640038638"),
            ("=FORECAST.ETS(23,B1:B8,A1:A8,0)", "23.864537235858805"),
            ("=FORECAST.ETS(24,B1:B8,A1:A8,0)", "24.061958071331226"),
            ("=FORECAST.ETS(28,B1:B8,A1:A8,0)", "24.851641413220918"),
        ],
    );
}

/// R9: a timeline in steps of 0.5.
#[test]
fn timeline_in_halves() {
    assert_series(
        &[
            "10", "10.5", "11", "11.5", "12", "12.5", "13", "13.5", "14", "14.5", "15", "15.5",
        ],
        &[
            "20.38", "23.36", "21.44", "19.26", "19.25", "23.27", "24.81", "24.41", "21.47",
            "20.94", "25.56", "28.15",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B12,A1:A12,8,0)", "0.5"),
            ("=FORECAST.ETS.STAT(B1:B12,A1:A12,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B12,A1:A12,2,0)", "0.001"),
            ("=FORECAST.ETS(15.5,B1:B12,A1:A12,0)", "25.357106850301456"),
            ("=FORECAST.ETS(16.5,B1:B12,A1:A12,0)", "26.2606918200831"),
            ("=FORECAST.ETS(17.5,B1:B12,A1:A12,0)", "27.16427678986474"),
            ("=FORECAST.ETS(18.5,B1:B12,A1:A12,0)", "28.067861759646384"),
            ("=FORECAST.ETS(22.5,B1:B12,A1:A12,0)", "31.682201638772952"),
        ],
    );
}

/// R13: missing steps are filled on the line between their neighbors, or with zeros.
#[test]
fn missing_steps_interpolated_or_zero() {
    assert_series(
        &[
            "1", "2", "3", "4", "5", "6", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17",
            "18", "19", "20",
        ],
        &[
            "20.95", "23.64", "22.66", "19.39", "18.48", "21.98", "23.12", "20.22", "22.27",
            "25.64", "27.4", "25.45", "22.39", "24.15", "27.25", "28.71", "25.95", "23.33",
            "26.64",
        ],
        &[
            ("=FORECAST.ETS(21,B1:B19,A1:A19,0)", "27.24814345511486"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,2,0)", "0.001"),
            ("=FORECAST.ETS(21,B1:B19,A1:A19,0,0)", "27.30649784761086"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,1,0,0)", "0.1"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,2,0,0)", "0.001"),
        ],
    );
}

/// R10: a clean season of 2 is detected.
#[test]
fn detects_a_season_of_two() {
    assert_series(
        &[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
        ],
        &[
            "21.4383", "18.5617", "21.4383", "18.5617", "21.4383", "18.5617", "21.4383", "18.5617",
            "21.4383", "18.5617", "21.4383", "18.5617",
        ],
        &[("=FORECAST.ETS.SEASONALITY(B1:B12,A1:A12)", "2")],
    );
}

/// R9: month-end dates step by calendar months, each landing on the last
/// date's day as DATE carries an overflowing day; a target between steps
/// is a share of that month's days.
#[test]
fn month_ends_follow_date_overflow() {
    assert_series(
        &[
            "44957", "44985", "45016", "45046", "45077", "45107", "45138", "45169", "45199",
            "45230", "45260", "45291", "45322", "45351", "45382", "45412", "45443", "45473",
            "45504", "45535", "45565", "45596", "45626", "45657",
        ],
        &[
            "20.22", "22.88", "22.52", "19.55", "20", "22.41", "25.42", "23.01", "20.32", "20.26",
            "25.34", "27.76", "24.48", "22.91", "23.87", "27.51", "29.17", "25.73", "24.24",
            "26.36", "29.44", "30.88", "27.42", "25.76",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,8,0)", "31"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,2,0)", "0.001"),
            ("=FORECAST.ETS(45657,B1:B24,A1:A24,0)", "28.17503583642999"),
            ("=FORECAST.ETS(45658,B1:B24,A1:A24,0)", "28.186280111263002"),
            ("=FORECAST.ETS(45659,B1:B24,A1:A24,0)", "28.197524386096013"),
            ("=FORECAST.ETS(45660,B1:B24,A1:A24,0)", "28.208768660929024"),
            ("=FORECAST.ETS(45664,B1:B24,A1:A24,0)", "28.253745760261065"),
            ("=FORECAST.ETS(45667,B1:B24,A1:A24,0)", "28.2874785847601"),
        ],
    );
}

/// R9: dates on the 15th step by calendar months.
#[test]
fn mid_month_dates() {
    assert_series(
        &[
            "44941", "44972", "45000", "45031", "45061", "45092", "45122", "45153", "45184",
            "45214", "45245", "45275", "45306", "45337", "45366", "45397", "45427", "45458",
            "45488", "45519", "45550", "45580", "45611", "45641",
        ],
        &[
            "19.29", "23.21", "21.78", "20", "19.04", "22.49", "26.25", "24.62", "20.65", "20.51",
            "25.83", "27.03", "25.41", "21.76", "23.47", "27.57", "28.6", "25.78", "24.69",
            "26.03", "30.9", "31.15", "27.85", "26.44",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,8,0)", "31"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,1,0)", "0.1"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,2,0)", "0.001"),
            ("=FORECAST.ETS(45641,B1:B24,A1:A24,0)", "28.764956718701203"),
            ("=FORECAST.ETS(45642,B1:B24,A1:A24,0)", "28.777019647033292"),
            ("=FORECAST.ETS(45643,B1:B24,A1:A24,0)", "28.789082575365384"),
            ("=FORECAST.ETS(45644,B1:B24,A1:A24,0)", "28.801145503697473"),
        ],
    );
}

/// R9: weekly dates are a plain step of 7 days.
#[test]
fn weekly_dates() {
    assert_series(
        &[
            "45292", "45299", "45306", "45313", "45320", "45327", "45334", "45341", "45348",
            "45355", "45362", "45369", "45376", "45383", "45390", "45397", "45404", "45411",
            "45418", "45425",
        ],
        &[
            "19.45", "23.99", "22.89", "18.95", "19.11", "22.74", "25.73", "23.69", "20.83",
            "21.01", "25.31", "27.65", "25.21", "22.21", "22.89", "27.98", "29.12", "26.46",
            "25.18", "26.44",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B20,A1:A20,8,0)", "7"),
            ("=FORECAST.ETS.STAT(B1:B20,A1:A20,1,0)", "0.1"),
            ("=FORECAST.ETS.STAT(B1:B20,A1:A20,2,0)", "0.001"),
            ("=FORECAST.ETS(45425,B1:B20,A1:A20,0)", "26.936286199284726"),
            ("=FORECAST.ETS(45426,B1:B20,A1:A20,0)", "26.9855463489875"),
            ("=FORECAST.ETS(45427,B1:B20,A1:A20,0)", "27.034806498690276"),
        ],
    );
}

/// R9: yearly dates step by 12 months; the step shown is the most common gap, 365.
#[test]
fn yearly_dates() {
    assert_series(
        &[
            "36526", "36892", "37257", "37622", "37987", "38353", "38718", "39083", "39448",
            "39814", "40179", "40544", "40909", "41275", "41640",
        ],
        &[
            "20.18", "24.19", "22", "18.95", "19", "22.89", "25.37", "23.11", "20.69", "21.76",
            "24.68", "26.88", "24.76", "23.33", "23.66",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B15,A1:A15,8,0)", "365"),
            ("=FORECAST.ETS.STAT(B1:B15,A1:A15,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B15,A1:A15,2,0)", "0.001"),
            ("=FORECAST.ETS(41640,B1:B15,A1:A15,0)", "24.01413029507124"),
            ("=FORECAST.ETS(41641,B1:B15,A1:A15,0)", "24.014890205020013"),
            ("=FORECAST.ETS(41642,B1:B15,A1:A15,0)", "24.01565011496879"),
        ],
    );
}

/// R8: the interval is z·σ·√V(h), with V summing the squared weights
/// α + jβ (+γ each whole period).
#[test]
fn intervals_on_eight_points() {
    assert_series(
        &["1", "2", "3", "4", "5", "6", "7", "8"],
        &["2.7", "16.9", "15.3", "5.1", "9.9", "9", "13", "15.8"],
        &[
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,1)", "0.25"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,2)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B8,A1:A8,3)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,4)", "0.7752510645650227"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,5)", "0.4146242654889206"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,6)", "4.263880855107625"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,7)", "6.027009075283085"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,8)", "1"),
            ("=FORECAST.ETS(9,B1:B8,A1:A8)", "13.673001534595164"),
            ("=FORECAST.ETS(10,B1:B8,A1:A8)", "14.385940012401452"),
            ("=FORECAST.ETS(11,B1:B8,A1:A8)", "15.098878490207742"),
            ("=FORECAST.ETS(12,B1:B8,A1:A8)", "15.811816968014028"),
        ],
    );
}

/// R15: seasonality, completion, aggregation and statistic codes are not
/// truncated; the target and confidence level coerce as numbers.
#[test]
fn codes_must_be_whole_numbers_in_range() {
    assert_series(
        &ONE_TO_13,
        &NOISY,
        &[
            ("=FORECAST.ETS(14,B1:B13,A1:A13,8785)", "#NUM!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,-1)", "#NUM!"),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,3,8784)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,-1)", "#NUM!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,0.5)", "#NUM!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,-1)", "#NUM!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,1,2.5)", "#NUM!"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,1.5)", "#NUM!"),
            (
                "=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,0.999)",
                "1.8923559559423666",
            ),
            ("=FORECAST.ETS.CONFINT(5,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(TRUE,B1:B13,A1:A13)", "2.694019005426945"),
            ("=FORECAST.ETS(C1,B1:B13,A1:A13)", "#NUM!"),
            (
                "=FORECAST.ETS(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13})",
                "13.799388542229378",
            ),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,,1)", "13.799388542229378"),
        ],
    );
}

/// R14: a target 0.999 steps or more before the first point is #NUM!.
#[test]
fn targets_before_the_first_step() {
    assert_series(
        &ONE_TO_13,
        &NOISY,
        &[
            ("=FORECAST.ETS(0,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(-1,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(-1000,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(0.01,B1:B13,A1:A13)", "-1.8920822614973973"),
            ("=FORECAST.ETS(0.0001,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(0.005,B1:B13,A1:A13)", "-1.9152443891081212"),
            ("=FORECAST.ETS(0.001,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(0.0005,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(0.0002,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(0.002,B1:B13,A1:A13)", "-1.9291416656745595"),
            ("=FORECAST.ETS(0.0011,B1:B13,A1:A13)", "-1.9333108486444974"),
            (
                "=FORECAST.ETS(0.00105,B1:B13,A1:A13)",
                "-1.9335424699206039",
            ),
            (
                "=FORECAST.ETS(0.0010001,B1:B13,A1:A13)",
                "-1.933773627954153",
            ),
            ("=FORECAST.ETS(0.0009999,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(0.0015,B1:B13,A1:A13)", "-1.9314578784356353"),
        ],
    );
}

/// R14: FORECAST.ETS takes horizons below 2^31 steps, and CONFINT up to
/// 2^31 − 1; far horizons keep Excel's trend and interval.
#[test]
fn horizon_limits() {
    assert_series(
        &ONE_TO_13,
        &NOISY,
        &[
            ("=FORECAST.ETS(1000000,B1:B13,A1:A13)", "539418.2488419113"),
            (
                "=FORECAST.ETS.CONFINT(1000000,B1:B13,A1:A13)",
                "650876.8371391563",
            ),
            ("=FORECAST.ETS(1E9,B1:B13,A1:A13)", "539412007.4690067"),
            (
                "=FORECAST.ETS.CONFINT(1E9,B1:B13,A1:A13)",
                "20579032154.50532",
            ),
            ("=FORECAST.ETS(1E15,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(1E15,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(1E300,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(1E300,B1:B13,A1:A13)", "#NUM!"),
            (
                "=FORECAST.ETS.CONFINT(1000,B1:B13,A1:A13)",
                "24.592795680784377",
            ),
            (
                "=FORECAST.ETS.CONFINT(1000,B1:B13,A1:A13,0.95,0)",
                "99.21859670779308",
            ),
            (
                "=FORECAST.ETS.CONFINT(100000.5,B1:B13,A1:A13)",
                "20614.27696993242",
            ),
            (
                "=FORECAST.ETS(2147483660,B1:B13,A1:A13)",
                "1158378464.8784473",
            ),
            ("=FORECAST.ETS(2147483661,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(2147483661,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(2147483660.5,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(4294967308,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(4294967308,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(1E10,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(1E10,B1:B13,A1:A13)", "#NUM!"),
        ],
    );
}

/// R14: on a timeline from −10, the earliest target is −10.999 steps on.
#[test]
fn targets_on_a_negative_timeline() {
    assert_series(
        &[
            "-10", "-9", "-8", "-7", "-6", "-5", "-4", "-3", "-2", "-1", "0", "1", "2",
        ],
        &NOISY,
        &[
            ("=FORECAST.ETS(0,B1:B13,A1:A13)", "8.088139017640808"),
            ("=FORECAST.ETS(-5,B1:B13,A1:A13)", "9.484092532458288"),
            ("=FORECAST.ETS(3,B1:B13,A1:A13)", "13.799388542229378"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,1)", "0.002"),
            ("=FORECAST.ETS(-11,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(-10.9,B1:B13,A1:A13)", "-1.4751639645042758"),
            ("=FORECAST.ETS(-10.5,B1:B13,A1:A13)", "0.37780624435404553"),
            ("=FORECAST.ETS(-10,B1:B13,A1:A13)", "2.694019005426945"),
            ("=FORECAST.ETS(-9.5,B1:B13,A1:A13)", "9.103245287424258"),
            ("=FORECAST.ETS.CONFINT(-5,B1:B13,A1:A13)", "#NUM!"),
            (
                "=FORECAST.ETS.CONFINT(3,B1:B13,A1:A13)",
                "1.1271598203656787",
            ),
            ("=FORECAST.ETS(-10.999,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(-10.9999,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(-10.99,B1:B13,A1:A13)", "-1.8920822614973973"),
            (
                "=FORECAST.ETS(-10.995,B1:B13,A1:A13)",
                "-1.9152443891081212",
            ),
        ],
    );
}

/// R14: the earliest target follows the first point and the step.
#[test]
fn targets_on_shifted_and_scaled_timelines() {
    assert_series(
        &[
            "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17",
        ],
        &NOISY,
        &[
            ("=FORECAST.ETS(3,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(3.9,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(4,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(4.5,B1:B13,A1:A13)", "0.37780624435404553"),
            ("=FORECAST.ETS(5,B1:B13,A1:A13)", "2.694019005426945"),
        ],
    );
    assert_series(
        &[
            "2", "4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24", "26",
        ],
        &NOISY,
        &[
            ("=FORECAST.ETS(0.5,B1:B13,A1:A13)", "-0.7803001361824045"),
            ("=FORECAST.ETS(1,B1:B13,A1:A13)", "0.37780624435404553"),
            ("=FORECAST.ETS(1.5,B1:B13,A1:A13)", "1.5359126248904953"),
            ("=FORECAST.ETS(2,B1:B13,A1:A13)", "2.694019005426945"),
        ],
    );
    assert_series(
        &[
            "100", "200", "300", "400", "500", "600", "700", "800", "900", "1000", "1100", "1200",
            "1300",
        ],
        &NOISY,
        &[
            ("=FORECAST.ETS(0.5,B1:B13,A1:A13)", "-1.9152443891081212"),
            ("=FORECAST.ETS(0.05,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(0.1,B1:B13,A1:A13)", "#NUM!"),
            ("=FORECAST.ETS(1,B1:B13,A1:A13)", "-1.8920822614973973"),
        ],
    );
}

/// R15: a pair whose date or value is not a number is dropped before the
/// step is found; fewer than two pairs is #DIV/0!.
#[test]
fn pairs_without_numbers_are_dropped() {
    assert_series(
        &[
            "1", "2", "3", "4", "", "6", "7", "8", "9", "10", "11", "12", "13",
        ],
        &NOISY,
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "13.496836814504398")],
    );
    assert_series(
        &[
            "1", "2", "3", "4", "x", "6", "7", "8", "9", "10", "11", "12", "13",
        ],
        &NOISY,
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "13.496836814504398")],
    );
    assert_series(
        &ONE_TO_13,
        &["", "", "5", "", "", "", "", "", "", "", "", "", ""],
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "#DIV/0!")],
    );
    assert_series(
        &ONE_TO_13,
        &["", "", "", "", "", "", "", "", "", "", "", "", ""],
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "#DIV/0!")],
    );
    assert_series(
        &ONE_TO_13,
        &["", "", "5", "8", "", "", "", "", "", "", "", "", ""],
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "38")],
    );
    assert_series(
        &["1", "2", "3"],
        &["5", "8", "x"],
        &[("=FORECAST.ETS(4,B1:B3,A1:A3)", "14")],
    );
    assert_series(
        &["1", "2"],
        &["5", "x"],
        &[("=FORECAST.ETS(4,B1:B2,A1:A2)", "#DIV/0!")],
    );
    assert_series(
        &["1", "x"],
        &["5", "6"],
        &[("=FORECAST.ETS(4,B1:B2,A1:A2)", "#DIV/0!")],
    );
}

/// R15: two pairs on one date are one point, #NUM!; two points forecast on
/// their line.
#[test]
fn one_and_two_points() {
    assert_series(
        &["1", "1"],
        &["3", "5"],
        &[
            ("=FORECAST.ETS(3,B1:B2,A1:A2)", "#NUM!"),
            ("=FORECAST.ETS.STAT(B1:B2,A1:A2,1)", "#NUM!"),
            ("=FORECAST.ETS.SEASONALITY(B1:B2,A1:A2)", "#NUM!"),
        ],
    );
    assert_series(
        &["1", "3"],
        &["3", "5"],
        &[("=FORECAST.ETS.STAT(B1:B2,A1:A2,8)", "2")],
    );
    assert_series(
        &[
            "1", "1", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
        ],
        &NOISY,
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "13.987803292365875")],
    );
    assert_series(
        &["1", "1", "2"],
        &["5", "6", "9"],
        &[("=FORECAST.ETS(4,B1:B3,A1:A3)", "16")],
    );
    assert_series(
        &["1"],
        &["3"],
        &[
            ("=FORECAST.ETS.SEASONALITY(B1:B1,A1:A1)", "#DIV/0!"),
            ("=FORECAST.ETS.STAT(B1:B1,A1:A1,1)", "#DIV/0!"),
        ],
    );
    assert_series(
        &["1", "2"],
        &["3", "5"],
        &[
            ("=FORECAST.ETS.SEASONALITY(B1:B2,A1:A2)", "0"),
            ("=FORECAST.ETS.STAT(B1:B2,A1:A2,1)", "0.9"),
            ("=FORECAST.ETS.CONFINT(3,B1:B2,A1:A2)", "0"),
        ],
    );
}

/// R9: a descending timeline is sorted, and a timeline of tenths forecasts
/// as the whole-numbered one.
#[test]
fn timeline_order_and_tenths() {
    assert_series(
        &[
            "13", "12", "11", "10", "9", "8", "7", "6", "5", "4", "3", "2", "1",
        ],
        &[
            "9", "13", "8", "12", "7", "11", "5", "9", "6", "8", "4", "7", "3",
        ],
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "13.799388542229378")],
    );
    assert_series(
        &[
            "0.1", "0.2", "0.3", "0.4", "0.5", "0.6", "0.7", "0.8", "0.9", "1", "1.1", "1.2", "1.3",
        ],
        &NOISY,
        &[("=FORECAST.ETS(1.4,B1:B13,A1:A13)", "13.799388542229378")],
    );
}

/// The timeline 1 to `count`, as cell text.
fn one_to(count: usize) -> Vec<String> {
    (1..=count).map(|position| position.to_string()).collect()
}

/// Runs `cases` on `values` against the timeline 1 to their count.
fn assert_numbered(values: &[&str], cases: &[(&str, &str)]) {
    let positions = one_to(values.len());
    let timeline: Vec<&str> = positions.iter().map(String::as_str).collect();
    assert_series(&timeline, values, cases);
}

/// R20: the weight lists include sixths and twelfths. Excel picks
/// α = 0.666667 here (a late trend this unsteady also takes the drift
/// fallback, so β shows 0.001).
#[test]
fn weights_in_sixths() {
    assert_numbered(
        &[
            "50.79", "49.45", "47.37", "46.9", "47.31", "46.58", "47.11", "47.92", "47.47",
            "47.41", "46.67", "47.75", "49.52", "50.02",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B14,A1:A14,1,0)", "0.666667"),
            ("=FORECAST.ETS.STAT(B1:B14,A1:A14,2,0)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B14,A1:A14,6,0)",
                "0.9577292773399833",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B14,A1:A14,7,0)",
                "1.1755551566949871",
            ),
            ("=FORECAST.ETS(15,B1:B14,A1:A14,0)", "50.012417582417584"),
            ("=FORECAST.ETS(17,B1:B14,A1:A14,0)", "49.997252747252745"),
        ],
    );
}

/// R21: when the trend after the middle of the series varies more than its
/// mean, Excel forecasts from the last point along the starting trend and
/// shows β = 0.001, while the errors keep the chosen β.
#[test]
fn unsteady_late_trend_drifts_from_the_last_point() {
    assert_numbered(
        &[
            "50.93", "50.47", "52.42", "51.29", "52.43", "53.25", "53.12", "52.29", "52.2", "50.07",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B10,A1:A10,1,0)", "0.5"),
            ("=FORECAST.ETS.STAT(B1:B10,A1:A10,2,0)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B10,A1:A10,6,0)",
                "0.8782532906388056",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B10,A1:A10,7,0)",
                "1.0719034306041273",
            ),
            ("=FORECAST.ETS(11,B1:B10,A1:A10,0)", "50.13078787878788"),
            ("=FORECAST.ETS(13,B1:B10,A1:A10,0)", "50.252363636363626"),
        ],
    );
}

/// R17: each step moves the level by `α·e + trend` added to the level, an
/// order that changes the last digit of these results.
#[test]
fn level_step_order() {
    assert_numbered(
        &[
            "50.16", "48.62", "49.31", "50.4", "50.41", "50.28", "49.57", "51.6", "50.87", "51.1",
            "51.14",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B11,A1:A11,1,0)", "0.25"),
            (
                "=FORECAST.ETS.STAT(B1:B11,A1:A11,6,0)",
                "0.3652109589712875",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B11,A1:A11,7,0)",
                "0.5228425266558173",
            ),
            ("=FORECAST.ETS(12,B1:B11,A1:A11,0)", "51.48531302322996"),
            ("=FORECAST.ETS(14,B1:B11,A1:A11,0)", "51.862183285782486"),
        ],
    );
}

/// R16: a series without seasons is fitted with two hidden seasons that
/// move by γ = ε; they change the last digit of this MAE.
#[test]
fn hidden_seasons_without_a_season() {
    assert_numbered(
        &[
            "12.635", "12.459", "11.928", "16.544", "16.457", "16.955", "15.321", "15.32",
            "15.457", "15.269", "12.968", "12.899", "17.338", "16.504", "17.013", "16.786",
        ],
        &[(
            "=FORECAST.ETS.STAT(B1:B16,A1:A16,6,0)",
            "1.4189052054851892",
        )],
    );
}

/// R18: before forecasting, the seasons' mean moves into the level.
#[test]
fn seasons_centered_before_forecasting() {
    assert_numbered(
        &[
            "10.664", "10.914", "11.264", "7.903", "8.429", "7.758", "7.521",
        ],
        &[("=FORECAST.ETS(14,B1:B7,A1:A7,0)", "2.3903172753485618")],
    );
}

/// R22: the holdout is at least two periods: 12 of these 43 points, where a
/// fifth would be 10.
#[test]
fn holdout_of_two_periods() {
    assert_numbered(
        &[
            "38.74", "38.24", "44.88", "37.84", "34.99", "36.96", "38.63", "40.34", "47.76",
            "39.29", "38.36", "41.84", "41.26", "42.56", "49.2", "41.06", "39.13", "41.7", "43.54",
            "42.42", "50.73", "44.78", "41.51", "43.11", "45.24", "45.02", "52.52", "43.94",
            "42.96", "45.26", "46.61", "48.05", "53.72", "47.07", "43.42", "45.65", "49.23",
            "48.82", "56.95", "47.71", "45.04", "48.76", "50.49",
        ],
        &[
            ("=FORECAST.ETS.STAT(B1:B43,A1:A43,1,6)", "0.501"),
            ("=FORECAST.ETS.STAT(B1:B43,A1:A43,3,6)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B43,A1:A43,6,6)",
                "0.9946727204347994",
            ),
            ("=FORECAST.ETS.STAT(B1:B43,A1:A43,7,6)", "1.106882041354534"),
            ("=FORECAST.ETS(44,B1:B43,A1:A43,6)", "50.595795604730334"),
        ],
    );
}

/// R23: a forecast within 3e-7 of zero and at least a thousand times smaller
/// than the starting trend shows as 0.
#[test]
fn tiny_forecast_shows_zero() {
    assert_numbered(
        &[
            "3.6", "3.3", "3", "2.7", "2.4", "2.1", "1.8", "1.5", "1.2", "0.9", "0.6", "0.3",
        ],
        &[("=FORECAST.ETS(13,B1:B12,A1:A12,0)", "0")],
    );
}

/// R24: of equally common gaps, the step is the smallest.
#[test]
fn tied_gaps_take_the_smallest_step() {
    assert_series(
        &["37680", "37708", "37739", "37769", "37800", "37830"],
        &["82.569", "84.357", "84.886", "81.387", "82.774", "83.785"],
        &[("=FORECAST.ETS.STAT(B1:B6,A1:A6,8,0)", "30")],
    );
}

/// R25: a missing step is interpolated in timeline units,
/// `low + (high - low)·elapsed / span`, which changes the last digits here.
#[test]
fn interpolation_in_timeline_units() {
    assert_series(
        &[
            "5", "10", "15", "20", "25", "30", "35", "40", "45", "50", "55", "60", "65", "70",
            "75", "80", "90", "95", "105",
        ],
        &[
            "65.453", "53.665", "49.766", "61.47", "65.607", "53.035", "50.1", "60.085", "64.749",
            "51.886", "50.052", "59.314", "64.208", "52.333", "49.651", "60.612", "50.554",
            "50.249", "65.184",
        ],
        &[
            (
                "=FORECAST.ETS.STAT(B1:B19,A1:A19,4,4)",
                "0.3144120979860084",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B19,A1:A19,5,4)",
                "0.04195923162123062",
            ),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,6,4)", "2.372160676279937"),
        ],
    );
}
