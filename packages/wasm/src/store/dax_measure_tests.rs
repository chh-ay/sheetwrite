//! DAX measures in a model pivot, checked against Excel's own data model:
//! each expected value is what Microsoft 365 Excel 16.0.20625 on Windows
//! returned for the same model and measure through COM (`Model` and a DAX
//! `SUMMARIZECOLUMNS` query over its connection), regions down with a grand
//! total.

use super::pivot_tests::output_options;
use super::*;
use crate::convert::{f64_from_usize, usize_from_u32};
use crate::eval::settled_cell_value;
use crate::store::relationships::CALCULATED_COLUMN;
use crate::types::Value;

/// One order of the fixture.
struct OrderRow {
    customer: &'static str,
    qty: f64,
    price: f64,
    note: Option<&'static str>,
}

const fn order(
    customer: &'static str,
    qty: f64,
    price: f64,
    note: Option<&'static str>,
) -> OrderRow {
    OrderRow {
        customer,
        qty,
        price,
        note,
    }
}

/// Orders: customer, quantity, price and a note. `c9` matches no customer.
const ORDERS: [OrderRow; 5] = [
    order("c1", 2.0, 10.0, Some("a")),
    order("c2", 1.0, 20.0, None),
    order("c1", 3.0, 5.0, Some("b")),
    order("c3", 4.0, 7.0, Some("c")),
    order("c9", 5.0, 1.0, None),
];

/// Customers: ID and region. `c4` has no orders.
const CUSTOMERS: [(&str, &str); 4] = [
    ("c1", "North"),
    ("c2", "South"),
    ("c3", "North"),
    ("c4", "West"),
];

/// The pivot's rows, as Excel's pivot table over its own model lists them:
/// the orders of unmatched customers under a blank region, North, South,
/// West, whose customer has no orders but where some measures are not
/// blank, and the grand total.
const ROW_LABELS: usize = 5;

/// A measure and Excel's value in each pivot row: a blank region, North,
/// South, West, then the grand total (`None` for BLANK).
pub(super) struct ExcelMeasure {
    name: &'static str,
    formula: &'static str,
    values: [Option<f64>; ROW_LABELS],
}

pub(super) const fn measure(
    name: &'static str,
    formula: &'static str,
    values: [Option<f64>; ROW_LABELS],
) -> ExcelMeasure {
    ExcelMeasure {
        name,
        formula,
        values,
    }
}

const NONE: Option<f64> = None;

/// Excel's values. `Units` comes first: the others refer to it.
const MEASURES: [ExcelMeasure; 21] = [
    measure(
        "Units",
        "=SUM(Orders[Qty])",
        [Some(5.0), Some(9.0), Some(1.0), NONE, Some(15.0)],
    ),
    measure(
        "Revenue",
        "=SUMX(Orders, Orders[Qty]*Orders[Price])",
        [Some(5.0), Some(63.0), Some(20.0), NONE, Some(88.0)],
    ),
    measure(
        "Share",
        "=DIVIDE([Units], CALCULATE([Units], ALL(Customers[Region])))",
        [
            Some(1.0 / 3.0),
            Some(0.6),
            Some(1.0 / 15.0),
            NONE,
            Some(1.0),
        ],
    ),
    measure(
        "Mean Price",
        "=AVERAGEX(Orders, Orders[Price])",
        [Some(1.0), Some(22.0 / 3.0), Some(20.0), NONE, Some(8.6)],
    ),
    measure(
        "Least",
        "=MINX(Orders, Orders[Qty])",
        [Some(5.0), Some(2.0), Some(1.0), NONE, Some(1.0)],
    ),
    measure(
        "Most",
        "=MAXX(Orders, Orders[Qty])",
        [Some(5.0), Some(4.0), Some(1.0), NONE, Some(5.0)],
    ),
    measure(
        "Notes",
        "=COUNTX(Orders, Orders[Note])",
        [NONE, Some(3.0), NONE, NONE, Some(3.0)],
    ),
    measure(
        "Big",
        "=CALCULATE([Units], FILTER(Orders, Orders[Qty] > 2))",
        [Some(5.0), Some(7.0), NONE, NONE, Some(12.0)],
    ),
    measure(
        "Customer Count",
        "=COUNTROWS(Customers)",
        [NONE, Some(2.0), Some(1.0), Some(1.0), Some(4.0)],
    ),
    measure(
        "Buyers",
        "=DISTINCTCOUNT(Orders[Customer])",
        [Some(1.0), Some(2.0), Some(1.0), NONE, Some(4.0)],
    ),
    measure(
        "Weighted",
        "=SUMX(Orders, Orders[Qty] * IF(RELATED(Customers[Region]) = \"North\", 2, 1))",
        [Some(5.0), Some(18.0), Some(1.0), NONE, Some(24.0)],
    ),
    measure(
        "All But Note",
        "=CALCULATE([Units], ALLEXCEPT(Orders, Orders[Note]))",
        [Some(15.0); ROW_LABELS],
    ),
    measure(
        "Regions",
        "=COUNTROWS(VALUES(Customers[Region]))",
        [Some(1.0), Some(1.0), Some(1.0), Some(1.0), Some(4.0)],
    ),
    measure(
        "Per Region",
        "=SUMX(VALUES(Customers[Region]), [Units])",
        [Some(5.0), Some(9.0), Some(1.0), NONE, Some(15.0)],
    ),
    measure(
        "Tiered",
        "=VAR q = [Units] RETURN IF(q > 4, q * 10, q)",
        [Some(50.0), Some(90.0), Some(1.0), NONE, Some(150.0)],
    ),
    measure(
        "Not North",
        "=CALCULATE([Units], Customers[Region] <> \"North\")",
        [Some(6.0); ROW_LABELS],
    ),
    measure(
        "North Or West",
        "=CALCULATE([Units], Customers[Region] IN {\"North\", \"West\"})",
        [Some(9.0); ROW_LABELS],
    ),
    measure(
        "Capped",
        "=MIN([Units], 3)",
        [Some(3.0), Some(3.0), Some(1.0), NONE, Some(3.0)],
    ),
    measure(
        "Counted",
        "=COUNT(Orders[Note]) + COUNTA(Orders[Customer]) * 100 + COUNTBLANK(Orders[Note]) * 10000",
        [
            Some(10100.0),
            Some(303.0),
            Some(10100.0),
            NONE,
            Some(20503.0),
        ],
    ),
    measure(
        "Spread",
        "=MAX(Orders[Qty]) - MIN(Orders[Qty]) + AVERAGE(Orders[Price])",
        [Some(1.0), Some(28.0 / 3.0), Some(20.0), NONE, Some(12.6)],
    ),
    measure(
        "Customers Buying",
        "=CALCULATE(COUNTROWS(Customers), Orders)",
        [NONE, Some(2.0), Some(1.0), NONE, Some(3.0)],
    ),
];

/// The orders and customers model on sheets 0 and 1, and the measures'
/// pivot on `output`.
pub(super) struct Fixture {
    pub(super) store: CellStore,
    output: usize,
}

impl Fixture {
    /// The orders and customers model, with each calculated column of
    /// `calculated` (`[table, name, formula]`) and the pivot of `measures`.
    pub(super) fn new(measures: &[ExcelMeasure], calculated: &[[&str; 3]]) -> Self {
        let mut store = CellStore::new();
        let orders = store.add_sheet(4, ORDERS.len() + 1);
        let customers = store.add_sheet(2, CUSTOMERS.len() + 1);
        let output = store.add_sheet(measures.len() + 2, 12);
        install_table(
            &mut store,
            orders,
            "orders",
            &["Customer", "Qty", "Price", "Note"],
            ORDERS.len(),
        );
        install_table(
            &mut store,
            customers,
            "customers",
            &["ID", "Region"],
            CUSTOMERS.len(),
        );
        for (row, entry) in ORDERS.iter().enumerate() {
            store.set_string(orders, row + 1, 0, entry.customer, 0);
            store.set_number(orders, row + 1, 1, entry.qty, 0);
            store.set_number(orders, row + 1, 2, entry.price, 0);
            if let Some(text) = entry.note {
                store.set_string(orders, row + 1, 3, text, 0);
            }
        }
        for (row, (id, region)) in CUSTOMERS.iter().enumerate() {
            store.set_string(customers, row + 1, 0, id, 0);
            store.set_string(customers, row + 1, 1, region, 0);
        }
        let mut model: Vec<String> = ["r1", "orders", "Customer", "customers", "ID"]
            .map(String::from)
            .to_vec();
        for (index, entry) in measures.iter().enumerate() {
            model.extend([
                format!("m{index}"),
                "orders".into(),
                entry.formula.into(),
                String::new(),
                entry.name.into(),
            ]);
        }
        for (index, [table, name, formula]) in calculated.iter().enumerate() {
            model.extend([
                format!("c{index}"),
                (*table).into(),
                (*formula).into(),
                CALCULATED_COLUMN.into(),
                (*name).into(),
            ]);
        }
        assert!(
            store.set_relationships(model, Vec::new()),
            "the model installs"
        );
        install_pivot(
            &mut store,
            output,
            ["orders", "customers", "Region"],
            measures.len(),
        );
        Self { store, output }
    }

    /// The value cells of each measure, by row label.
    pub(super) fn rows(&self, measures: usize) -> Vec<PivotRow> {
        let status = self.store.pivot_status(self.output);
        assert_eq!(status[0], 0, "the pivot shows output");
        let (rows, header_rows) = (usize_from_u32(status[3]), usize_from_u32(status[5]));
        (header_rows..rows)
            .map(|row| PivotRow {
                label: settled(&self.store, self.output, row, 0),
                values: (1..=measures)
                    .map(|column| settled(&self.store, self.output, row, column))
                    .collect(),
            })
            .collect()
    }
}

/// One row of the pivot: its label and a value per measure.
pub(super) struct PivotRow {
    pub(super) label: Value,
    pub(super) values: Vec<Value>,
}

/// A model pivot over `field`'s base table on `output`: `field`'s column
/// (`[base, table, column]`) down, one value per measure `m0`, `m1`, …,
/// and both grand totals.
pub(super) fn install_pivot(
    store: &mut CellStore,
    output: usize,
    field: [&str; 3],
    measures: usize,
) {
    let mut strings: Vec<String> = ["pivot", field[0], field[1], field[2]]
        .map(String::from)
        .to_vec();
    let first_measure = strings.len();
    strings.extend((0..measures).map(|index| format!("m{index}")));
    // Model source over the base table with one field; that field down.
    let mut numbers = vec![0.0, 3.0, 1.0, 1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    numbers.push(f64_from_usize(measures));
    for index in 0..measures {
        numbers.extend([f64_from_usize(first_measure + index), 7.0, -1.0]);
    }
    // No filters or sorts, both totals, no label or value filters, groups,
    // calculated fields, Show Values As, value sorts or date filters, and
    // the layout.
    let totals = 0b11;
    numbers.extend([0.0, 0.0, f64::from(totals)]);
    numbers.extend([0.0; 7]);
    numbers.extend(output_options(1, 0, totals));
    assert!(
        store.set_pivots(output, &numbers, strings),
        "the pivot installs"
    );
    store.recompute_changed();
}

/// A table named `id` over `rows` data rows below a header of `columns` at
/// the top left of `sheet`.
pub(super) fn install_table(
    store: &mut CellStore,
    sheet: usize,
    id: &str,
    columns: &[&str],
    rows: usize,
) {
    let names: Vec<String> = columns.iter().map(|name| (*name).to_owned()).collect();
    assert!(
        store.set_table(
            id,
            id,
            sheet,
            0,
            0,
            rows,
            columns.len() - 1,
            true,
            false,
            names.clone(),
            names
        ),
        "the table installs"
    );
    for (column, name) in columns.iter().enumerate() {
        store.set_string(sheet, 0, column, name, 0);
    }
}

/// The settled value of a cell.
pub(super) fn settled(store: &CellStore, sheet: usize, row: usize, column: usize) -> Value {
    settled_cell_value(
        &store.sheets[sheet],
        &store.strings,
        row,
        column,
        &store.formula_slots,
    )
}

#[test]
fn measures_match_excel_data_model() {
    assert_excel_values(&MEASURES, &[]);
}

/// Checks each measure of `measures` in the orders and customers pivot,
/// with the calculated columns of `calculated`, against Excel's values.
pub(super) fn assert_excel_values(measures: &[ExcelMeasure], calculated: &[[&str; 3]]) {
    let fixture = Fixture::new(measures, calculated);
    let rows = fixture.rows(measures.len());
    assert_eq!(
        rows.len(),
        ROW_LABELS,
        "a blank region, North, South, West and the grand total"
    );
    for (index, entry) in measures.iter().enumerate() {
        for PivotRow { label, values } in &rows {
            let expected = entry.values[row_of(label)].map_or(Value::Blank, Value::Number);
            let actual = &values[index];
            let close = match (actual, &expected) {
                (Value::Number(got), Value::Number(wanted)) => (got - wanted).abs() < 1e-9,
                _ => *actual == expected,
            };
            assert!(
                close,
                "{} at {label:?}: {actual:?}, Excel {expected:?}",
                entry.name
            );
        }
    }
}

/// Excel's pivot table over its model lists every item of a row field whose
/// measures are not all BLANK: items of the field's table that no order
/// reaches, such as West, and the blank region of unmatched keys; an item
/// whose every measure is BLANK is left out. Method: one-measure pivots of
/// the fixture, their row labels against those Excel 16.0.20625 listed for
/// the same model and measure through COM.
#[test]
fn pivot_rows_are_the_items_whose_measure_is_not_blank() {
    let units = ["North", "South", "(blank)", "Grand Total"];
    let notes = ["North", "Grand Total"];
    let customers = ["North", "South", "West", "Grand Total"];
    for (measure, labels) in [(0, &units[..]), (6, &notes[..]), (8, &customers[..])] {
        let fixture = Fixture::new(std::slice::from_ref(&MEASURES[measure]), &[]);
        let shown: Vec<Value> = fixture.rows(1).into_iter().map(|row| row.label).collect();
        let expected: Vec<Value> = labels.iter().map(|label| Value::text(*label)).collect();
        assert_eq!(shown, expected, "{}", MEASURES[measure].name);
    }
}

/// The index of a pivot row label in [`ExcelMeasure::values`].
fn row_of(label: &Value) -> usize {
    match label {
        Value::Text(text) if &**text == "North" => 1,
        Value::Text(text) if &**text == "South" => 2,
        Value::Text(text) if &**text == "West" => 3,
        Value::Text(text) if &**text == "Grand Total" => 4,
        Value::Text(_) | Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
    }
}
