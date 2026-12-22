use super::outside_data::reads_outside_data;

#[test]
fn finds_calls_but_no_texts_sheets_or_longer_names() {
    for formula in [
        "WEBSERVICE(\"https://example.com/\")",
        "1+_xlfn.WEBSERVICE(A1&\"(\")",
        "IF(A1,rtd (\"server\",,\"topic\"))",
        "SUM('It''s (1)'!A1,CUBEVALUE(\"a\"))",
    ] {
        assert!(reads_outside_data(formula), "{formula}");
    }

    for formula in [
        "SUM(A1:B2)",
        "\"RTD(\"&LEN(A1)",
        "'RTD('!A1+SUM(1)",
        "MY.RTD(1)",
        "RTD+SUM(1)",
    ] {
        assert!(!reads_outside_data(formula), "{formula}");
    }
}
