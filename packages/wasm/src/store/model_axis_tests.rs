//! Which items a model pivot lists, checked against Excel's pivot table over
//! its own data model: each expected output is what Microsoft 365 Excel
//! 16.0.20625 on Windows showed for the same model, fields and measure,
//! read through COM from the pivot table's range. Sales relate to customers
//! and to days; `c9` and day 8 match no row, customer `c4` (West) and week
//! 3 have no sales.

use super::dax_measure_tests::{install_table, settled};
use super::pivot_tests::output_options;
use super::CellStore;
use crate::convert::{f64_from_usize, usize_from_u32};
use crate::types::Value;

/// One sale: customer, day and quantity.
struct Sale {
    customer: &'static str,
    day: f64,
    qty: f64,
}

const fn sale(customer: &'static str, day: f64, qty: f64) -> Sale {
    Sale { customer, day, qty }
}

const SALES: [Sale; 6] = [
    sale("c1", 1.0, 2.0),
    sale("c2", 2.0, 1.0),
    sale("c1", 4.0, 3.0),
    sale("c3", 4.0, 4.0),
    sale("c9", 1.0, 5.0),
    sale("c2", 8.0, 6.0),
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

/// The rows of the sales, customers and days sheets.
fn fill_tables(store: &mut CellStore, sales: usize, customers: usize, days: usize) {
    for (row, entry) in SALES.iter().enumerate() {
        store.set_string(sales, row + 1, 0, entry.customer, 0);
        store.set_number(sales, row + 1, 1, entry.day, 0);
        store.set_number(sales, row + 1, 2, entry.qty, 0);
    }
    for (row, (id, region)) in CUSTOMERS.iter().enumerate() {
        store.set_string(customers, row + 1, 0, id, 0);
        store.set_string(customers, row + 1, 1, region, 0);
    }
    for (row, (day, week)) in DAYS.iter().enumerate() {
        store.set_number(days, row + 1, 0, *day, 0);
        store.set_number(days, row + 1, 1, *week, 0);
    }
}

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
    fill_tables(&mut store, sales, customers, days);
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
        store.set_relationships(model.map(String::from).to_vec(), Vec::new()),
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
    let (rows, columns) = (usize_from_u32(status[3]), usize_from_u32(status[4]));
    (0..rows)
        .map(|row| {
            (0..columns)
                .map(|column| settled(store, output, row, column))
                .collect()
        })
        .collect()
}

fn text(label: &str) -> Value {
    Value::text(label)
}

const fn number(value: f64) -> Value {
    Value::Number(value)
}

/// Regions down and weeks across for a measure BLANK at seven units or
/// fewer: Excel keeps a row or column while one of its cells, totals
/// included, is not BLANK, so South, the blank region, week 2 and the blank
/// week leave, although sales reach them, and North and week 1 stay for
/// their totals. Method: the whole output against Excel's pivot table
/// range.
#[test]
fn items_whose_every_cell_is_blank_leave() {
    let (store, output) = install_model(
        "=IF(SUM(Sales[Qty]) > 7, SUM(Sales[Qty]))",
        &[REGION],
        &[WEEK],
    );
    let excel = vec![
        vec![text("Measure"), text("Column Labels"), Value::Blank],
        vec![text("Row Labels"), number(1.0), text("Grand Total")],
        vec![text("North"), Value::Blank, number(9.0)],
        vec![text("Grand Total"), number(8.0), number(21.0)],
    ];
    assert_eq!(output_grid(&store, output), excel);
}

/// A measure that is never BLANK lists every combination of two tables'
/// items, each table's blank item included, as Excel crosses fields of
/// unrelated tables. Method: the row labels against Excel's.
#[test]
fn fields_of_two_tables_cross_every_item() {
    let (store, output) = install_model("=1", &[REGION, WEEK], &[]);
    let labels: Vec<Value> = output_grid(&store, output)
        .into_iter()
        .map(|row| row[0].clone())
        .collect();
    assert_eq!(
        labels,
        crossed_labels(&["North", "South", "West", "(blank)"])
    );
}

/// The row labels of a pivot with regions, then weeks, down, for `regions`
/// crossed with every week and the blank week, as Excel lists them.
fn crossed_labels(regions: &[&str]) -> Vec<Value> {
    let weeks = [number(1.0), number(2.0), number(3.0), text("(blank)")];
    let mut labels = vec![text("Row Labels")];
    for region in regions {
        labels.push(text(region));
        labels.extend(weeks.iter().cloned());
    }
    labels.push(text("Grand Total"));
    labels
}

/// Edits keep the combinations right: when the one sale whose customer
/// matches no row (`c9`, the fifth) names `c1`, customers have no blank
/// row and the blank region leaves; a quantity edit keeps the items; the
/// blank region comes back with `c9`. Method: the row labels against the
/// crossing Excel lists for each model.
#[test]
fn edits_keep_the_crossed_items() {
    let (mut store, output) = install_model("=1", &[REGION, WEEK], &[]);
    let labels = |store: &CellStore| -> Vec<Value> {
        output_grid(store, output)
            .into_iter()
            .map(|row| row[0].clone())
            .collect()
    };
    store.set_string(0, 5, 0, "c1", 0);
    store.recompute_changed();
    assert_eq!(labels(&store), crossed_labels(&["North", "South", "West"]));

    store.set_number(0, 5, 2, 9.0, 0);
    store.recompute_changed();
    assert_eq!(labels(&store), crossed_labels(&["North", "South", "West"]));

    store.set_string(0, 5, 0, "c9", 0);
    store.recompute_changed();
    assert_eq!(
        labels(&store),
        crossed_labels(&["North", "South", "West", "(blank)"])
    );
}
