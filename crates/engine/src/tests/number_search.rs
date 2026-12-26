//! Numeric cells in search and filter: the needle check that skips writing
//! the number out must give the same answer as matching its text.

use crate::find_and_sort::find::TextNeedle;
use crate::number_text::float_text::NumberText;

#[test]
fn numeric_matches_equal_matching_the_number_text() {
    let numbers = [
        0.0,
        -0.0,
        7.0,
        -7.0,
        17.25,
        0.07,
        1e21,
        1e-7,
        0.1 + 0.2,
        f64::MAX,
        f64::from_bits(1),
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ];
    let needles = [
        "",
        "7",
        "-7",
        "17",
        ".25",
        "0.07",
        "x7",
        "7x",
        "INF",
        "inf",
        "nan",
        "NaN",
        "1e21",
        "1E-7",
        "e",
        " 7",
        "７",
        "17,25",
        "-",
        ".",
        "0.30000000000000004",
    ];
    let flags = [false, true].into_iter().flat_map(|case_insensitive| {
        [false, true].map(|whole_cell| (case_insensitive, whole_cell))
    });
    for number in numbers {
        let text = NumberText::of(number);
        let searches = needles
            .into_iter()
            .flat_map(|needle| flags.clone().map(move |flag| (needle, flag)));
        for (needle, (case_insensitive, whole_cell)) in searches {
            let text_needle = TextNeedle {
                text: needle,
                case_insensitive,
                whole_cell,
            };
            assert_eq!(
                text_needle.matches_number(number),
                text_needle.matches(text.as_str()),
                "{number:?} {needle:?} case_insensitive={case_insensitive} whole_cell={whole_cell}"
            );
        }
    }
}
