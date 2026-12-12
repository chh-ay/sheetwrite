//! Stored tables: read-only tables whose rows only Excel's data model
//! holds, as columns read them, and model pivots and measures over one
//! related to a workbook table.

use super::dax_measure_tests::{install_table, settled};
use super::pivot_tests::output_options;
use super::CellStore;
use crate::convert::usize_from_u32;
use crate::types::Value;

/// `pivotQuery`'s question for a calculated column's values.
const CALCULATED_COLUMN_QUERY: u32 = 3;
/// `pivotQuery`'s question for a model field's distinct values.
const FIELD_ITEMS_QUERY: u32 = 4;
/// `kind` of a number column and of a true/false column.
const NUMBER: u8 = 0;
const BOOLEAN: u8 = 1;

/// Each kind of column reads Excel's data identifiers as its values: text
/// by identifier, Excel's value encoding `(id + base) / magnitude`, and
/// true/false stored as 0 and 1; identifier 2 is blank.
#[test]
fn a_stored_column_reads_excel_identifiers_as_its_values() {
    let mut store = CellStore::new();
    let columns = vec!["a".into(), "b".into(), "c".into()];
    assert!(
        store.set_stored_table("t".into(), "T".into(), 4, columns),
        "the table installs"
    );
    let texts =
        store.set_stored_text_column("t", 0, vec![3, 2, 4, 3], "EastWest".into(), vec![4, 8]);
    assert!(texts, "the text column installs");
    let encoded =
        store.set_stored_arithmetic_column("t", 1, NUMBER, vec![4, 2, 137, 3], -2.0, 100.0);
    assert!(encoded, "the value-encoded column installs");
    let flags = store.set_stored_number_column("t", 2, BOOLEAN, vec![3, 4, 2, 4], vec![0.0, 1.0]);
    assert!(flags, "the true/false column installs");
    let Some((_, table)) = store.stored_table("t") else {
        panic!("the table is stored");
    };
    let read = |column: usize| -> Vec<Value> {
        (0..4).map(|row| table.columns[column].value(row)).collect()
    };
    assert_eq!(
        read(0),
        vec![
            Value::text("East"),
            Value::Blank,
            Value::text("West"),
            Value::text("East")
        ]
    );
    assert_eq!(
        read(1),
        vec![
            Value::Number(0.02),
            Value::Blank,
            Value::Number(1.35),
            Value::Number(0.01)
        ]
    );
    assert_eq!(
        read(2),
        vec![
            Value::Bool(false),
            Value::Bool(true),
            Value::Blank,
            Value::Bool(true)
        ]
    );
}

/// A column whose identifiers or texts do not fit its table is refused and
/// leaves the column as it was.
#[test]
fn identifiers_that_do_not_fit_change_nothing() {
    let mut store = CellStore::new();
    assert!(
        store.set_stored_table("t".into(), "T".into(), 2, vec!["a".into()]),
        "the table installs"
    );
    let refused = [
        (
            "t",
            0,
            vec![3, 5],
            vec![1, 2],
            "an identifier past the texts",
        ),
        ("t", 0, vec![3], vec![1, 2], "fewer identifiers than rows"),
        ("t", 0, vec![3, 3], vec![1, 3], "a text past the end"),
        ("u", 0, vec![3, 3], vec![1, 2], "an unknown table"),
        ("t", 1, vec![3, 3], vec![1, 2], "an unknown column"),
    ];
    for (table, column, ids, ends, case) in refused {
        assert!(
            !store.set_stored_text_column(table, column, ids, "ab".into(), ends),
            "{case} is refused"
        );
    }
    let Some((_, table)) = store.stored_table("t") else {
        panic!("the table is stored");
    };
    assert_eq!(table.columns[0].value(0), Value::Blank);
}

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
    let columns = vec!["Region".into(), "Units".into()];
    assert!(
        store.set_stored_table("Sales".into(), "Sales".into(), 5, columns),
        "the sales install"
    );
    let regions_column = store.set_stored_text_column(
        "Sales",
        0,
        vec![3, 4, 3, 5, 2],
        "EastWestNorth".into(),
        vec![4, 8, 13],
    );
    assert!(regions_column, "the region column installs");
    let units =
        store.set_stored_arithmetic_column("Sales", 1, NUMBER, vec![4, 5, 6, 7, 8], -2.0, 1.0);
    assert!(units, "the units column installs");
    let model = [
        "r1", "Sales", "Region", "Regions", "Region", "m0", "Sales", formula, "", "Measure",
    ];
    assert!(
        store.set_relationships(model.map(String::from).to_vec(), Vec::new()),
        "the model installs"
    );
    // Model source over the sales with one field, managers down, the measure.
    assert!(
        store.set_pivots(output, &pivot_numbers(&[2.0, 3.0]), pivot_strings()),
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
fn pivot_numbers(fields: &[f64]) -> Vec<f64> {
    let mut numbers = vec![0.0, 3.0, 1.0, (fields.len() / 2) as f64];
    numbers.extend(fields);
    numbers.extend([0.0, 0.0, 1.0, 0.0, 0.0]);
    numbers.extend([1.0, 4.0, 7.0, -1.0]);
    let totals = 0b11;
    numbers.extend([0.0, 0.0, f64::from(totals)]);
    numbers.extend([0.0; 7]);
    numbers.extend(output_options(1, 0, totals));
    numbers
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
    let numbers = pivot_numbers(&[2.0, 3.0, 1.0, 5.0]);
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

/// Replacing a stored column rebuilds the pivots that read it.
#[test]
fn a_replaced_stored_column_rebuilds_the_pivot() {
    let (mut store, output) = install("=SUM(Sales[Units])");
    let replaced = store.set_stored_arithmetic_column("Sales", 1, NUMBER, vec![3; 5], 0.0, 1.0);
    assert!(replaced, "the new units install");
    store.recompute_changed();
    assert_eq!(
        output_grid(&store, output).last().cloned(),
        Some(vec![Value::text("Grand Total"), Value::Number(15.0)])
    );
}
