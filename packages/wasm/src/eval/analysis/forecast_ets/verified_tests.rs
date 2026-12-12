//! One Excel case for each rule verified bit for bit against Excel on the
//! random suites (R16 to R27 in the experiment log on #384): each case fails
//! when its rule is switched off.

use super::recorded_tests::assert_series;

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
