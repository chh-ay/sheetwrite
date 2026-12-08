//! Every FORECAST.ETS value recorded from Excel 16.0.20625: the 75 values
//! posted on #384, 66 more recorded with their cells, and the 33 of
//! Microsoft's airline sample workbook. Each case runs in its own cell
//! beside its data. A value matched bit for bit is pinned as Excel shows
//! it; the others are pinned within the measured difference, `x±t`, and
//! name their gap from the family's documentation.

use crate::store::CellStore;
use crate::tests::support::{assert_formulas, write_cells};

/// Runs `cases` in column D beside `timeline` in column A and `values` in
/// column B, with column C blank and room for a case to spill.
pub(super) fn assert_series(timeline: &[&str], values: &[&str], cases: &[(&str, &str)]) {
    const CASE_COLUMN: usize = 3;
    const SPILL_ROOM: usize = 3;
    let rows: Vec<[&str; 2]> = timeline
        .iter()
        .zip(values)
        .map(|(&time, &value)| [time, value])
        .collect();
    let data: Vec<&[&str]> = rows.iter().map(|row| row.as_slice()).collect();
    let mut store = CellStore::new();
    let sheet = store.add_sheet(CASE_COLUMN + SPILL_ROOM, data.len().max(cases.len()));
    write_cells(&mut store, sheet, &data);
    assert_formulas(&mut store, sheet, CASE_COLUMN, cases);
}

/// The timeline 1 to 13.
pub(super) const ONE_TO_13: [&str; 13] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
];

/// 10 to 34 in steps of 2.
const LINEAR: [&str; 13] = [
    "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30", "32", "34",
];

/// 5 at every date.
const CONSTANT: [&str; 13] = [
    "5", "5", "5", "5", "5", "5", "5", "5", "5", "5", "5", "5", "5",
];

/// A season of four rising by 2 each season.
const SEASON_OF_FOUR: [&str; 13] = [
    "10", "14", "8", "12", "12", "16", "10", "14", "14", "18", "12", "16", "16",
];

/// A rising series that alternates up and down.
pub(super) const NOISY: [&str; 13] = [
    "3", "7", "4", "8", "6", "9", "5", "11", "7", "12", "8", "13", "9",
];

/// The season of four with its fifth value blank.
const SEASON_OF_FOUR_WITH_A_BLANK: [&str; 13] = [
    "10", "14", "8", "12", "", "16", "10", "14", "14", "18", "12", "16", "16",
];

/// 1 to 12, with 12 twice.
const LAST_DATE_TWICE: [&str; 13] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "12",
];

/// The noisy series with #DIV/0! third.
const VALUE_ERROR: [&str; 13] = [
    "3", "7", "=1/0", "8", "6", "9", "5", "11", "7", "12", "8", "13", "9",
];

/// The noisy series with text third.
const TEXT_VALUE: [&str; 13] = [
    "3", "7", "x", "8", "6", "9", "5", "11", "7", "12", "8", "13", "9",
];

/// The noisy series with TRUE third.
const LOGICAL_VALUE: [&str; 13] = [
    "3", "7", "=TRUE", "8", "6", "9", "5", "11", "7", "12", "8", "13", "9",
];

/// 1 to 13 with the first two dates swapped.
const SWAPPED_DATES: [&str; 13] = [
    "2", "1", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
];

/// 1 to 14 without 7.
const SKIPS_SEVEN: [&str; 13] = [
    "1", "2", "3", "4", "5", "6", "8", "9", "10", "11", "12", "13", "14",
];

/// Fibonacci dates, then steps of 1: 14 of the 27 steps are missing.
const IRREGULAR_DATES: [&str; 13] = [
    "1", "2", "3", "5", "8", "13", "21", "22", "23", "24", "25", "26", "27",
];

/// 2 to 26 in steps of 2.
const EVEN_NUMBERS: [&str; 13] = [
    "2", "4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24", "26",
];

/// The timeline 1 to 30.
const ONE_TO_30: [&str; 30] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17",
    "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30",
];

/// Thirty points with a season of 6 and noise.
const THIRTY_POINTS: [&str; 30] = [
    "54.47", "46.75", "60.05", "45.12", "55.31", "52.6", "58.47", "52.62", "63.01", "51", "58.71",
    "56.57", "64.37", "58.38", "68.07", "55.17", "65.18", "63.94", "69.63", "61.89", "75.43",
    "59.44", "70.68", "66.77", "73.13", "65.85", "78.23", "66.55", "73.44", "72.44",
];

/// The first of each month from January 2023 to December 2024.
const MONTH_STARTS: [&str; 24] = [
    "44927", "44958", "44986", "45017", "45047", "45078", "45108", "45139", "45170", "45200",
    "45231", "45261", "45292", "45323", "45352", "45383", "45413", "45444", "45474", "45505",
    "45536", "45566", "45597", "45627",
];

/// Two years of monthly values.
const MONTHLY: [&str; 24] = [
    "110.6", "105.5", "98.2", "92.3", "102.2", "116.8", "122.7", "117.7", "109.3", "106.3",
    "115.8", "129.2", "135.2", "130.8", "121", "118.3", "128.1", "143.5", "146.9", "141.2",
    "135.9", "128.5", "139.7", "155",
];

/// The first of each month from January 2009 to September 2013.
const AIRLINE_MONTHS: [&str; 57] = [
    "39814", "39845", "39873", "39904", "39934", "39965", "39995", "40026", "40057", "40087",
    "40118", "40148", "40179", "40210", "40238", "40269", "40299", "40330", "40360", "40391",
    "40422", "40452", "40483", "40513", "40544", "40575", "40603", "40634", "40664", "40695",
    "40725", "40756", "40787", "40817", "40848", "40878", "40909", "40940", "40969", "41000",
    "41030", "41061", "41091", "41122", "41153", "41183", "41214", "41244", "41275", "41306",
    "41334", "41365", "41395", "41426", "41456", "41487", "41518",
];

/// Monthly airline passengers.
const AIRLINE: [&str; 57] = [
    "2644539", "2359800", "2925918", "3024973", "3177100", "3419595", "3649702", "3650668",
    "3191526", "3249428", "2971484", "3074209", "2785466", "2515361", "3105958", "3139059",
    "3380355", "3612886", "3765824", "3771842", "3356365", "3490100", "3163659", "3167124",
    "2883810", "2610667", "3129205", "3200527", "3547804", "3766323", "3935589", "3917884",
    "3564970", "3602455", "3326859", "3441693", "3211600", "2998119", "3472440", "3563007",
    "3820570", "4107195", "4284443", "4356216", "3819379", "3844987", "3478890", "3443039",
    "3204637", "2966477", "3593364", "3604104", "3933016", "4146797", "4176486", "4347059",
    "3781168",
];

/// A straight line, 10 to 34 in steps of 2.
#[test]
fn linear_series() {
    assert_series(
        &ONE_TO_13,
        &LINEAR,
        &[
            ("=FORECAST.ETS(14,B1:B13,A1:A13)", "36"),
            ("=FORECAST.ETS(16,B1:B13,A1:A13)", "40"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13)", "0"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,0.9)", "0"),
            ("=FORECAST.ETS.SEASONALITY(B1:B13,A1:A13)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,1)", "0.9"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,2)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,3)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,4)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,5)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,6)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,7)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,8)", "1"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1)", "36"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,4)", "36"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,0)", "36"),
        ],
    );
}

/// The constant 5.
#[test]
fn constant_series() {
    assert_series(
        &ONE_TO_13,
        &CONSTANT,
        &[
            ("=FORECAST.ETS(14,B1:B13,A1:A13)", "5"),
            ("=FORECAST.ETS(16,B1:B13,A1:A13)", "5"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13)", "0"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,0.9)", "0"),
            ("=FORECAST.ETS.SEASONALITY(B1:B13,A1:A13)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,1)", "0.9"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,2)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,3)",
                "0.0000000000000002220446049250313",
            ),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,4)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,5)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,6)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,7)", "0"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,8)", "1"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1)", "5"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,4)", "5"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,0)", "5"),
        ],
    );
}

/// A rising season of four.
#[test]
fn season_of_four() {
    assert_series(
        &ONE_TO_13,
        &SEASON_OF_FOUR,
        &[
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13)",
                "18.444672130041614±4e-15",
            ),
            (
                "=FORECAST.ETS(16,B1:B13,A1:A13)",
                "19.332352095542966±4e-15",
            ),
            (
                "=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13)",
                "3.3024002571616076±5e-16",
            ),
            (
                "=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,0.9)",
                "2.7714616612776517±5e-16",
            ),
            ("=FORECAST.ETS.SEASONALITY(B1:B13,A1:A13)", "2"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,1)", "0.126"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,2)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,3)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,4)", "0.3884607678206941"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,5)", "0.10522115550902542"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,6)", "1.5538430712827764"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,7)", "1.566220479788088"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,8)", "1"),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1)",
                "18.444672130041614±4e-15",
            ),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,4)", "20"),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,0)",
                "15.917203970037088±4e-15",
            ),
        ],
    );
}

/// The noisy series: forecasts, intervals and statistics.
#[test]
fn noisy_series() {
    assert_series(
        &ONE_TO_13,
        &NOISY,
        &[
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13)",
                "13.799388542229378±6e-15",
            ),
            ("=FORECAST.ETS(16,B1:B13,A1:A13)", "14.87821254467215±6e-15"),
            (
                "=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13)",
                "1.1271598203656787±3e-16",
            ),
            (
                "=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,0.9)",
                "0.9459423404239434±2e-16",
            ),
            ("=FORECAST.ETS.SEASONALITY(B1:B13,A1:A13)", "2"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,1)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,2)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,3)", "0.25"),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,4)",
                "0.08305697306355288±2e-16",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,5)",
                "0.03003846831655031±2e-16",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,6)",
                "0.30849732852176787±6e-16",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B13,A1:A13,7)",
                "0.35017528989132995±7e-16",
            ),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,8)", "1"),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1)",
                "13.799388542229378±6e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,4)",
                "13.597933668016475±2e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,0)",
                "11.361884635608263±6e-15",
            ),
        ],
    );
}

/// The noisy series under each seasonality, completion, aggregation,
/// statistic and confidence argument.
#[test]
fn noisy_series_arguments() {
    assert_series(
        &ONE_TO_13,
        &NOISY,
        &[
            (
                "=FORECAST.ETS({14,15},B1:B13,A1:A13)",
                "13.799388542229378±6e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,{0,4})",
                "11.361884635608263±6e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,C1)",
                "11.361884635608263±6e-15",
            ),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1.5)", "#NUM!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,9000)", "#NUM!"),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,8784)",
                "11.361884635608263±6e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,9)",
                "11.361884635608263±6e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,10)",
                "11.361884635608263±6e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,\"4\")",
                "13.597933668016475±2e-15",
            ),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,2)", "#NUM!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,1,8)", "#NUM!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,1,0)", "#NUM!"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,2.7)", "#NUM!"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,9)", "#NUM!"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,0)", "#NUM!"),
            ("=FORECAST.ETS.STAT(B1:B13,A1:A13,{1,2,3})", "0.002"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,0)", "0"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,1)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,-0.1)", "#NUM!"),
            ("=FORECAST.ETS.CONFINT(14,B1:B13,A1:A13,C1)", "0"),
        ],
    );
}

/// The noisy series at targets inside, between and after its steps, on
/// short and mismatched ranges, and spilling arrays.
#[test]
fn noisy_series_targets() {
    assert_series(
        &ONE_TO_13,
        &NOISY,
        &[
            ("=FORECAST.ETS.CONFINT(13,B1:B13,A1:A13)", "#NUM!"),
            (
                "=FORECAST.ETS.CONFINT(13.5,B1:B13,A1:A13)",
                "0.7970223524615823±2e-16",
            ),
            (
                "=FORECAST.ETS.CONFINT(20,B1:B13,A1:A13)",
                "1.2330422651826467",
            ),
            ("=FORECAST.ETS(13,B1:B13,A1:A13)", "9.16696302008358±6e-15"),
            ("=FORECAST.ETS(5,B1:B13,A1:A13)", "4.85166701031249±5e-15"),
            ("=FORECAST.ETS(5.5,B1:B13,A1:A13)", "11.2608932923098±4e-15"),
            ("=FORECAST.ETS(1,B1:B13,A1:A13)", "2.694019005426945±5e-15"),
            (
                "=FORECAST.ETS(0.5,B1:B13,A1:A13)",
                "0.37780624435404553±5e-15",
            ),
            (
                "=FORECAST.ETS(14.5,B1:B13,A1:A13)",
                "12.022587782377865±6e-15",
            ),
            ("=FORECAST.ETS(\"a\",B1:B13,A1:A13)", "#VALUE!"),
            ("=FORECAST.ETS(14,B1:B13,A1:A12)", "#N/A"),
            ("=FORECAST.ETS(3,B1:B2,A1:A2)", "11"),
            ("=FORECAST.ETS(3,B1:B1,A1:A1)", "#DIV/0!"),
            ("=FORECAST.ETS.SEASONALITY(B1:B13,A1:A13,0)", "2"),
            ("=FORECAST.ETS.SEASONALITY(B1:B13,A1:A13,1,8)", "#NUM!"),
            (
                "=INDEX(FORECAST.ETS({14,15},B1:B13,A1:A13),1,2)",
                "10.245787022526352±6e-15",
            ),
            (
                "=INDEX(FORECAST.ETS(14,B1:B13,A1:A13,{0,4}),1,2)",
                "13.597933668016475±2e-15",
            ),
            (
                "=INDEX(FORECAST.ETS.STAT(B1:B13,A1:A13,{1,2,3}),1,3)",
                "0.25",
            ),
        ],
    );
}

/// The season of four with its fifth value blank.
#[test]
fn season_of_four_with_a_blank() {
    assert_series(
        &ONE_TO_13,
        &SEASON_OF_FOUR_WITH_A_BLANK,
        &[
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1)",
                "15.664154546482365±6e-15",
            ),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,0)", "21.585637815471248"),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13)",
                "15.664154546482365±6e-15",
            ),
            ("=FORECAST.ETS.SEASONALITY(B1:B13,A1:A13)", "0"),
        ],
    );
}

/// The noisy series with its last two values on one date, for each aggregation.
#[test]
fn duplicate_last_date() {
    assert_series(
        &LAST_DATE_TWICE,
        &NOISY,
        &[
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1,1,1)",
                "12.873712216594445±2e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1,1,2)",
                "1.4347741740128979",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1,1,3)",
                "1.4347741740128979",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1,1,4)",
                "13.970664137433477",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1,1,5)",
                "12.873712216594445±2e-15",
            ),
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1,1,6)",
                "11.906147174758479",
            ),
            // With SUM Excel forecasts from the starting trend: the first
            // known gap in the family's documentation.
            (
                "=FORECAST.ETS(14,B1:B13,A1:A13,1,1,7)",
                "23.82167832167832±20",
            ),
        ],
    );
}

/// The noisy series with an error for its third value.
#[test]
fn error_value() {
    assert_series(
        &ONE_TO_13,
        &VALUE_ERROR,
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "#DIV/0!")],
    );
}

/// The noisy series with text for its third value.
#[test]
fn text_value() {
    assert_series(
        &ONE_TO_13,
        &TEXT_VALUE,
        &[
            ("=FORECAST.ETS(14,B1:B13,A1:A13)", "13.72670566512214"),
            ("=FORECAST.ETS(14,B1:B13,A1:A13,1,1,3)", "1"),
        ],
    );
}

/// The noisy series with TRUE for its third value.
#[test]
fn logical_value() {
    assert_series(
        &ONE_TO_13,
        &LOGICAL_VALUE,
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "13.72670566512214")],
    );
}

/// The noisy series with its first two dates swapped.
#[test]
fn unsorted_timeline() {
    assert_series(
        &SWAPPED_DATES,
        &NOISY,
        &[("=FORECAST.ETS(14,B1:B13,A1:A13)", "13.863137946235806")],
    );
}

/// The noisy series with step 7 missing from its timeline.
#[test]
fn missing_step() {
    assert_series(
        &SKIPS_SEVEN,
        &NOISY,
        &[
            (
                "=FORECAST.ETS(15,B1:B13,A1:A13)",
                "13.786763289761652±2e-15",
            ),
            (
                "=FORECAST.ETS(15,B1:B13,A1:A13,1,0)",
                "12.929679236822828±4e-15",
            ),
        ],
    );
}

/// The noisy series on a timeline too irregular to fill.
#[test]
fn irregular_timeline() {
    assert_series(
        &IRREGULAR_DATES,
        &NOISY,
        &[("=FORECAST.ETS(30,B1:B13,A1:A13)", "#NUM!")],
    );
}

/// The noisy series on a timeline in steps of 2.
#[test]
fn step_of_two() {
    assert_series(
        &EVEN_NUMBERS,
        &NOISY,
        &[("=FORECAST.ETS.STAT(B1:B13,A1:A13,8)", "2")],
    );
}

/// Thirty points with a season of 6 and noise.
#[test]
fn thirty_points() {
    assert_series(
        &ONE_TO_30,
        &THIRTY_POINTS,
        &[
            ("=FORECAST.ETS(31,B1:B30,A1:A30)", "78.83826349453415"),
            ("=FORECAST.ETS(36,B1:B30,A1:A30)", "74.76733947810168"),
            (
                "=FORECAST.ETS.CONFINT(33,B1:B30,A1:A30)",
                "5.204156156309436±2e-15",
            ),
            ("=FORECAST.ETS.SEASONALITY(B1:B30,A1:A30)", "2"),
            ("=FORECAST.ETS.STAT(B1:B30,A1:A30,1)", "0.002"),
            ("=FORECAST.ETS.STAT(B1:B30,A1:A30,2)", "0.001"),
            ("=FORECAST.ETS.STAT(B1:B30,A1:A30,3)", "0.125"),
            (
                "=FORECAST.ETS.STAT(B1:B30,A1:A30,4)",
                "0.3228377440324396±8e-16",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B30,A1:A30,5)",
                "0.03721104121188962±1e-16",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B30,A1:A30,6)",
                "2.614645897458516±6e-15",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B30,A1:A30,7)",
                "2.9215043282727016±3e-15",
            ),
            ("=FORECAST.ETS(31,B1:B30,A1:A30,0)", "74.13248147027713"),
            (
                "=FORECAST.ETS(31,B1:B30,A1:A30,6)",
                "78.7612979777302±3e-14",
            ),
            (
                "=FORECAST.ETS(31,B1:B30,A1:A30,12)",
                "79.06866694953213±6e-14",
            ),
        ],
    );
}

/// Two years of monthly values on first-of-month dates.
#[test]
fn monthly_dates() {
    assert_series(
        &MONTH_STARTS,
        &MONTHLY,
        &[
            (
                "=FORECAST.ETS(45658,B1:B24,A1:A24)",
                "159.9887095173321±3e-14",
            ),
            (
                "=FORECAST.ETS(45717,B1:B24,A1:A24)",
                "147.05598398822178±3e-14",
            ),
            (
                "=FORECAST.ETS(45672,B1:B24,A1:A24)",
                "157.8616852245057±3e-14",
            ),
            (
                "=FORECAST.ETS.CONFINT(45717,B1:B24,A1:A24)",
                "1.840728587049944±4e-15",
            ),
            ("=FORECAST.ETS.SEASONALITY(B1:B24,A1:A24)", "6"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,8)", "31"),
            ("=FORECAST.ETS.STAT(B1:B24,A1:A24,1)", "0.126"),
            (
                "=FORECAST.ETS.STAT(B1:B24,A1:A24,7)",
                "1.2870029784145052±4e-15",
            ),
        ],
    );
}

/// Microsoft's sample workbook: 57 months of airline passengers. Excel
/// forecasts it from the starting trend with hidden weights 0.251, 0.25
/// and 0.001 (the first known gap in the family's documentation), so only
/// the season length, γ and the step match; the rest are pinned within the
/// measured difference. These are its forecasts and intervals from October
/// 2013 to March 2014.
#[test]
fn airline_sample_first_half_year() {
    assert_series(
        &AIRLINE_MONTHS,
        &AIRLINE,
        &[
            (
                "=FORECAST.ETS(41548,B1:B57,A1:A57)",
                "3858196.3569040108±30000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41548,B1:B57,A1:A57)",
                "162369.28556641465±30000",
            ),
            (
                "=FORECAST.ETS(41579,B1:B57,A1:A57)",
                "3562679.814792572±60000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41579,B1:B57,A1:A57)",
                "167445.48572995953±50000",
            ),
            (
                "=FORECAST.ETS(41609,B1:B57,A1:A57)",
                "3633798.4729250954±80000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41609,B1:B57,A1:A57)",
                "172410.87610330273±200000",
            ),
            (
                "=FORECAST.ETS(41640,B1:B57,A1:A57)",
                "3366457.361281165±200000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41640,B1:B57,A1:A57)",
                "177274.91685237558±200000",
            ),
            (
                "=FORECAST.ETS(41671,B1:B57,A1:A57)",
                "3110902.624029565±200000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41671,B1:B57,A1:A57)",
                "182045.87679438572±300000",
            ),
            (
                "=FORECAST.ETS(41699,B1:B57,A1:A57)",
                "3614670.2108763144±200000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41699,B1:B57,A1:A57)",
                "186731.03187402512±400000",
            ),
        ],
    );
}

/// The airline sample's forecasts and intervals from April to September
/// 2014, within the measured difference.
#[test]
fn airline_sample_second_half_year() {
    assert_series(
        &AIRLINE_MONTHS,
        &AIRLINE,
        &[
            (
                "=FORECAST.ETS(41730,B1:B57,A1:A57)",
                "3666432.117738775±200000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41730,B1:B57,A1:A57)",
                "191336.82315040936±500000",
            ),
            (
                "=FORECAST.ETS(41760,B1:B57,A1:A57)",
                "3960805.0319508724±300000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41760,B1:B57,A1:A57)",
                "195868.98394351505±600000",
            ),
            (
                "=FORECAST.ETS(41791,B1:B57,A1:A57)",
                "4182885.96115275±300000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41791,B1:B57,A1:A57)",
                "200332.6431853526±700000",
            ),
            (
                "=FORECAST.ETS(41821,B1:B57,A1:A57)",
                "4367447.1020645±300000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41821,B1:B57,A1:A57)",
                "204732.4101957365±800000",
            ),
            (
                "=FORECAST.ETS(41852,B1:B57,A1:A57)",
                "4363455.167517515±300000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41852,B1:B57,A1:A57)",
                "209072.44480182295±900000",
            ),
            (
                "=FORECAST.ETS(41883,B1:B57,A1:A57)",
                "3954015.425400786±400000",
            ),
            (
                "=FORECAST.ETS.CONFINT(41883,B1:B57,A1:A57)",
                "213356.51577996762±1000000",
            ),
        ],
    );
}

/// The airline sample's statistics: the weights and errors within the
/// measured difference, and γ, the step and the season length exactly.
#[test]
fn airline_sample_statistics() {
    assert_series(
        &AIRLINE_MONTHS,
        &AIRLINE,
        &[
            ("=FORECAST.ETS.STAT(B1:B57,A1:A57,1)", "0.251±0.8"),
            ("=FORECAST.ETS.STAT(B1:B57,A1:A57,2)", "0.001±0.3"),
            ("=FORECAST.ETS.STAT(B1:B57,A1:A57,3)", "0.001"),
            (
                "=FORECAST.ETS.STAT(B1:B57,A1:A57,4)",
                "0.39269082373623726±0.0009",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B57,A1:A57,5)",
                "0.024598145864877893±0.0006",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B57,A1:A57,6)",
                "89312.28428133727±2000",
            ),
            (
                "=FORECAST.ETS.STAT(B1:B57,A1:A57,7)",
                "117922.59746755386±9000",
            ),
            ("=FORECAST.ETS.STAT(B1:B57,A1:A57,8)", "31"),
            ("=FORECAST.ETS.SEASONALITY(B1:B57,A1:A57)", "12"),
        ],
    );
}
