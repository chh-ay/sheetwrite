//! Calculated columns in a model pivot, checked against Excel's own data
//! model. Microsoft 365 Excel 16.0.20625 on Windows returned each column's
//! row values for the same model through COM, as DAX `ADDCOLUMNS` queries
//! (a calculated column is its formula in each row's context, with no
//! filter), and each pivot value as the equivalent `SUMMARIZECOLUMNS`
//! query with an iterator. `NoTransition`'s pivot values are sums of its
//! row values, 15 in every row; an iterator would see the region filter,
//! which a calculated column does not.

use super::dax_measure_tests::{
    assert_excel_values, install_pivot, measure, settled, ExcelMeasure, Fixture,
};
use crate::value::types::FormulaError;
use crate::value::types::Value;

/// The calculated columns: `[table, name, formula]`.
const COLUMNS: [[&str; 3]; 6] = [
    // Excel's rows: 20, 20, 15, 28, 5.
    ["orders", "Revenue", "=Orders[Qty] * [Price]"],
    // North, South, North, North, BLANK.
    ["orders", "Region", "=RELATED(Customers[Region])"],
    // small, small, big, big, big.
    ["orders", "Big", "=IF([Qty] > 2, \"big\", \"small\")"],
    // c1 5, c2 1, c3 4, c4 BLANK.
    ["customers", "CustomerQty", "=CALCULATE(SUM(Orders[Qty]))"],
    // A measure reference turns the row into filters too: 5, 1, 4, BLANK.
    ["customers", "UnitsMeasure", "=[Units]"],
    // Without CALCULATE the row filters nothing: 15 in every row.
    ["customers", "NoTransition", "=SUM(Orders[Qty])"],
];

const NONE: Option<f64> = None;

/// Measures over the calculated columns, by a blank region, North, South,
/// West and the grand total. `Units` is the measure `UnitsMeasure` names.
/// West's one customer, c4, has no orders: only its `NoTransition` row, 15,
/// is not BLANK.
const MEASURES: [ExcelMeasure; 7] = [
    measure(
        "Units",
        "=SUM(Orders[Qty])",
        [Some(5.0), Some(9.0), Some(1.0), NONE, Some(15.0)],
    ),
    measure(
        "Calc Revenue",
        "=SUM(Orders[Revenue])",
        [Some(5.0), Some(63.0), Some(20.0), NONE, Some(88.0)],
    ),
    measure(
        "Big Orders",
        "=COUNTROWS(FILTER(Orders, Orders[Big] = \"big\"))",
        [Some(1.0), Some(2.0), NONE, NONE, Some(3.0)],
    ),
    measure(
        "North Orders",
        "=COUNTROWS(FILTER(Orders, Orders[Region] = \"North\"))",
        [NONE, Some(3.0), NONE, NONE, Some(3.0)],
    ),
    measure(
        "Customer Qty",
        "=SUM(Customers[CustomerQty])",
        [NONE, Some(9.0), Some(1.0), NONE, Some(10.0)],
    ),
    measure(
        "Units Column",
        "=SUM(Customers[UnitsMeasure])",
        [NONE, Some(9.0), Some(1.0), NONE, Some(10.0)],
    ),
    measure(
        "No Transition",
        "=SUM(Customers[NoTransition])",
        [NONE, Some(30.0), Some(15.0), Some(15.0), Some(60.0)],
    ),
];

#[test]
fn calculated_columns_match_excel_data_model() {
    assert_excel_values(&MEASURES, &COLUMNS);
}

/// Columns that reach each other are an error in every row, as Excel's
/// data model refuses a circular dependency, and a column that names a
/// column its table lacks is `#REF!`; neither stops the pivot.
#[test]
fn calculated_column_cycles_and_bad_names_show_errors() {
    let columns = [
        ["customers", "Loop", "=[Back] + 1"],
        ["customers", "Back", "=[Loop]"],
        ["customers", "Missing", "=[Nowhere]"],
    ];
    let measures = [
        measure("Loop Sum", "=SUM(Customers[Loop])", [NONE; 5]),
        measure("Missing Sum", "=SUM(Customers[Missing])", [NONE; 5]),
        measure("Units", "=SUM(Orders[Qty])", [NONE; 5]),
    ];
    let fixture = Fixture::new(&measures, &columns);
    let rows = fixture.rows(measures.len());
    let total = rows
        .last()
        .map(|row| row.values.clone())
        .unwrap_or_default();
    assert_eq!(
        total,
        vec![
            Value::Error(FormulaError::Value),
            Value::Error(FormulaError::Ref),
            Value::Number(15.0),
        ]
    );
}

/// A model pivot groups by a calculated column as by a table column, and
/// an edit that moves a row between its values moves the row's measure.
/// `Big` is Excel's `small, small, big, big, big` above; the units follow
/// the orders' quantities 2, 1, 3, 4 and 5.
#[test]
fn pivots_group_by_calculated_columns() {
    let units = [measure("Units", "=SUM(Orders[Qty])", [NONE; 5])];
    let mut fixture = Fixture::new(&units, &COLUMNS);
    let output = fixture.store.add_sheet(3, 8);
    // `Big` is the third calculated column, `c2`.
    install_pivot(&mut fixture.store, output, ["orders", "orders", "c2"], 1);
    let grid = |store: &super::CellStore| -> Vec<[Value; 2]> {
        (1..4)
            .map(|row| {
                [
                    settled(store, output, row, 0),
                    settled(store, output, row, 1),
                ]
            })
            .collect()
    };
    assert_eq!(
        grid(&fixture.store),
        [
            [Value::text("big"), Value::Number(12.0)],
            [Value::text("small"), Value::Number(3.0)],
            [Value::text("Grand Total"), Value::Number(15.0)],
        ]
    );

    // The second order's quantity becomes 4: it is big now.
    fixture.store.set_number(0, 2, 1, 4.0, 0);
    fixture.store.recompute_changed();
    assert_eq!(
        grid(&fixture.store),
        [
            [Value::text("big"), Value::Number(16.0)],
            [Value::text("small"), Value::Number(2.0)],
            [Value::text("Grand Total"), Value::Number(18.0)],
        ]
    );
}

/// The export reads a calculated column's values through `pivotQuery`,
/// Excel's rows above, one per data row of its table; a position past the
/// calculated columns has none.
#[test]
fn calculated_column_values_list_each_row() {
    let fixture = Fixture::new(&[], &COLUMNS);
    let values = |position: u32| fixture.store.pivot_query(0, 0, 3, &[position, 0]);
    let mut revenue = values(0);
    assert_eq!(revenue.take_kinds(), [1; 5]);
    assert_eq!(revenue.take_numbers(), [20.0, 20.0, 15.0, 28.0, 5.0]);
    let mut big = values(2);
    assert_eq!(big.take_kinds(), [2; 5]);
    assert_eq!(big.take_texts(), ["small", "small", "big", "big", "big"]);
    let mut unknown = values(9);
    assert!(unknown.take_kinds().is_empty());
}
