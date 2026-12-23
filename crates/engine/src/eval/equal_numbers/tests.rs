use super::{whole_band, EqualNumbers};

/// Numbers of every size that a cell can hold, with few and with many digits,
/// and just beside powers of ten.
fn numbers() -> Vec<f64> {
    let mut numbers = vec![0.0, f64::MAX, 0.1 + 0.2];
    for exponent in -290..=308 {
        let power = 10.0_f64.powi(exponent);
        numbers.extend([power, power.next_down(), power.next_up()]);
        numbers.extend([1.5, 3.0, 9.999_999_999_999_995, 1.0 / 3.0].map(|digits| digits * power));
    }
    numbers.extend((0..2_000).map(|step| 1.234_567_890_123_45 * 1.37_f64.powi(step - 1_000)));
    numbers.retain(|number| number.is_finite());

    let negative: Vec<f64> = numbers.iter().map(|number| -number).collect();
    numbers.extend(negative);
    numbers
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
