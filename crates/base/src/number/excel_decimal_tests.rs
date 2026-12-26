use crate::number::excel_decimal;
use crate::number::ExcelDecimal;

#[test]
fn refuses_what_is_no_number_to_excel() {
    for text in [
        "inf",
        "-infinity",
        "nan",
        "1E400",
        "-1E400",
        "",
        "1E",
        "1,5",
    ] {
        assert_eq!(excel_decimal(text), None, "{text}");
        assert_eq!(ExcelDecimal::read(text), None, "{text}");
    }
}

#[test]
fn reads_digits_after_the_fifteenth_as_zeros() {
    assert_eq!(
        excel_decimal("9007199254740993"),
        Some(9_007_199_254_740_990.0)
    );
    assert_eq!(
        excel_decimal("0.001234567890123456"),
        Some(0.001_234_567_890_123_45)
    );
}

#[test]
fn tells_a_written_zero_from_a_number_too_small_to_hold() {
    assert_eq!(ExcelDecimal::read("-0.0"), Some(ExcelDecimal::Zero));
    assert_eq!(
        ExcelDecimal::read("-1E-309"),
        Some(ExcelDecimal::TooSmall(-1e-309))
    );
    assert_eq!(excel_decimal("-1E-309").map(f64::to_bits), Some(0));
}
