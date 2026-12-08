//! Measures over related tables and measure references in model pivots.
//! The expected values are computed here from the fixture data: a customer
//! row is visible in a cell when its region matches the cell's region label
//! and passes the region filter; the month axis and the month filter are on
//! the many side, so they put no condition on customers.

use super::pivot_tests::output_options;
use super::*;
use crate::convert::f64_from_usize;
use crate::eval::settled_cell_value;
use crate::types::Value;

const ORDERS: usize = 60;
const MONTHS: f64 = 4.0;
const KEPT_REGIONS: [&str; 2] = ["North", "South"];
const KEPT_MONTHS: [f64; 3] = [1.0, 2.0, 3.0];

const MODEL_SOURCE: f64 = 3.0;
const MEASURE_VALUE: f64 = 7.0;
const FILTER_NUMBER: f64 = 1.0;
const FILTER_TEXT: f64 = 2.0;
const NO_NAME: f64 = -1.0;
const ROW_TOTALS: u32 = 1;
const COLUMN_TOTALS: u32 = 1 << 1;

/// Measures as `(id, name, formula)`, in pivot value order.
#[expect(
    clippy::type_complexity,
    reason = "a literal table of three texts per measure"
)]
const MEASURES: [(&str, &str, &str); 12] = [
    ("credit", "Credit", "=SUM(customers[credit])"),
    ("count", "Customers", "=COUNTA(customers[id])"),
    ("share", "Share", "=SUM(orders[amount])/[Credit]"),
    ("loop-a", "Loop A", "=[Loop B]+1"),
    ("loop-b", "Loop B", "=[loop a]+1"),
    ("unknown", "Unknown", "=[Nothing]"),
    (
        "north",
        "North Amount",
        "=CALCULATE(SUM(orders[amount]), customers[region]=\"North\")",
    ),
    (
        "region-share",
        "Region Share",
        "=SUM(orders[amount])/CALCULATE(SUM(orders[amount]), ALL(customers[region]))",
    ),
    (
        "late-credit",
        "Late Credit",
        "=calculate([Credit], orders[month]>=3)",
    ),
    (
        "big",
        "Big Orders",
        "=CALCULATE(COUNTA(orders[amount]), 10<orders[amount], ALL(orders[month]))",
    ),
    (
        "nested",
        "Nested",
        "=CALCULATE(CALCULATE(SUM(orders[amount])))",
    ),
    (
        "column-filter",
        "Column Filter",
        "=CALCULATE(SUM(orders[amount]), orders[amount]>orders[month])",
    ),
];
const CREDIT: usize = 0;
const COUNT: usize = 1;
const SHARE: usize = 2;
const LOOP: usize = 3;
const UNKNOWN: usize = 5;
const NORTH: usize = 6;
const REGION_SHARE: usize = 7;
const LATE_CREDIT: usize = 8;
const BIG: usize = 9;
const NESTED: usize = 10;
const COLUMN_FILTER: usize = 11;
/// Orders above this amount count as big.
const BIG_AMOUNT: f64 = 10.0;
/// Pivot values: every measure except `Loop B`.
const VALUES: [usize; 11] = [0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 11];

struct Customer {
    id: String,
    region: &'static str,
    credit: f64,
}

impl Customer {
    /// Customers `C0`..`C9` with growing credit; two have no region.
    fn generated() -> Vec<Self> {
        let regions = [
            "North", "South", "East", "North", "", "South", "East", "North", "South", "",
        ];
        regions
            .iter()
            .enumerate()
            .map(|(index, region)| Self {
                id: format!("C{index}"),
                region,
                credit: f64_from_usize(index * 10 + 5),
            })
            .collect()
    }
}

struct Order {
    customer: String,
    month: f64,
    amount: f64,
}

impl Order {
    /// [`ORDERS`] orders over customer keys c0..c11, cycling through the
    /// months: C10 and C11 match no customer; every seventh key is blank.
    fn generated() -> Vec<Self> {
        (0..ORDERS)
            .map(|row| Self {
                customer: if row % 7 == 0 {
                    String::new()
                } else {
                    format!("c{}", row * 5 % 12)
                },
                month: f64_from_usize(row % MONTHS as usize + 1),
                amount: f64_from_usize(row * 3 % 17 + 1),
            })
            .collect()
    }
}

/// Installs the `orders` table over [`ORDERS`] rows and the `customers`
/// table over `customer_rows` rows, and writes their header rows.
fn install_tables(
    store: &mut CellStore,
    orders_sheet: usize,
    customers_sheet: usize,
    customer_rows: usize,
) {
    for (table, sheet, rows, ids) in [
        (
            "orders",
            orders_sheet,
            ORDERS,
            ["customer", "month", "amount"],
        ),
        (
            "customers",
            customers_sheet,
            customer_rows,
            ["id", "region", "credit"],
        ),
    ] {
        let names: Vec<String> = ids.map(String::from).to_vec();
        assert!(
            store.set_table(
                table,
                table,
                sheet,
                0,
                0,
                rows,
                2,
                true,
                false,
                names.clone(),
                names
            ),
            "the table installs"
        );
        for (col, id) in ids.iter().enumerate() {
            store.set_string(sheet, 0, col, id, 0);
        }
    }
}

struct Fixture {
    store: CellStore,
    customers_sheet: usize,
    output: usize,
    /// Months down and regions across, instead of regions down.
    transposed: bool,
    customers: Vec<Customer>,
    orders: Vec<Order>,
}

impl Fixture {
    fn new() -> Self {
        let mut store = CellStore::new();
        let orders_sheet = store.add_sheet(3, ORDERS + 1);
        let customers_sheet = store.add_sheet(3, 11);
        let output = store.add_sheet(64, 40);
        let customers = Customer::generated();
        let orders = Order::generated();
        install_tables(&mut store, orders_sheet, customers_sheet, customers.len());
        for (row, order) in orders.iter().enumerate() {
            if !order.customer.is_empty() {
                store.set_string(orders_sheet, row + 1, 0, &order.customer, 0);
            }
            store.set_number(orders_sheet, row + 1, 1, order.month, 0);
            store.set_number(orders_sheet, row + 1, 2, order.amount, 0);
        }
        let mut fixture = Self {
            store,
            customers_sheet,
            output,
            transposed: false,
            customers,
            orders,
        };
        for row in 0..fixture.customers.len() {
            fixture.write_customer(row);
        }
        fixture.define_model();
        fixture.install();
        fixture
    }

    /// Relates orders to customers and defines [`MEASURES`] on customers.
    fn define_model(&mut self) {
        let mut model = vec!["r1", "orders", "customer", "customers", "id"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        for (id, name, formula) in MEASURES {
            model.extend([id, "customers", formula, "", name].map(String::from));
        }
        assert!(
            self.store.set_relationships(model),
            "the relationships install"
        );
    }

    fn write_customer(&mut self, row: usize) {
        let customer = &self.customers[row];
        let sheet = self.customers_sheet;
        self.store.set_string(sheet, row + 1, 0, &customer.id, 0);
        if customer.region.is_empty() {
            self.store.clear_cell(sheet, row + 1, 1, 0);
        } else {
            self.store.set_string(sheet, row + 1, 1, customer.region, 0);
        }
        self.store.set_number(sheet, row + 1, 2, customer.credit, 0);
    }

    /// Regions down and months across (or transposed), with a region and a
    /// month filter.
    fn install(&mut self) {
        let mut strings: Vec<String> = ["pivot", "orders", "customers", "region", "month"]
            .map(String::from)
            .to_vec();
        let measure_strings = strings.len();
        strings.extend(VALUES.map(|index| MEASURES[index].0.to_owned()));
        strings.extend(KEPT_REGIONS.map(String::from));
        let region_strings = measure_strings + VALUES.len();

        // Fields: 0 customers.region, 1 orders.month.
        let mut numbers = vec![0.0, MODEL_SOURCE, 1.0, 2.0, 2.0, 3.0, 1.0, 4.0];
        let (down, across) = if self.transposed {
            (1.0, 0.0)
        } else {
            (0.0, 1.0)
        };
        numbers.extend([0.0, 0.0, 1.0, down, 1.0, across]);
        numbers.push(f64_from_usize(VALUES.len()));
        for index in 0..VALUES.len() {
            numbers.extend([
                f64_from_usize(measure_strings + index),
                MEASURE_VALUE,
                NO_NAME,
            ]);
        }
        numbers.extend([2.0, 0.0, f64_from_usize(KEPT_REGIONS.len())]);
        for index in 0..KEPT_REGIONS.len() {
            numbers.extend([FILTER_TEXT, f64_from_usize(region_strings + index)]);
        }
        numbers.extend([1.0, f64_from_usize(KEPT_MONTHS.len())]);
        for month in KEPT_MONTHS {
            numbers.extend([FILTER_NUMBER, month]);
        }
        // No sort, the flags, no label or value filters, groups, calculated
        // fields, Show Values As, value sorts or date filters, and the layout.
        numbers.extend([0.0, f64::from(ROW_TOTALS | COLUMN_TOTALS)]);
        numbers.extend([0.0; 7]);
        numbers.extend(output_options(1, 1, ROW_TOTALS | COLUMN_TOTALS));

        assert!(
            self.store.set_pivots(self.output, &numbers, strings),
            "the pivots install"
        );
        self.store.recompute_changed();
    }

    fn region_of(&self, key: &str) -> &'static str {
        self.customers
            .iter()
            .find(|customer| customer.id.eq_ignore_ascii_case(key))
            .map_or("", |customer| customer.region)
    }

    /// The amounts of the orders `keep` keeps, in order.
    fn amounts(&self, keep: impl Fn(&Order) -> bool) -> Vec<f64> {
        self.orders
            .iter()
            .filter(|order| keep(order))
            .map(|order| order.amount)
            .collect()
    }

    fn expected(&self, measure: usize, region: &Value, month: &Value) -> Value {
        let total = Value::text("Grand Total");
        let in_region = |candidate: &str| {
            KEPT_REGIONS.contains(&candidate)
                && (*region == total || Value::text(candidate) == *region)
        };
        let visible: Vec<&Customer> = self
            .customers
            .iter()
            .filter(|customer| in_region(customer.region))
            .collect();
        let credit: f64 = visible.iter().map(|customer| customer.credit).sum();
        let in_month = |order: &Order| *month == total || Value::Number(order.month) == *month;
        let in_cell = |order: &Order| {
            KEPT_MONTHS.contains(&order.month)
                && in_month(order)
                && in_region(self.region_of(&order.customer))
        };
        match measure {
            CREDIT | LATE_CREDIT => Value::Number(credit),
            COUNT => Value::Number(f64_from_usize(visible.len())),
            SHARE => {
                let cell_amounts = self.amounts(in_cell);
                if cell_amounts.is_empty() {
                    Value::Blank
                } else {
                    Value::Number(cell_amounts.iter().sum::<f64>() / credit)
                }
            }
            // The region comparison replaces the region label and filter.
            NORTH => {
                let north = self.amounts(|order| {
                    KEPT_MONTHS.contains(&order.month)
                        && in_month(order)
                        && self.region_of(&order.customer) == "North"
                });
                // A sum of no rows is BLANK in DAX.
                if north.is_empty() {
                    Value::Blank
                } else {
                    Value::Number(north.iter().sum())
                }
            }
            // ALL removes the region label and filter, so every order of
            // the cell's months counts, also those without a customer.
            REGION_SHARE => {
                let cell = self.amounts(in_cell);
                let months =
                    self.amounts(|order| KEPT_MONTHS.contains(&order.month) && in_month(order));
                if cell.is_empty() {
                    Value::Blank
                } else {
                    Value::Number(cell.iter().sum::<f64>() / months.iter().sum::<f64>())
                }
            }
            // ALL removes the month label and filter.
            BIG => {
                let big = self.amounts(|order| {
                    order.amount > BIG_AMOUNT && in_region(self.region_of(&order.customer))
                });
                if big.is_empty() {
                    Value::Blank
                } else {
                    Value::Number(f64_from_usize(big.len()))
                }
            }
            // DAX nests CALCULATE: the inner one sees the cell's context.
            NESTED => {
                let cell_amounts = self.amounts(in_cell);
                if cell_amounts.is_empty() {
                    Value::Blank
                } else {
                    Value::Number(cell_amounts.iter().sum())
                }
            }
            // A cycle, and a boolean filter over two columns, which Excel's
            // data model refuses.
            LOOP | COLUMN_FILTER => Value::Error(FormulaError::Value),
            UNKNOWN => Value::Error(FormulaError::Ref),
            _ => unreachable!("no other measure is a pivot value"),
        }
    }

    fn assert_matches(&self) {
        let status = self.store.pivot_status(self.output);
        assert_eq!(status[0], 0, "the pivot shows output");
        let (rows, cols) = (usize_from_u32(status[3]), usize_from_u32(status[4]));
        let (header_rows, page_rows) = (usize_from_u32(status[5]), usize_from_u32(status[7]));
        let mut checked = 0;
        // The report filter rows, "Column Labels", the column labels, then
        // the value captions. Each value's grand total column is headed
        // "Total <caption>".
        for row in header_rows..rows {
            let row_label = settled(&self.store, self.output, row, 0);
            for col in 1..cols {
                let slot = (col - 1) % VALUES.len();
                let label = settled(&self.store, self.output, page_rows + 1, col - slot);
                let grand = matches!(&label, Value::Text(text) if text.starts_with("Total "));
                let col_label = if grand {
                    Value::text("Grand Total")
                } else {
                    label
                };
                let (region, month) = if self.transposed {
                    (&col_label, &row_label)
                } else {
                    (&row_label, &col_label)
                };
                let actual = settled(&self.store, self.output, row, col);
                let expected = self.expected(VALUES[slot], region, month);
                match (&actual, &expected) {
                    (Value::Number(actual_number), Value::Number(expected_number)) => {
                        assert!(
                            (actual_number - expected_number).abs() < 1e-9,
                            "{region:?} {month:?} slot {slot}: {actual_number} vs {expected_number}"
                        );
                    }
                    _ => assert_eq!(actual, expected, "{region:?} {month:?} slot {slot}"),
                }
                checked += 1;
            }
        }
        assert!(checked >= VALUES.len() * 6, "the pivot has measure cells");
    }
}

fn settled(store: &CellStore, sheet: usize, row: usize, col: usize) -> Value {
    settled_cell_value(
        &store.sheets[sheet],
        &store.strings,
        row,
        col,
        &store.formula_slots,
    )
}

#[test]
fn related_table_measures_recalculate_after_edits_to_that_table() {
    let mut fixture = Fixture::new();
    fixture.customers[0].credit = 1_000.0;
    fixture.customers[3].region = "South";
    fixture.write_customer(0);
    fixture.write_customer(3);
    fixture.store.recompute_changed();
    fixture.assert_matches();
}

/// GETPIVOTDATA reads a measure's value cell by the measure name, as for
/// any value field (Microsoft's GETPIVOTDATA page).
#[test]
fn getpivotdata_reads_measure_cells() {
    let mut fixture = Fixture::new();
    let report = fixture.store.add_sheet(2, 2);
    fixture
        .store
        .set_sheet_name(fixture.output, "output", "Output");
    let north = Value::text("North");
    let cases = [
        (
            "=GETPIVOTDATA(\"Credit\",Output!A1,\"region\",\"North\")",
            CREDIT,
        ),
        ("=GETPIVOTDATA(\"customers\",Output!A1)", COUNT),
    ];

    for (formula, measure) in cases {
        fixture.store.set_formula(report, 0, 0, formula, 0);
        fixture.store.recompute(report);
        let region = if measure == CREDIT {
            north.clone()
        } else {
            Value::text("Grand Total")
        };
        let expected = fixture.expected(measure, &region, &Value::text("Grand Total"));
        assert_eq!(settled(&fixture.store, report, 0, 0), expected, "{formula}");
    }
}

/// GETPIVOTDATA over a measure pivot follows an edit of a related table:
/// it depends on its pivot, not on being volatile, so the source edit alone
/// updates it.
#[test]
fn getpivotdata_follows_related_table_edits() {
    let mut fixture = Fixture::new();
    let report = fixture.store.add_sheet(2, 2);
    fixture
        .store
        .set_sheet_name(fixture.output, "output", "Output");
    let formula = "=GETPIVOTDATA(\"Credit\",Output!A1,\"region\",\"North\")";
    fixture.store.set_formula(report, 0, 0, formula, 0);
    fixture.store.recompute(report);
    let north = Value::text("North");
    let total = Value::text("Grand Total");
    let before = fixture.expected(CREDIT, &north, &total);
    assert_eq!(settled(&fixture.store, report, 0, 0), before);

    let customer = fixture
        .customers
        .iter()
        .position(|customer| customer.region == "North")
        .expect("a customer in the North");
    fixture.customers[customer].credit += 1_000.0;
    fixture.write_customer(customer);
    fixture.store.recompute_changed();

    let after = fixture.expected(CREDIT, &north, &total);
    assert_ne!(after, before, "the edit changes the North credit");
    assert_eq!(settled(&fixture.store, report, 0, 0), after);
}
