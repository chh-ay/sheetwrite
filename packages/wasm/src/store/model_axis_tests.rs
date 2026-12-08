//! Which items a model pivot lists, checked against Excel's PivotTable over
//! its own data model: each expected output is what Microsoft 365 Excel
//! 16.0.20625 on Windows showed for the same model, fields and measure,
//! read through COM from the PivotTable's range. Sales relate to customers
//! and to days; `c9` and day 8 match no row, customer `c4` (West) and week
//! 3 have no sales.

use super::dax_measure_tests::{install_table, settled};
use super::pivot_tests::output_options;
use super::CellStore;
use crate::convert::{f64_from_usize, usize_from_u32};
use crate::types::Value;

/// Sales: customer, day and quantity.
const SALES: [(&str, f64, f64); 6] = [
    ("c1", 1.0, 2.0),
    ("c2", 2.0, 1.0),
    ("c1", 4.0, 3.0),
    ("c3", 4.0, 4.0),
    ("c9", 1.0, 5.0),
    ("c2", 8.0, 6.0),
];
const CUSTOMERS: [(&str, &str); 4] = [
    ("c1", "North"),
    ("c2", "South"),
    ("c3", "North"),
    ("c4", "West"),
];
/// Days: day and week.
const DAYS: [(f64, f64); 4] = [(1.0, 1.0), (2.0, 1.0), (4.0, 2.0), (5.0, 3.0)];

/// The model fields of every pivot here: customers' region, days' week.
const REGION: usize = 0;
const WEEK: usize = 1;

/// Sales, customers and days on three sheets, related, with one measure
/// and a model pivot over sales on a fourth sheet: `rows` and `columns`
/// are model fields, both grand totals shown.
fn install_model(formula: &str, rows: &[usize], columns: &[usize]) -> (CellStore, usize) {
    let mut store = CellStore::new();
    let sales = store.add_sheet(3, SALES.len() + 1);
    let customers = store.add_sheet(2, CUSTOMERS.len() + 1);
    let days = store.add_sheet(2, DAYS.len() + 1);
    let output = store.add_sheet(8, 40);
    install_table(
        &mut store,
        sales,
        "Sales",
        &["Customer", "Day", "Qty"],
        SALES.len(),
    );
    install_table(
        &mut store,
        customers,
        "Customers",
        &["ID", "Region"],
        CUSTOMERS.len(),
    );
    install_table(&mut store, days, "Days", &["Day", "Week"], DAYS.len());
    for (row, (customer, day, qty)) in SALES.iter().enumerate() {
        store.set_string(sales, row + 1, 0, customer, 0);
        store.set_number(sales, row + 1, 1, *day, 0);
        store.set_number(sales, row + 1, 2, *qty, 0);
    }
    for (row, (id, region)) in CUSTOMERS.iter().enumerate() {
        store.set_string(customers, row + 1, 0, id, 0);
        store.set_string(customers, row + 1, 1, region, 0);
    }
    for (row, (day, week)) in DAYS.iter().enumerate() {
        store.set_number(days, row + 1, 0, *day, 0);
        store.set_number(days, row + 1, 1, *week, 0);
    }
    let model = [
        "r1",
        "Sales",
        "Customer",
        "Customers",
        "ID",
        "r2",
        "Sales",
        "Day",
        "Days",
        "Day",
        "m0",
        "Sales",
        formula,
        "",
        "Measure",
    ];
    assert!(
        store.set_relationships(model.map(String::from).to_vec()),
        "the model installs"
    );
    let strings = [
        "pivot",
        "Sales",
        "Customers",
        "Region",
        "Days",
        "Week",
        "m0",
    ]
    .map(String::from)
    .to_vec();
    // Model source over sales with two fields, then the axes.
    let mut numbers = vec![0.0, 3.0, 1.0, 2.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0];
    for axis in [rows, columns] {
        numbers.push(f64_from_usize(axis.len()));
        numbers.extend(axis.iter().map(|&field| f64_from_usize(field)));
    }
    numbers.extend([1.0, 6.0, 7.0, -1.0]);
    // No filters or sorts, both totals, no label or value filters, groups,
    // calculated fields, Show Values As, value sorts or date filters.
    let totals = 0b11;
    numbers.extend([0.0, 0.0, f64::from(totals)]);
    numbers.extend([0.0; 7]);
    numbers.extend(output_options(rows.len(), columns.len(), totals));
    assert!(
        store.set_pivots(output, &numbers, strings),
        "the pivot installs"
    );
    store.recompute_changed();
    (store, output)
}

/// The pivot's output: every cell of its range, row by row.
fn output_grid(store: &CellStore, output: usize) -> Vec<Vec<Value>> {
    let status = store.pivot_status(output);
    assert_eq!(status[0], 0, "the pivot shows output");
    let (rows, cols) = (usize_from_u32(status[3]), usize_from_u32(status[4]));
    (0..rows)
        .map(|row| {
            (0..cols)
                .map(|col| settled(store, output, row, col))
                .collect()
        })
        .collect()
}

fn text(label: &str) -> Value {
    Value::text(label)
}

fn number(value: f64) -> Value {
    Value::Number(value)
}

/// Regions down and weeks across, as Excel lists them for the units sold:
/// the blank week of day 8 and the blank region of `c9` show, West and
/// week 3, which sold nothing, do not. Method: the whole output against
/// Excel's PivotTable range.
#[test]
fn regions_by_week_list_the_items_excel_lists() {
    let (store, output) = install_model("=SUM(Sales[Qty])", &[REGION], &[WEEK]);
    let blank = Value::Blank;
    let excel = vec![
        vec![
            text("Measure"),
            text("Column Labels"),
            blank.clone(),
            blank.clone(),
            blank.clone(),
        ],
        vec![
            text("Row Labels"),
            number(1.0),
            number(2.0),
            text("(blank)"),
            text("Grand Total"),
        ],
        vec![
            text("North"),
            number(2.0),
            number(7.0),
            blank.clone(),
            number(9.0),
        ],
        vec![
            text("South"),
            number(1.0),
            blank.clone(),
            number(6.0),
            number(7.0),
        ],
        vec![
            text("(blank)"),
            number(5.0),
            blank.clone(),
            blank,
            number(5.0),
        ],
        vec![
            text("Grand Total"),
            number(8.0),
            number(7.0),
            number(6.0),
            number(21.0),
        ],
    ];
    assert_eq!(output_grid(&store, output), excel);
}

/// A measure that is never BLANK lists every combination of two tables'
/// items, each table's blank item included, as Excel crosses fields of
/// unrelated tables. Method: the row labels against Excel's.
#[test]
fn fields_of_two_tables_cross_every_item() {
    let (store, output) = install_model("=1", &[REGION, WEEK], &[]);
    let weeks = [number(1.0), number(2.0), number(3.0), text("(blank)")];
    let mut excel = vec![text("Row Labels")];
    for region in ["North", "South", "West", "(blank)"] {
        excel.push(text(region));
        excel.extend(weeks.iter().cloned());
    }
    excel.push(text("Grand Total"));
    let labels: Vec<Value> = output_grid(&store, output)
        .into_iter()
        .map(|row| row[0].clone())
        .collect();
    assert_eq!(labels, excel);
}
