//! TEXT's limits, checked against Microsoft 365 Excel.

use crate::tests::support::assert_results_on;

/// TEXT's result holds at most 255 characters; a longer one is #VALUE!,
/// and so is a percent code that takes the number past the largest
/// double (verified in Microsoft 365 Excel 16.0; Excel check
/// text-percent-overflow).
#[test]
fn text_is_value_error_past_255_characters() {
    assert_results_on(
        &[],
        &[
            ("=TEXT(9.99999999999999E+307,\"0%\")", "#VALUE!"),
            ("=TEXT(-9.99999999999999E+307,\"0.0%;(0.0%)\")", "#VALUE!"),
            ("=TEXT(1E+305,\"0%%\")", "#VALUE!"),
            ("=TEXT(1E+305,\"0%\")", "#VALUE!"),
            ("=LEN(TEXT(1E+254,\"0\"))", "255"),
            ("=TEXT(1E+255,\"0\")", "#VALUE!"),
            ("=LEN(TEXT(1E+253,\"0;(0)\"))", "254"),
            ("=TEXT(-1E+253,\"0;(0)\")", "#VALUE!"),
            ("=TEXT(1E+250,\"0.0000\")", "#VALUE!"),
            ("=LEN(TEXT(1E+188,\"#,##0.000\"))", "255"),
            ("=TEXT(1E+190,\"#,##0.000\")", "#VALUE!"),
            ("=LEN(TEXT(-1E+187,\"#,##0.000\"))", "255"),
            ("=TEXT(-1E+188,\"#,##0.000\")", "#VALUE!"),
            ("=LEN(TEXT(REPT(\"a\",255),\"@\"))", "255"),
            ("=TEXT(REPT(\"a\",256),\"@\")", "#VALUE!"),
            ("=TEXT(REPT(\"a\",256),\"General\")", "#VALUE!"),
        ],
    );
}
