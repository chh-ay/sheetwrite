//! An inactive relationship and `USERELATIONSHIP`, checked against Excel's
//! own data model: each expected value is what Microsoft 365 Excel
//! 16.0.20625 on Windows returned for the same model and measure through
//! COM, weeks down with a grand total. Orders relate to days by order day
//! (active) and by ship day (inactive); one order ships on a day the days
//! table lacks.

use super::dax_measure_tests::{install_pivot, install_table, settled};
use super::CellStore;
use crate::convert::{f64_from_usize, usize_from_u32};
use crate::value::types::FormulaError;
use crate::value::types::Value;

/// Orders: order day, ship day and amount.
const ORDERS: [[f64; 3]; 6] = [
    [1.0, 2.0, 10.0],
    [1.0, 3.0, 20.0],
    [2.0, 2.0, 5.0],
    [3.0, 5.0, 7.0],
    [4.0, 4.0, 1.0],
    [5.0, 9.0, 100.0],
];

/// Days: day and week. Day 6 has no orders; day 9 is missing.
const DAYS: [[f64; 2]; 6] = [
    [1.0, 1.0],
    [2.0, 1.0],
    [3.0, 1.0],
    [4.0, 2.0],
    [5.0, 2.0],
    [6.0, 2.0],
];

/// A measure and Excel's value for week 1, week 2 and the grand total;
/// `None` where Excel's query fails.
struct ExcelMeasure {
    formula: &'static str,
    values: Option<[f64; 3]>,
}

const fn measure(formula: &'static str, values: [f64; 3]) -> ExcelMeasure {
    ExcelMeasure {
        formula,
        values: Some(values),
    }
}

const MEASURES: [ExcelMeasure; 11] = [
    measure("=SUM(Orders[Amount])", [42.0, 101.0, 143.0]),
    measure(
        "=CALCULATE(SUM(Orders[Amount]), USERELATIONSHIP(Orders[ShipDay], Days[Day]))",
        [35.0, 8.0, 143.0],
    ),
    measure(
        "=CALCULATE(COUNTROWS(Orders), USERELATIONSHIP(Days[Day], Orders[ShipDay]))",
        [3.0, 2.0, 6.0],
    ),
    measure(
        "=CALCULATE(SUMX(Orders, Orders[Amount] * RELATED(Days[Week])), USERELATIONSHIP(Orders[ShipDay], Days[Day]))",
        [35.0, 16.0, 51.0],
    ),
    measure(
        "=SUMX(Orders, Orders[Amount] * RELATED(Days[Week]))",
        [42.0, 202.0, 244.0],
    ),
    measure(
        "=CALCULATE(SUM(Orders[Amount]), USERELATIONSHIP(Orders[ShipDay], Days[Day]), ALL(Days))",
        [143.0, 143.0, 143.0],
    ),
    // The blank row of days exists for the inactive relationship too.
    measure("=COUNTROWS(VALUES(Days))", [3.0, 3.0, 7.0]),
    measure(
        "=CALCULATE(COUNTROWS(VALUES(Days)), USERELATIONSHIP(Orders[ShipDay], Days[Day]))",
        [3.0, 3.0, 7.0],
    ),
    measure("=COUNTROWS(ALL(Days))", [7.0, 7.0, 7.0]),
    // No relationship joins the columns.
    ExcelMeasure {
        formula: "=CALCULATE(SUM(Orders[Amount]), USERELATIONSHIP(Orders[Amount], Days[Week]))",
        values: None,
    },
    // A modifier outside CALCULATE.
    ExcelMeasure {
        formula: "=SUMX(Orders, USERELATIONSHIP(Orders[ShipDay], Days[Day]))",
        values: None,
    },
];

/// Orders and days on two sheets, the two relationships, and a model
/// pivot over orders with days' week down on a third sheet.
fn install_model() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let orders = store.add_sheet(3, ORDERS.len() + 1);
    let days = store.add_sheet(2, DAYS.len() + 1);
    let output = store.add_sheet(MEASURES.len() + 2, 12);
    let order_columns = ["OrderDay", "ShipDay", "Amount"];
    install_table(&mut store, orders, "Orders", &order_columns, ORDERS.len());
    install_table(&mut store, days, "Days", &["Day", "Week"], DAYS.len());
    for (row, values) in ORDERS.iter().enumerate() {
        for (column, value) in values.iter().enumerate() {
            store.set_number(orders, row + 1, column, *value, 0);
        }
    }
    for (row, values) in DAYS.iter().enumerate() {
        for (column, value) in values.iter().enumerate() {
            store.set_number(days, row + 1, column, *value, 0);
        }
    }
    let mut model: Vec<String> = [
        "ordered", "Orders", "OrderDay", "Days", "Day", "shipped", "Orders", "ShipDay", "Days",
        "Day",
    ]
    .map(String::from)
    .to_vec();
    for (index, entry) in MEASURES.iter().enumerate() {
        model.extend([
            format!("m{index}"),
            "Orders".into(),
            entry.formula.into(),
            String::new(),
            format!("Measure {index}"),
        ]);
    }
    assert!(
        store.set_relationships(model, vec![1]),
        "the model installs with the ship-day relationship inactive"
    );
    install_pivot(
        &mut store,
        output,
        ["Orders", "Days", "Week"],
        MEASURES.len(),
    );
    (store, output)
}

#[test]
fn use_relationship_matches_excel_data_model() {
    let (store, output) = install_model();
    let status = store.pivot_status(output);
    assert_eq!(status[0], 0, "the pivot shows output");
    let (rows, header_rows) = (usize_from_u32(status[3]), usize_from_u32(status[5]));
    // Excel's PivotTable lists weeks 1 and 2, the "(blank)" week of the
    // order whose ship day the days table lacks, and the grand total.
    assert_eq!(
        rows - header_rows,
        4,
        "weeks 1 and 2, the blank week and the grand total"
    );
    assert_eq!(
        settled(&store, output, header_rows + 2, 0),
        Value::text("(blank)")
    );
    // The values for week 1, week 2 and the grand total; the blank week's
    // were not queried from Excel.
    for (offset, row) in [header_rows, header_rows + 1, header_rows + 3]
        .into_iter()
        .enumerate()
    {
        let label = settled(&store, output, row, 0);
        if offset < 2 {
            assert_eq!(label, Value::Number(f64_from_usize(offset + 1)));
        }
        for (index, entry) in MEASURES.iter().enumerate() {
            let actual = settled(&store, output, row, index + 1);
            match entry.values {
                Some(values) => assert_eq!(
                    actual,
                    Value::Number(values[offset]),
                    "{} at {label:?}",
                    entry.formula
                ),
                None => assert_eq!(
                    actual,
                    Value::Error(FormulaError::Value),
                    "{} at {label:?}",
                    entry.formula
                ),
            }
        }
    }
}
