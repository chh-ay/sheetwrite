//! One designed case for each rule inferred from Excel's results, with
//! Excel's answer for it pinned bit for bit (the rules are numbered as in
//! the experiment log on #384).

use super::recorded_tests::{
    assert_series, assert_series_table, SeriesCase, Timeline, NOISY, ONE_TO_13,
};

/// One designed case per rule, named after the rule it shows.
const RULE_CASES: &[SeriesCase] = &[
    // R2 and R5: three points are extended to seven along their least-squares line, and
    // the weights are scored on the extension.
    SeriesCase {
        name: "three_points_extend_to_seven",
        timeline: Timeline::Cells(&["1", "2", "3"]),
        values: &["3", "7", "5"],
        cases: &[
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
    },
    // R2: the extension of a short series alternates between its first and second points.
    SeriesCase {
        name: "six_points_extend_from_first_and_second",
        timeline: Timeline::Cells(&["1", "2", "3", "4", "5", "6"]),
        values: &["50", "45.236", "42.139", "42.862", "42.152", "40.349"],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,1,0)", "0.9"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,2,0)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,4,0)", "0.6402322332496129"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,6,0)", "1.420931418474191"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,7,0)", "1.8291583139881673"),
            ("=FORECAST.ETS(7,B1:B6,A1:A6,0)", "38.98659476543085"),
        ],
    },
    // R3: the seasonal start of 13 points with a season of 2.
    SeriesCase {
        name: "seasonal_start_from_two_period_slopes",
        timeline: Timeline::Cells(&[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
        ]),
        values: &[
            "9.71", "19.36", "10.55", "10.79", "10.05", "14.52", "6.11", "11.07", "10.78", "15.76",
            "5.56", "9.82", "7.54",
        ],
        cases: &[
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
    },
    // R6: on a perfect line every candidate scores 0, and Excel keeps its first, α = 0.9
    // and β = 0.001.
    SeriesCase {
        name: "perfect_line_keeps_first_candidate",
        timeline: Timeline::Cells(&["1", "2", "3", "4", "5", "6", "7", "8"]),
        values: &["10", "12", "14", "16", "18", "20", "22", "24"],
        cases: &[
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
    },
    // R7: a season of 2 needs 10·3 ≤ 7·n, so four points fit no seasons.
    SeriesCase {
        name: "four_points_too_short_for_seasons",
        timeline: Timeline::Cells(&["1", "2", "3", "4"]),
        values: &["11.1", "11.83", "7.67", "12.39"],
        cases: &[
            (
                "=FORECAST.ETS.STAT(B1:B4,A1:A4,3,2)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS.STAT(B1:B4,A1:A4,1,2)", "0.002"),
        ],
    },
    // R7: five points fit a season of 2.
    SeriesCase {
        name: "five_points_fit_a_season_of_two",
        timeline: Timeline::Cells(&["1", "2", "3", "4", "5"]),
        values: &["11.55", "11.88", "11.44", "14.97", "7.82"],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B5,A1:A5,3,2)", "0.125"),
            ("=FORECAST.ETS.STAT(B1:B5,A1:A5,1,2)", "0.002"),
        ],
    },
    // R9 and R12: a timeline in steps of 3, forecast at whole and fractional steps.
    SeriesCase {
        name: "timeline_in_steps_of_three",
        timeline: Timeline::Cells(&["0", "3", "6", "9", "12", "15", "18", "21"]),
        values: &[
            "19.33", "23.08", "21.94", "18.89", "19.46", "22.63", "26.37", "23.66",
        ],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,8,0)", "3"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,2,0)", "0.001"),
            ("=FORECAST.ETS(21,B1:B8,A1:A8,0)", "23.46969556491396"),
            ("=FORECAST.ETS(22,B1:B8,A1:A8,0)", "23.66711640038638"),
            ("=FORECAST.ETS(23,B1:B8,A1:A8,0)", "23.864537235858805"),
            ("=FORECAST.ETS(24,B1:B8,A1:A8,0)", "24.061958071331226"),
            ("=FORECAST.ETS(28,B1:B8,A1:A8,0)", "24.851641413220918"),
        ],
    },
    // R9: a timeline in steps of 0.5.
    SeriesCase {
        name: "timeline_in_halves",
        timeline: Timeline::Cells(&[
            "10", "10.5", "11", "11.5", "12", "12.5", "13", "13.5", "14", "14.5", "15", "15.5",
        ]),
        values: &[
            "20.38", "23.36", "21.44", "19.26", "19.25", "23.27", "24.81", "24.41", "21.47",
            "20.94", "25.56", "28.15",
        ],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B12,A1:A12,8,0)", "0.5"),
            ("=FORECAST.ETS.STAT(B1:B12,A1:A12,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B12,A1:A12,2,0)", "0.001"),
            ("=FORECAST.ETS(15.5,B1:B12,A1:A12,0)", "25.357106850301456"),
            ("=FORECAST.ETS(16.5,B1:B12,A1:A12,0)", "26.2606918200831"),
            ("=FORECAST.ETS(17.5,B1:B12,A1:A12,0)", "27.16427678986474"),
            ("=FORECAST.ETS(18.5,B1:B12,A1:A12,0)", "28.067861759646384"),
            ("=FORECAST.ETS(22.5,B1:B12,A1:A12,0)", "31.682201638772952"),
        ],
    },
    // R13: missing steps are filled on the line between their neighbors, or with zeros.
    SeriesCase {
        name: "missing_steps_interpolated_or_zero",
        timeline: Timeline::Cells(&[
            "1", "2", "3", "4", "5", "6", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17",
            "18", "19", "20",
        ]),
        values: &[
            "20.95", "23.64", "22.66", "19.39", "18.48", "21.98", "23.12", "20.22", "22.27",
            "25.64", "27.4", "25.45", "22.39", "24.15", "27.25", "28.71", "25.95", "23.33",
            "26.64",
        ],
        cases: &[
            ("=FORECAST.ETS(21,B1:B19,A1:A19,0)", "27.24814345511486"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,2,0)", "0.001"),
            ("=FORECAST.ETS(21,B1:B19,A1:A19,0,0)", "27.30649784761086"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,1,0,0)", "0.1"),
            ("=FORECAST.ETS.STAT(B1:B19,A1:A19,2,0,0)", "0.001"),
        ],
    },
    // R10: a clean season of 2 is detected.
    SeriesCase {
        name: "detects_a_season_of_two",
        timeline: Timeline::Cells(&[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
        ]),
        values: &[
            "21.4383", "18.5617", "21.4383", "18.5617", "21.4383", "18.5617", "21.4383", "18.5617",
            "21.4383", "18.5617", "21.4383", "18.5617",
        ],
        cases: &[("=FORECAST.ETS.SEASONALITY(B1:B12,A1:A12)", "2")],
    },
    // R9: month-end dates step by calendar months, each landing on the last date's day as
    // DATE carries an overflowing day; a target between steps is a share of that month's
    // days.
    SeriesCase {
        name: "month_ends_follow_date_overflow",
        timeline: Timeline::Cells(&[
            "44957", "44985", "45016", "45046", "45077", "45107", "45138", "45169", "45199",
            "45230", "45260", "45291", "45322", "45351", "45382", "45412", "45443", "45473",
            "45504", "45535", "45565", "45596", "45626", "45657",
        ]),
        values: &[
            "20.22", "22.88", "22.52", "19.55", "20", "22.41", "25.42", "23.01", "20.32", "20.26",
            "25.34", "27.76", "24.48", "22.91", "23.87", "27.51", "29.17", "25.73", "24.24",
            "26.36", "29.44", "30.88", "27.42", "25.76",
        ],
        cases: &[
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
    },
    // R9: dates on the 15th step by calendar months.
    SeriesCase {
        name: "mid_month_dates",
        timeline: Timeline::Cells(&[
            "44941", "44972", "45000", "45031", "45061", "45092", "45122", "45153", "45184",
            "45214", "45245", "45275", "45306", "45337", "45366", "45397", "45427", "45458",
            "45488", "45519", "45550", "45580", "45611", "45641",
        ]),
        values: &[
            "19.29", "23.21", "21.78", "20", "19.04", "22.49", "26.25", "24.62", "20.65", "20.51",
            "25.83", "27.03", "25.41", "21.76", "23.47", "27.57", "28.6", "25.78", "24.69",
            "26.03", "30.9", "31.15", "27.85", "26.44",
        ],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,8,0)", "31"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,1,0)", "0.1"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,2,0)", "0.001"),
            ("=FORECAST.ETS(45641,B1:B24,A1:A24,0)", "28.764956718701203"),
            ("=FORECAST.ETS(45642,B1:B24,A1:A24,0)", "28.777019647033292"),
            ("=FORECAST.ETS(45643,B1:B24,A1:A24,0)", "28.789082575365384"),
            ("=FORECAST.ETS(45644,B1:B24,A1:A24,0)", "28.801145503697473"),
        ],
    },
    SeriesCase {
        name: "even_steps_of_31_days_are_not_months",
        timeline: Timeline::Cells(&["45000", "45031", "45062", "45093", "45124", "45155"]),
        values: &["7", "9", "11", "13", "10", "12"],
        cases: &[
            (
                "=FORECAST.ETS(45220,B1:B6,A1:A6,1,1,1)",
                "13.558001980912996",
            ),
            (
                "=FORECAST.ETS(45220,B1:B6,A1:A6,2,1,1)",
                "13.274543235569771",
            ),
            (
                "=FORECAST.ETS.CONFINT(45220,B1:B6,A1:A6,0.9,1,0,1)",
                "3.132325273699854",
            ),
        ],
    },
    SeriesCase {
        name: "even_steps_of_368_days_are_not_years",
        timeline: Timeline::Cells(&[
            "20312", "20680", "21048", "21416", "21784", "22152", "22520",
        ]),
        values: &["10.4", "14.4", "14.9", "20.2", "21.7", "24.3", "28.3"],
        cases: &[
            ("=FORECAST.ETS(22630,B1:B7,A1:A7,0)", "28.4705386474119"),
            ("=FORECAST.ETS(23035,B1:B7,A1:A7,0)", "31.628013688501543"),
        ],
    },
    SeriesCase {
        name: "a_date_three_days_early_stays_monthly",
        timeline: Timeline::Cells(&[
            "44941", "44972", "45000", "45028", "45061", "45092", "45122", "45153",
        ]),
        values: &["9.6", "13", "15.6", "20.9", "20.2", "26", "26.5", "31.6"],
        cases: &[("=FORECAST.ETS(45187,B1:B8,A1:A8,0)", "33.9169568559353")],
    },
    SeriesCase {
        name: "a_date_with_a_time_stays_monthly",
        timeline: Timeline::Cells(&[
            "44941", "44972", "45000", "45031.5", "45061", "45092", "45122", "45153",
        ]),
        values: &["8.9", "13.6", "17.8", "20.3", "23.2", "24.6", "26.8", "32"],
        cases: &[("=FORECAST.ETS(45187,B1:B8,A1:A8,0)", "35.07761086157652")],
    },
    SeriesCase {
        name: "quarters_show_the_usual_gap",
        timeline: Timeline::Cells(&[
            "44927", "45017", "45108", "45200", "45292", "45383", "45474", "45566",
        ]),
        values: &["10", "13.4", "14.8", "19.8", "23.5", "26.5", "27.3", "30"],
        cases: &[("=FORECAST.ETS.STAT(B1:B8,A1:A8,8,0)", "90")],
    },
    SeriesCase {
        name: "dates_without_a_usual_gap_are_refused",
        timeline: Timeline::Cells(&["44945", "44967", "44997", "45021", "45058", "45088"]),
        values: &["10.2", "11.3", "14.2", "17.2", "23.2", "25.4"],
        cases: &[
            ("=FORECAST.ETS(45099,B1:B6,A1:A6,0)", "#NUM!"),
            ("=FORECAST.ETS.STAT(B1:B6,A1:A6,8,0)", "#NUM!"),
        ],
    },
    // R9: weekly dates are a plain step of 7 days.
    SeriesCase {
        name: "weekly_dates",
        timeline: Timeline::Cells(&[
            "45292", "45299", "45306", "45313", "45320", "45327", "45334", "45341", "45348",
            "45355", "45362", "45369", "45376", "45383", "45390", "45397", "45404", "45411",
            "45418", "45425",
        ]),
        values: &[
            "19.45", "23.99", "22.89", "18.95", "19.11", "22.74", "25.73", "23.69", "20.83",
            "21.01", "25.31", "27.65", "25.21", "22.21", "22.89", "27.98", "29.12", "26.46",
            "25.18", "26.44",
        ],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B20,A1:A20,8,0)", "7"),
            ("=FORECAST.ETS.STAT(B1:B20,A1:A20,1,0)", "0.1"),
            ("=FORECAST.ETS.STAT(B1:B20,A1:A20,2,0)", "0.001"),
            ("=FORECAST.ETS(45425,B1:B20,A1:A20,0)", "26.936286199284726"),
            ("=FORECAST.ETS(45426,B1:B20,A1:A20,0)", "26.9855463489875"),
            ("=FORECAST.ETS(45427,B1:B20,A1:A20,0)", "27.034806498690276"),
        ],
    },
    // R9: yearly dates step by 12 months; the step shown is the most common gap, 365.
    SeriesCase {
        name: "yearly_dates",
        timeline: Timeline::Cells(&[
            "36526", "36892", "37257", "37622", "37987", "38353", "38718", "39083", "39448",
            "39814", "40179", "40544", "40909", "41275", "41640",
        ]),
        values: &[
            "20.18", "24.19", "22", "18.95", "19", "22.89", "25.37", "23.11", "20.69", "21.76",
            "24.68", "26.88", "24.76", "23.33", "23.66",
        ],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B15,A1:A15,8,0)", "365"),
            ("=FORECAST.ETS.STAT(B1:B15,A1:A15,1,0)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B15,A1:A15,2,0)", "0.001"),
            ("=FORECAST.ETS(41640,B1:B15,A1:A15,0)", "24.01413029507124"),
            ("=FORECAST.ETS(41641,B1:B15,A1:A15,0)", "24.014890205020013"),
            ("=FORECAST.ETS(41642,B1:B15,A1:A15,0)", "24.01565011496879"),
        ],
    },
    // R8: the interval is z·σ·√V(h), with V summing the squared weights α + jβ (+γ each
    // whole period).
    SeriesCase {
        name: "intervals_on_eight_points",
        timeline: Timeline::Cells(&["1", "2", "3", "4", "5", "6", "7", "8"]),
        values: &["2.7", "16.9", "15.3", "5.1", "9.9", "9", "13", "15.8"],
        cases: &[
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
    },
    SeriesCase {
        name: "arguments_then_sizes_then_ranges_decide_the_error",
        timeline: Timeline::OneTo,
        values: &["3", "7", "4", "8", "6", "9", "5", "11"],
        cases: &[
            ("=FORECAST.ETS(9,B1:B7,A1:A8,-7.5,1,1)", "#N/A"),
            ("=FORECAST.ETS.CONFINT(9,B1:B7,A1:A8,-7.5,0,1,1)", "#N/A"),
            ("=FORECAST.ETS.SEASONALITY(B1:B7,A1:A8,-7.5,1)", "#N/A"),
            ("=FORECAST.ETS.STAT(B1:B8,A1:A8,-7.5,\"x\",1,1)", "#VALUE!"),
            ("=FORECAST.ETS(\"x\",B1:B8,A1:A8,1/0,1,1)", "#VALUE!"),
            ("=FORECAST.ETS(9,INT(1/0),A1:A8,\"x\",1,1)", "#DIV/0!"),
            (
                "=FORECAST.ETS(NA(),MINVERSE({1,1;1,1}),{1;2;3;4;5;6})",
                "#N/A",
            ),
            (
                "=FORECAST.ETS.SEASONALITY(NA(),MINVERSE({1,1;1,1}))",
                "#N/A",
            ),
            ("=FORECAST.ETS(7,MINVERSE({1,1;1,1}),NA())", "#NUM!"),
        ],
    },
    // R15: seasonality, completion, aggregation and statistic codes are not truncated; the
    // target and confidence level coerce as numbers.
    SeriesCase {
        name: "codes_must_be_whole_numbers_in_range",
        timeline: Timeline::Cells(&ONE_TO_13),
        values: &NOISY,
        cases: &[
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
    },
    // R14: a target 0.999 steps or more before the first point is #NUM!.
    SeriesCase {
        name: "targets_before_the_first_step",
        timeline: Timeline::Cells(&ONE_TO_13),
        values: &NOISY,
        cases: &[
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
    },
    // R14: FORECAST.ETS takes horizons below 2^31 steps, and CONFINT up to 2^31 − 1; far
    // horizons keep Excel's trend and interval.
    SeriesCase {
        name: "horizon_limits",
        timeline: Timeline::Cells(&ONE_TO_13),
        values: &NOISY,
        cases: &[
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
    },
    // R14: on a timeline from −10, the earliest target is −10.999 steps on.
    SeriesCase {
        name: "targets_on_a_negative_timeline",
        timeline: Timeline::Cells(&[
            "-10", "-9", "-8", "-7", "-6", "-5", "-4", "-3", "-2", "-1", "0", "1", "2",
        ]),
        values: &NOISY,
        cases: &[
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
    },
];

#[test]
fn each_rule_matches_excel() {
    assert_series_table(RULE_CASES);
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
