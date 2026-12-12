//! Model pivots and measures over a stored table: a read-only table whose
//! rows only Excel's data model holds, related to a workbook table.

use super::dax_measure_tests::{install_table, settled};
use super::pivot_tests::output_options;
use super::CellStore;
use crate::convert::usize_from_u32;
use crate::types::Value;

/// Stored sales (region, units) related to the workbook table of regions
/// (region, manager), with the measure `formula` and a model pivot over the
/// sales with managers down. Sales rows: East 2, West 3, East 4, North 5,
/// and a blank region with 6, which matches no region.
fn install(formula: &str) -> (CellStore, usize) {
    let mut store = CellStore::new();
    let regions = store.add_sheet(2, 4);
    let output = store.add_sheet(4, 20);
    install_table(&mut store, regions, "Regions", &["Region", "Manager"], 3);
    for (row, (region, manager)) in [("East", "Ann"), ("West", "Bo"), ("North", "Ann")]
        .iter()
        .enumerate()
    {
        store.set_string(regions, row + 1, 0, region, 0);
        store.set_string(regions, row + 1, 1, manager, 0);
    }
    assert!(store.set_stored_table(
        "Sales".into(),
        "Sales".into(),
        5,
        vec!["Region".into(), "Units".into()]
    ));
    assert!(store.set_stored_text_column(
        "Sales",
        0,
        vec![3, 4, 3, 5, 2],
        "EastWestNorth".into(),
        vec![4, 8, 13]
    ));
    assert!(store.set_stored_arithmetic_column("Sales", 1, 0, vec![4, 5, 6, 7, 8], -2.0, 1.0));
    let model = [
        "r1", "Sales", "Region", "Regions", "Region", "m0", "Sales", formula, "", "Measure",
    ];
    assert!(store.set_relationships(model.map(String::from).to_vec(), Vec::new()));
    let strings = ["pivot", "Sales", "Regions", "Manager", "m0"]
        .map(String::from)
        .to_vec();
    // Model source over the sales with one field, managers down, the measure.
    let mut numbers = vec![0.0, 3.0, 1.0, 1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    numbers.extend([1.0, 4.0, 7.0, -1.0]);
    let totals = 0b11;
    numbers.extend([0.0, 0.0, f64::from(totals)]);
    numbers.extend([0.0; 7]);
    numbers.extend(output_options(1, 0, totals));
    assert!(
        store.set_pivots(output, &numbers, strings),
        "the pivot installs"
    );
    store.recompute_changed();
    (store, output)
}

fn output_grid(store: &CellStore, output: usize) -> Vec<Vec<Value>> {
    let status = store.pivot_status(output);
    assert_eq!(status[0], 0, "the pivot shows output");
    let (rows, columns) = (usize_from_u32(status[3]), usize_from_u32(status[4]));
    (0..rows)
        .map(|row| {
            (0..columns)
                .map(|column| settled(store, output, row, column))
                .collect()
        })
        .collect()
}

/// A measure over the stored rows follows the relationship into the
/// workbook table: Ann has East and North (2 + 4 + 5), Bo has West, and the
/// blank region's row goes to the blank item, as in Excel's model.
#[test]
fn a_model_pivot_groups_stored_rows_by_a_related_workbook_column() {
    let (store, output) = install("=SUM(Sales[Units])");
    assert_eq!(
        output_grid(&store, output),
        vec![
            vec![Value::text("Row Labels"), Value::text("Measure")],
            vec![Value::text("Ann"), Value::Number(11.0)],
            vec![Value::text("Bo"), Value::Number(3.0)],
            vec![Value::text("(blank)"), Value::Number(6.0)],
            vec![Value::text("Grand Total"), Value::Number(20.0)],
        ]
    );
}

/// A calculated column computes on the stored rows like on a workbook
/// table's, and a measure reads it.
#[test]
fn a_calculated_column_computes_over_stored_rows() {
    let (mut store, output) = install("=SUM(Sales[Double])");
    let model = [
        "r1",
        "Sales",
        "Region",
        "Regions",
        "Region",
        "c1",
        "Sales",
        "=[Units] * 2",
        "\u{0}",
        "Double",
        "m0",
        "Sales",
        "=SUM(Sales[Double])",
        "",
        "Measure",
    ];
    assert!(store.set_relationships(model.map(String::from).to_vec(), Vec::new()));
    store.recompute_changed();
    assert_eq!(
        output_grid(&store, output).last().cloned(),
        Some(vec![Value::text("Grand Total"), Value::Number(40.0)])
    );
}

/// Replacing a stored column rebuilds the pivots that read it.
#[test]
fn a_replaced_stored_column_rebuilds_the_pivot() {
    let (mut store, output) = install("=SUM(Sales[Units])");
    assert!(store.set_stored_arithmetic_column("Sales", 1, 0, vec![3, 3, 3, 3, 3], 0.0, 1.0));
    store.recompute_changed();
    assert_eq!(
        output_grid(&store, output).last().cloned(),
        Some(vec![Value::text("Grand Total"), Value::Number(15.0)])
    );
}
