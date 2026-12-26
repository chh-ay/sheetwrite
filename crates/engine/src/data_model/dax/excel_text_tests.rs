//! The DAX text Sheetwrite exchanges with Excel's data model. XLSX export
//! writes a measure as DAX, and import reads Excel's measures, only when
//! every function they call is in `packages/xlsx`'s `DAX_FUNCTIONS`; these
//! tests keep that list equal to the functions this engine evaluates, and
//! check that measure text as Excel writes it parses here.

use super::bind::function_names;
use super::check_syntax;

/// The list export and import check measure functions against.
const XLSX_FUNCTIONS: &str =
    include_str!("../../../../../packages/xlsx/src/model/dax-functions.ts");

/// The names in the list, from its `"NAME",` lines.
fn xlsx_function_names() -> std::collections::BTreeSet<&'static str> {
    XLSX_FUNCTIONS
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
        .collect()
}

#[test]
fn xlsx_exchanges_exactly_the_functions_dax_evaluates() {
    let xlsx = xlsx_function_names();
    let engine = function_names();
    let only_xlsx: Vec<_> = xlsx.difference(&engine).collect();
    let only_engine: Vec<_> = engine.difference(&xlsx).collect();
    assert!(
        only_xlsx.is_empty() && only_engine.is_empty(),
        "packages/xlsx/src/model/dax-functions.ts lists {only_xlsx:?} that DAX does not evaluate, and misses {only_engine:?} that it does"
    );
}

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
        assert!(check_syntax(measure), "DAX reads {measure}");
    }
    assert!(
        !check_syntax("SELECTEDVALUE(Orders[Amount])"),
        "a function DAX does not evaluate is refused"
    );
}
