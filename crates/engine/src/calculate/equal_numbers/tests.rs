use super::{whole_band, EqualNumbers};
use crate::number_text::number_format::significant;

/// Numbers of every size up to the largest that a cell can hold, with few and
/// with many digits, and just beside powers of ten.
fn numbers() -> Vec<f64> {
    const LARGEST: f64 = 9.999_999_999_999_99e307;

    let mut numbers = vec![
        0.0,
        LARGEST,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        0.1 + 0.2,
    ];
    for exponent in (-323..=308).step_by(21) {
        let power = 10.0_f64.powi(exponent);
        numbers.extend([power, power.next_down(), power.next_up()]);
        numbers.extend([1.5, 3.0, 9.999_999_999_999_995, 1.0 / 3.0].map(|digits| digits * power));
    }
    numbers.extend((0..50).map(|step| 1.234_567_890_123_45 * 1e6_f64.powi(step - 25)));
    // From 1e-296 on up, where an exponent less a digit no longer fits a double.
    numbers.extend((0..50).map(|step| 1.246_287_001_287_001_2e-308 * 2.0_f64.powi(step)));
    numbers.retain(|&number| number <= LARGEST);

    let negative: Vec<f64> = numbers.iter().map(|number| -number).collect();
    numbers.extend(negative);
    numbers
}

#[test]
fn a_band_holds_the_numbers_with_the_same_15_digits_and_no_others() {
    for number in numbers() {
        let band = whole_band(number);
        let is_equal = |other: f64| significant(other) == significant(number);

        assert!(is_equal(band.low) && is_equal(band.high), "{number:e}");
        assert!(!is_equal(band.low.next_down()), "below {number:e}");
        assert!(!is_equal(band.high.next_up()), "above {number:e}");
        assert!(band.low <= number && number <= band.high, "{number:e}");
    }
}

#[test]
fn a_cell_at_the_edge_of_the_band_is_decided_by_the_band() {
    for number in numbers() {
        let band = whole_band(number);
        let edges = [
            band.low.next_down(),
            band.low,
            band.low.next_up(),
            number,
            band.high.next_down(),
            band.high,
            band.high.next_up(),
            -number,
            0.0,
        ];

        for other in edges {
            let equal = EqualNumbers::of(number);
            assert_eq!(
                equal.compare(other),
                band.compare(other),
                "{other:e} against {number:e}"
            );
        }
    }
}
