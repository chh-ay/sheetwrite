use super::FiniteNumber;
use crate::record::{from_json, to_json, RecordError};

#[test]
fn a_number_is_written_so_that_it_reads_as_the_same() {
    let cases = [
        ("0", "0"),
        ("-0", "0"),
        ("15.0", "15"),
        ("8.43", "8.43"),
        ("-0.249977111117893", "-0.249977111117893"),
        ("0.1000000000000000055511151231257827", "0.1"),
    ];

    for (json, written) in cases {
        let number: FiniteNumber = from_json(json).unwrap();
        assert_eq!(to_json(&number), written);
        assert_eq!(from_json(written), Ok(number));
    }

    for extreme in [f64::MIN, f64::MAX, f64::from_bits(1)] {
        let number = FiniteNumber::new(extreme).unwrap();
        assert_eq!(from_json(&to_json(&number)), Ok(number));
    }
}

#[test]
fn a_number_no_file_can_hold_is_refused() {
    let refused = Err(RecordError::InvalidField(String::new()));
    for json in ["1e999", "-1e999", "\"1\"", "true"] {
        assert_eq!(from_json::<FiniteNumber>(json), refused, "{json}");
    }

    assert_eq!(FiniteNumber::new(f64::NAN), None);
}
