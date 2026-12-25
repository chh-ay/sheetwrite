//! Stored tables: read-only tables whose rows only Excel's data model
//! holds, as columns read them, and model pivots and measures over one
//! related to a workbook table.

use std::rc::Rc;

use sheetwrite_document::{PackedColumn, PackedValues, StoredColumnType};

use super::dax_measure_tests::{install_table, settled};
use super::pivots::tests::{ModelSource, PivotPayload};
use super::stored_tables::{StoredColumn, StoredTable};
use super::CellStore;
use crate::convert::usize_from_u32;
use crate::types::Value;

/// `pivotQuery`'s question for a calculated column's values.
const CALCULATED_COLUMN_QUERY: u32 = 3;
/// `pivotQuery`'s question for a model field's distinct values.
const FIELD_ITEMS_QUERY: u32 = 4;
/// Five sales: a region by its number, where 2 is blank, and units.
fn sales(units: Vec<i32>) -> StoredTable {
    let names = ["East", "West", "North"].map(Rc::from);
    let regions = PackedColumn::new(
        StoredColumnType::Text,
        vec![3, 4, 3, 5, 2],
        PackedValues::Texts(Box::new(names)),
    );
    let scale = PackedValues::Scaled {
        base: -2.0,
        magnitude: 1.0,
    };
    let column = |id: &str, rows: Option<PackedColumn>| StoredColumn {
        id: id.into(),
        rows: rows.expect("the rows fit their values"),
    };
    StoredTable {
        id: "Sales".into(),
        name: "Sales".into(),
        rows: 5,
        columns: vec![
            column("Region", regions),
            column(
                "Units",
                PackedColumn::new(StoredColumnType::WholeNumber, units, scale),
            ),
        ],
    }
}

/// Stored sales (region, units) related to the workbook table of regions
/// (region, manager), with the measure `formula` and a model pivot over the
/// sales with managers down. Sales rows: East 2, West 3, East 4, North 5,
/// and a blank region with 6, which matches no region.
fn install(formula: &str) -> (CellStore, u32) {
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
    store.add_stored_table(sales(vec![4, 5, 6, 7, 8]));
    let model = [
        "r1", "Sales", "Region", "Regions", "Region", "m0", "Sales", formula, "", "Measure",
    ];
    assert!(
        store.set_relationships(model.map(String::from).to_vec(), Vec::new()),
        "the model installs"
    );
    // Model source over the sales with one field, managers down, the measure.
    assert!(
        store.set_pivots(output, &pivot_numbers(&[(2, 3)]), pivot_strings()),
        "the pivot installs"
    );
    store.recompute_changed();
    (store, output)
}

/// The strings of the pivot payload: the pivot, its tables, columns and measure.
fn pivot_strings() -> Vec<String> {
    ["pivot", "Sales", "Regions", "Manager", "m0", "Region"]
        .map(String::from)
        .to_vec()
}

/// The numbers of a model pivot over the sales whose fields are the
/// (table, column) string pairs `fields`, the first field down, the measure.
fn pivot_numbers(fields: &[(usize, usize)]) -> Vec<f64> {
    PivotPayload {
        model: Some(ModelSource { table: 1, fields }),
        rows: &[0],
        measures: &[4],
        ..PivotPayload::default()
    }
    .numbers()
}

fn output_grid(store: &CellStore, output: u32) -> Vec<Vec<Value>> {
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

/// A calculated column computes on the stored rows as on a workbook
/// table's, a measure reads it, and the export reads its values, one per
/// stored row.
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
    assert!(
        store.set_relationships(model.map(String::from).to_vec(), Vec::new()),
        "the model with the calculated column installs"
    );
    store.recompute_changed();
    assert_eq!(
        output_grid(&store, output).last().cloned(),
        Some(vec![Value::text("Grand Total"), Value::Number(40.0)])
    );
    let mut exported = store.pivot_query(output, 0, CALCULATED_COLUMN_QUERY, &[0, 0]);
    assert_eq!(exported.take_numbers(), [4.0, 6.0, 8.0, 10.0, 12.0]);
}

/// A filter on a model field lists the distinct values of its own table's
/// column, a stored one too, first seen first, up to the limit asked.
#[test]
fn a_model_field_lists_its_column_distinct_values() {
    let (mut store, output) = install("=SUM(Sales[Units])");
    // Fields: Regions[Manager], then Sales[Region].
    let numbers = pivot_numbers(&[(2, 3), (1, 5)]);
    assert!(
        store.set_pivots(output, &numbers, pivot_strings()),
        "the pivot with the stored field installs"
    );
    store.recompute_changed();
    let mut managers = store.pivot_query(output, 0, FIELD_ITEMS_QUERY, &[0, 10]);
    assert_eq!(managers.take_texts(), ["Ann", "Bo"]);
    let mut regions = store.pivot_query(output, 0, FIELD_ITEMS_QUERY, &[1, 10]);
    assert_eq!(regions.take_texts(), ["East", "West", "North"]);
    assert_eq!(regions.take_kinds().len(), 4, "the blank region lists too");
    let mut first = store.pivot_query(output, 0, FIELD_ITEMS_QUERY, &[1, 2]);
    assert_eq!(first.take_texts(), ["East", "West"]);
}

#[test]
fn a_replaced_stored_table_rebuilds_the_pivot() {
    let (mut store, output) = install("=SUM(Sales[Units])");
    store.add_stored_table(sales(vec![5; 5]));
    store.recompute_changed();
    assert_eq!(
        output_grid(&store, output).last().cloned(),
        Some(vec![Value::text("Grand Total"), Value::Number(15.0)])
    );
}
