//! One Excel case for each rule verified bit for bit against Excel on the
//! random suites (R16 to R27 in the experiment log on #384): each case fails
//! when its rule is switched off.

use super::recorded_tests::{assert_series, assert_series_table, SeriesCase, Timeline};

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

/// One case per verified rule.
const VERIFIED_CASES: &[SeriesCase] = &[
    // R20: the weight lists include sixths and twelfths. Excel picks α = 0.666667 here (a
    // late trend this unsteady also takes the drift fallback, so β shows 0.001).
    SeriesCase {
        name: "weights_in_sixths",
        timeline: Timeline::OneTo,
        values: &[
            "50.79", "49.45", "47.37", "46.9", "47.31", "46.58", "47.11", "47.92", "47.47",
            "47.41", "46.67", "47.75", "49.52", "50.02",
        ],
        cases: &[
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
    },
    // R21: when the trend after the middle of the series varies more than its mean, Excel
    // forecasts from the last point along the starting trend and shows β = 0.001, while
    // the errors keep the chosen β.
    SeriesCase {
        name: "unsteady_late_trend_drifts_from_the_last_point",
        timeline: Timeline::OneTo,
        values: &[
            "50.93", "50.47", "52.42", "51.29", "52.43", "53.25", "53.12", "52.29", "52.2", "50.07",
        ],
        cases: &[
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
    },
    // R17: each step moves the level by `α·e + trend` added to the level, an order that
    // changes the last digit of these results.
    SeriesCase {
        name: "level_step_order",
        timeline: Timeline::OneTo,
        values: &[
            "50.16", "48.62", "49.31", "50.4", "50.41", "50.28", "49.57", "51.6", "50.87", "51.1",
            "51.14",
        ],
        cases: &[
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
    },
    // R16: a series without seasons is fitted with two hidden seasons that move by γ = ε;
    // they change the last digit of this MAE.
    SeriesCase {
        name: "hidden_seasons_without_a_season",
        timeline: Timeline::OneTo,
        values: &[
            "12.635", "12.459", "11.928", "16.544", "16.457", "16.955", "15.321", "15.32",
            "15.457", "15.269", "12.968", "12.899", "17.338", "16.504", "17.013", "16.786",
        ],
        cases: &[(
            "=FORECAST.ETS.STAT(B1:B16,A1:A16,6,0)",
            "1.4189052054851892",
        )],
    },
    // R18: before forecasting, the seasons' mean moves into the level.
    SeriesCase {
        name: "seasons_centered_before_forecasting",
        timeline: Timeline::OneTo,
        values: &[
            "10.664", "10.914", "11.264", "7.903", "8.429", "7.758", "7.521",
        ],
        cases: &[("=FORECAST.ETS(14,B1:B7,A1:A7,0)", "2.3903172753485618")],
    },
    // R22: the holdout is at least two periods: 12 of these 43 points, where a fifth would
    // be 10.
    SeriesCase {
        name: "holdout_of_two_periods",
        timeline: Timeline::OneTo,
        values: &[
            "38.74", "38.24", "44.88", "37.84", "34.99", "36.96", "38.63", "40.34", "47.76",
            "39.29", "38.36", "41.84", "41.26", "42.56", "49.2", "41.06", "39.13", "41.7", "43.54",
            "42.42", "50.73", "44.78", "41.51", "43.11", "45.24", "45.02", "52.52", "43.94",
            "42.96", "45.26", "46.61", "48.05", "53.72", "47.07", "43.42", "45.65", "49.23",
            "48.82", "56.95", "47.71", "45.04", "48.76", "50.49",
        ],
        cases: &[
            ("=FORECAST.ETS.STAT(B1:B43,A1:A43,1,6)", "0.501"),
            ("=FORECAST.ETS.STAT(B1:B43,A1:A43,3,6)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B43,A1:A43,6,6)",
                "0.9946727204347994",
            ),
            ("=FORECAST.ETS.STAT(B1:B43,A1:A43,7,6)", "1.106882041354534"),
            ("=FORECAST.ETS(44,B1:B43,A1:A43,6)", "50.595795604730334"),
        ],
    },
    // R23: a forecast within 3e-7 of zero and at least a thousand times smaller than the
    // starting trend shows as 0.
    SeriesCase {
        name: "tiny_forecast_shows_zero",
        timeline: Timeline::OneTo,
        values: &[
            "3.6", "3.3", "3", "2.7", "2.4", "2.1", "1.8", "1.5", "1.2", "0.9", "0.6", "0.3",
        ],
        cases: &[("=FORECAST.ETS(13,B1:B12,A1:A12,0)", "0")],
    },
    // R24: of equally common gaps, the step is the smallest.
    SeriesCase {
        name: "tied_gaps_take_the_smallest_step",
        timeline: Timeline::Cells(&["37680", "37708", "37739", "37769", "37800", "37830"]),
        values: &["82.569", "84.357", "84.886", "81.387", "82.774", "83.785"],
        cases: &[("=FORECAST.ETS.STAT(B1:B6,A1:A6,8,0)", "30")],
    },
    // R25: a missing step is interpolated in timeline units, `low + (high - low)·elapsed /
    // span`, which changes the last digits here.
    SeriesCase {
        name: "interpolation_in_timeline_units",
        timeline: Timeline::Cells(&[
            "5", "10", "15", "20", "25", "30", "35", "40", "45", "50", "55", "60", "65", "70",
            "75", "80", "90", "95", "105",
        ]),
        values: &[
            "65.453", "53.665", "49.766", "61.47", "65.607", "53.035", "50.1", "60.085", "64.749",
            "51.886", "50.052", "59.314", "64.208", "52.333", "49.651", "60.612", "50.554",
            "50.249", "65.184",
        ],
        cases: &[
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
    },
    // R28: each period the long stage finds carries the power of the bin whose frequency
    // is nearest `1 / period` (the lower bin on an exact tie). Here 8, the autocorrelation
    // peak, ties between bins 12 and 13 and takes bin 12, not the strongest bin 13, so the
    // 7 found at lag 15 outranks it.
    SeriesCase {
        name: "found_periods_carry_their_own_bin_power",
        timeline: Timeline::OneTo,
        values: &SINE_PERIOD_7_56,
        cases: &[("=FORECAST.ETS.SEASONALITY(B1:B100,A1:A100)", "7")],
    },
    SeriesCase {
        name: "values_on_one_date_add_in_the_order_of_the_sort",
        timeline: Timeline::Cells(&["5", "4", "6", "1", "7", "5", "8", "9", "5", "3", "5", "2"]),
        values: &[
            "27.86", "32.54", "5.03", "39.05", "5.34", "39.15", "11.34", "3.65", "8.88", "35.51",
            "30.48", "10.63",
        ],
        cases: &[
            (
                "=FORECAST.ETS(11,B1:B12,A1:A12,0,1,7)",
                "1.4370825318364677",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B12,A1:A12,6,0,1,7)",
                "16.587129027931866",
            ),
        ],
    },
    SeriesCase {
        name: "values_on_one_date_add_from_the_last_in_a_sorted_timeline",
        timeline: Timeline::Cells(&["1", "2", "3", "4", "4", "4", "5", "6", "7"]),
        values: &[
            "7.03", "29.9", "5.82", "24.64", "7.77", "39.48", "35.05", "19.35", "35.98",
        ],
        cases: &[
            ("=FORECAST.ETS(9,B1:B9,A1:A9,0,1,7)", "40.69031439278308"),
            (
                "=FORECAST.ETS.STAT(B1:B9,A1:A9,6,0,1,1)",
                "8.866258291502817",
            ),
        ],
    },
];

#[test]
fn each_verified_rule_matches_excel() {
    assert_series_table(VERIFIED_CASES);
}

/// A sinusoid of period 4.6 sampled at 40 points.
const SINE_PERIOD_4_6: [&str; 40] = [
    "12.937252",
    "11.195203",
    "7.54909",
    "7.807492",
    "11.558752",
    "12.826783",
    "9.5915",
    "7.006994",
    "9.19061",
    "12.663656",
    "11.893264",
    "8.106736",
    "7.336344",
    "10.80939",
    "12.993006",
    "10.4085",
    "7.173217",
    "8.441248",
    "12.192508",
    "12.45091",
    "8.804797",
    "7.062748",
    "10.0",
    "12.937252",
    "11.195203",
    "7.54909",
    "7.807492",
    "11.558752",
    "12.826783",
    "9.5915",
    "7.006994",
    "9.19061",
    "12.663656",
    "11.893264",
    "8.106736",
    "7.336344",
    "10.80939",
    "12.993006",
    "10.4085",
    "7.173217",
];

/// A season of 6 in noise, just below and just above the noise level at
/// which Excel stops reporting it.
const NOISY_SIX_KEPT: [&str; 36] = [
    "60.980503",
    "65.948285",
    "48.213687",
    "45.40782",
    "58.964821",
    "58.997425",
    "63.927385",
    "47.604935",
    "44.219299",
    "57.449451",
    "49.803887",
    "56.728248",
    "50.845462",
    "51.088208",
    "53.256857",
    "63.709203",
    "48.387456",
    "56.35853",
    "51.459995",
    "56.055427",
    "48.708007",
    "33.417094",
    "46.395346",
    "57.16413",
    "48.675341",
    "52.813867",
    "51.17684",
    "49.003185",
    "45.267903",
    "50.124846",
    "57.24502",
    "55.504757",
    "52.253002",
    "37.64174",
    "45.354224",
    "56.679074",
];
const NOISY_SIX_LOST: [&str; 36] = [
    "61.004735",
    "66.005273",
    "48.219426",
    "45.409141",
    "59.007486",
    "59.02053",
    "63.963405",
    "47.58855",
    "44.20906",
    "57.498938",
    "49.809908",
    "56.742277",
    "50.829154",
    "51.085756",
    "53.282769",
    "63.78373",
    "48.387811",
    "56.37108",
    "51.446146",
    "56.072844",
    "48.715723",
    "33.370452",
    "46.387732",
    "57.179902",
    "48.650353",
    "52.818317",
    "51.194431",
    "49.018887",
    "45.25578",
    "50.112461",
    "57.254311",
    "55.519971",
    "52.274898",
    "37.611996",
    "45.342446",
    "56.692906",
];

/// A season of 12 in noise, kept and lost the same way.
const NOISY_TWELVE_KEPT: [&str; 36] = [
    "55.548719",
    "47.847915",
    "46.912012",
    "59.237791",
    "53.746726",
    "49.736599",
    "47.17876",
    "51.500864",
    "43.0686",
    "42.196028",
    "46.17848",
    "60.873716",
    "49.883175",
    "48.235211",
    "45.367819",
    "54.431449",
    "54.238257",
    "48.243004",
    "43.852361",
    "38.807077",
    "46.799597",
    "52.874734",
    "54.215373",
    "50.127322",
    "45.965512",
    "63.211119",
    "56.023987",
    "44.150051",
    "52.008911",
    "47.361299",
    "37.535148",
    "42.604044",
    "47.571579",
    "49.103672",
    "50.27863",
    "55.229754",
];
const NOISY_TWELVE_LOST: [&str; 36] = [
    "55.552851",
    "47.813405",
    "46.878294",
    "59.274554",
    "53.769283",
    "49.751027",
    "47.187932",
    "51.532197",
    "43.053443",
    "42.166259",
    "46.155558",
    "60.911046",
    "49.85967",
    "48.202591",
    "45.326569",
    "54.444767",
    "54.263212",
    "48.250146",
    "43.845308",
    "38.776489",
    "46.80264",
    "52.897056",
    "54.231655",
    "50.11223",
    "45.922897",
    "63.251551",
    "56.034718",
    "44.113215",
    "52.022991",
    "47.36414",
    "37.497279",
    "42.591978",
    "47.578388",
    "49.107599",
    "50.275709",
    "55.239553",
];

/// R27: seasonality detection. A sinusoid of period 4.6 in 40 points reports 4
/// (the long stage's autocorrelation peak, not the nearest whole period), and
/// noise flips a season to 0 where the periodogram peak stops standing out.
#[test]
fn seasonality_detection() {
    assert_numbered(
        &SINE_PERIOD_4_6,
        &[("=FORECAST.ETS.SEASONALITY(B1:B40,A1:A40)", "4")],
    );
    assert_numbered(
        &NOISY_SIX_KEPT,
        &[("=FORECAST.ETS.SEASONALITY(B1:B36,A1:A36)", "6")],
    );
    assert_numbered(
        &NOISY_SIX_LOST,
        &[("=FORECAST.ETS.SEASONALITY(B1:B36,A1:A36)", "0")],
    );
    assert_numbered(
        &NOISY_TWELVE_KEPT,
        &[("=FORECAST.ETS.SEASONALITY(B1:B36,A1:A36)", "12")],
    );
    assert_numbered(
        &NOISY_TWELVE_LOST,
        &[("=FORECAST.ETS.SEASONALITY(B1:B36,A1:A36)", "0")],
    );
}

/// A sinusoid of period 7.56 in 100 points.
const SINE_PERIOD_7_56: [&str; 100] = [
    "12.216038",
    "12.987472",
    "11.811413",
    "9.454519",
    "7.453217",
    "7.112127",
    "8.653602",
    "11.072776",
    "12.792621",
    "12.691995",
    "10.836494",
    "8.435694",
    "7.054644",
    "7.59363",
    "9.701296",
    "12.003683",
    "12.999896",
    "12.040518",
    "9.750954",
    "7.62374",
    "7.045577",
    "8.393362",
    "10.788492",
    "12.669615",
    "12.810453",
    "11.119195",
    "8.698349",
    "7.126031",
    "7.427215",
    "9.405562",
    "11.771415",
    "12.982507",
    "12.249344",
    "10.049864",
    "7.817879",
    "7.008389",
    "8.149089",
    "10.496372",
    "12.520078",
    "12.900979",
    "11.390772",
    "8.97394",
    "7.225982",
    "7.286369",
    "9.115734",
    "11.521541",
    "12.935476",
    "12.435814",
    "10.348279",
    "8.033705",
    "7.000932",
    "7.923211",
    "10.199319",
    "12.345494",
    "12.962674",
    "11.648527",
    "9.259728",
    "7.353502",
    "7.172492",
    "8.834696",
    "11.256545",
    "12.85927",
    "12.598076",
    "10.643232",
    "8.269074",
    "7.023282",
    "7.717973",
    "9.900285",
    "12.147601",
    "12.994924",
    "11.889898",
    "9.552873",
    "7.507324",
    "7.086716",
    "8.565238",
    "10.979062",
    "12.754648",
    "12.734518",
    "10.931792",
    "8.521644",
    "7.075216",
    "7.535415",
    "9.602242",
    "11.928363",
    "12.99741",
    "12.112487",
    "9.850462",
    "7.685919",
    "7.029894",
    "8.31004",
    "10.691848",
    "12.622649",
    "12.843782",
    "11.211092",
    "8.788908",
    "7.156218",
    "7.377351",
    "9.308152",
    "11.68996",
    "12.970106",
];
