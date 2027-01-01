//! DAX as Excel writes it.

use super::{check_syntax, DaxFault};

#[test]
fn measure_text_as_excel_writes_it_parses() {
    let measures = [
        "SUM(Orders[Amount])",
        "CALCULATE([Total], 'Clients'[Region]=\"East\")",
        "-- a note\nDIVIDE(SUM(Orders[Amount]), COUNTROWS(Orders))",
        "/* a note */ DISTINCTCOUNT('Orders'[Customer])",
        "VAR total = SUM(Orders[Amount]) RETURN IF(total > 100, total, BLANK())",
        "CALCULATE(SUM(Orders[Amount]), Orders[Region] IN {\"East\", \"West\"})",
        "SUMX(FILTER(Orders, Orders[Qty] > 1 && Orders[Price] < 5), Orders[Qty] * Orders[Price])",
        "CALCULATE(SUM(Orders[Amount]), ALLEXCEPT(Orders, Orders[Region]))",
        "AVERAGEX(VALUES(Orders[Customer]), [Total])",
        "SUMX(Orders, Orders[Qty] * RELATED(Products[Price]))",
        "IF(ISBLANK([Total]), 0, [Total] / CALCULATE([Total], ALL(Orders)))",
        "MAXX(Orders, Orders[Qty]) - MINX(Orders, Orders[Qty])",
        "NOT(OR(TRUE, FALSE())) || COUNTX(Orders, Orders[Note]) = 0",
    ];
    for measure in measures {
        assert_eq!(check_syntax(measure), Ok(()), "{measure}");
    }
    assert_eq!(
        check_syntax("1 + SELECTEDVALUE(Orders[Amount])"),
        Err(DaxFault::UnknownFunction("SELECTEDVALUE".to_owned()))
    );
}
