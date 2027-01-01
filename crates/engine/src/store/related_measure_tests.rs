//! Measures over related tables and measure references in model pivots.
//! The expected values are computed here from the fixture data: a customer
//! row is visible in a cell when its region matches the cell's region label
//! and passes the region filter; the month axis and the month filter are on
//! the many side, so they put no condition on customers.

use super::pivot_tests::{ModelSource, PivotPayload};
use super::*;
use crate::eval::settled_cell_value;
use crate::types::Value;

const ORDERS: usize = 60;
const MONTHS: f64 = 4.0;
const KEPT_REGIONS: [&str; 2] = ["North", "South"];
const KEPT_MONTHS: [f64; 3] = [1.0, 2.0, 3.0];

/// Measures as `(id, name, formula)`, in pivot value order.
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
                credit: (index * 10 + 5) as f64,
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
                month: (row % MONTHS as usize + 1) as f64,
                amount: (row * 3 % 17 + 1) as f64,
            })
            .collect()
    }
}

/// Installs the `orders` table over [`ORDERS`] rows and the `customers`
/// table over `customer_rows` rows, and writes their header rows.
fn install_tables(
    store: &mut CellStore,
    orders_sheet: u32,
    customers_sheet: u32,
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
        store.give_ids();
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
                names,
                crate::MadeBy::ThisPerson
            ),
            "the table installs"
        );
        for (column, id) in ids.iter().enumerate() {
            store.set_string(sheet, 0, column, id, 0);
        }
    }
}

struct Fixture {
    store: CellStore,
    customers_sheet: u32,
    output: u32,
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
            self.store.set_relationships(model, Vec::new()),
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

        let (down, across) = if self.transposed { (1, 0) } else { (0, 1) };
        let measure_slots: Vec<usize> = (measure_strings..region_strings).collect();
        let region_slots: Vec<f64> = (region_strings..strings.len())
            .map(|slot| slot as f64)
            .collect();
        let numbers = PivotPayload {
            // Fields: 0 customers.region, 1 orders.month.
            model: Some(ModelSource {
                table: 1,
                fields: &[(2, 3), (1, 4)],
            }),
            rows: &[down],
            columns: &[across],
            measures: &measure_slots,
            filters: &[(1, &KEPT_MONTHS)],
            text_filters: &[(0, &region_slots)],
            ..PivotPayload::default()
        }
        .numbers();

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
            COUNT => Value::Number(visible.len() as f64),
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
                    Value::Number(big.len() as f64)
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
        let (rows, columns) = (status[3] as usize, status[4] as usize);
        let (header_rows, page_rows) = (status[5] as usize, status[7] as usize);
        let mut checked = 0;
        // The report filter rows, "Column Labels", the column labels, then
        // the value captions. Each value's grand total column is headed
        // "Total <caption>".
        let cells =
            (header_rows..rows).flat_map(|row| (1..columns).map(move |column| (row, column)));
        for (row, column) in cells {
            let row_label = settled(&self.store, self.output, row, 0);
            let slot = (column - 1) % VALUES.len();
            let label = settled(&self.store, self.output, page_rows + 1, column - slot);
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
            let actual = settled(&self.store, self.output, row, column);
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
        assert!(checked >= VALUES.len() * 6, "the pivot has measure cells");
    }
}

fn settled(store: &CellStore, sheet: u32, row: usize, column: usize) -> Value {
    settled_cell_value(
        &store.sheets[SheetHandle::from_raw(sheet)],
        &store.strings,
        row,
        column,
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

/// Sales per manager, who stands in the related table `regions`: East is
/// Ann's and West is Bo's. A sale of another region has no manager.
fn sales_per_manager(regions: &[&str]) -> (CellStore, u32, u32) {
    sales_pivot(regions, &[0], &[])
}

/// Field 0 is the manager, field 1 the sale's own region.
fn sales_pivot(regions: &[&str], rows: &[usize], columns: &[usize]) -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let sales = store.add_sheet(2, regions.len() + 1);
    let managers = store.add_sheet(2, 3);
    let output = store.add_sheet(12, 12);
    for (table, sheet, table_rows, ids) in [
        ("sales", sales, regions.len(), ["region", "amount"]),
        ("regions", managers, 2, ["name", "manager"]),
    ] {
        let names: Vec<String> = ids.map(String::from).to_vec();
        store.give_ids();
        assert!(store.set_table(
            table,
            table,
            sheet,
            0,
            0,
            table_rows,
            1,
            true,
            false,
            names.clone(),
            names,
            crate::MadeBy::ThisPerson
        ));
        for (column, id) in ids.iter().enumerate() {
            store.set_string(sheet, 0, column, id, 0);
        }
    }
    for (row, region) in regions.iter().enumerate() {
        if !region.is_empty() {
            store.set_string(sales, row + 1, 0, region, 0);
        }
        store.set_number(sales, row + 1, 1, 10.0, 0);
    }
    for (row, [region, manager]) in [["East", "Ann"], ["West", "Bo"]].into_iter().enumerate() {
        store.set_string(managers, row + 1, 0, region, 0);
        store.set_string(managers, row + 1, 1, manager, 0);
    }

    let model = [
        ["r1", "sales", "region", "regions", "name"],
        ["regions", "regions", "=COUNTROWS(regions)", "", "Regions"],
        ["sold", "sales", "=SUM(sales[amount])", "", "Sold"],
    ];
    let records = model.into_iter().flatten().map(String::from).collect();
    assert!(store.set_relationships(records, Vec::new()));

    let strings = [
        "pivot", "sales", "regions", "manager", "regions", "sold", "region",
    ];
    let numbers = PivotPayload {
        model: Some(ModelSource {
            table: 1,
            fields: &[(2, 3), (1, 6)],
        }),
        rows,
        columns,
        measures: &[4, 5],
        ..PivotPayload::default()
    }
    .numbers();
    assert!(store.set_pivots(output, &numbers, strings.map(String::from).to_vec()));
    store.recompute_changed();
    (store, sales, output)
}

/// A manager without a sale is still an item, as in Excel.
#[test]
fn an_item_keeps_its_label_when_its_last_row_goes() {
    for others in [&["West"][..], &["West", "Nowhere"]] {
        let (mut store, sales, output) = sales_per_manager(&[&["East"], others].concat());
        let sold = others.len() as f64 * 10.0 + 10.0;
        for (region, by_ann) in [
            ("West", Value::Blank),
            ("East", Value::Number(10.0)),
            ("Nowhere", Value::Blank),
            ("East", Value::Number(10.0)),
        ] {
            store.set_string(sales, 1, 0, region, 0);
            store.recompute_changed();

            let line = |label: &str| {
                let is_named = |row: &usize| settled(&store, output, *row, 0) == Value::text(label);
                let found = (0..8).find(is_named);
                let row = found.unwrap_or_else(|| panic!("{others:?}, {region}: no {label}"));
                [1, 2].map(|column| settled(&store, output, row, column))
            };
            let ann = [Value::Number(1.0), by_ann];
            assert_eq!(line("Ann"), ann, "{others:?}, {region}");
            let all = [Value::Number(2.0), Value::Number(sold)];
            assert_eq!(line("Grand Total"), all, "{others:?}, {region}");
        }
    }
}

/// The regions stand down and the managers across, so the pivot lists every
/// pair of them, sold or not.
#[test]
fn an_item_without_a_row_is_never_taken_for_the_blank_item() {
    let (rows, columns) = (&[1][..], &[0][..]);
    let shown = |store: &CellStore, output: u32| -> Vec<Value> {
        let cells = (0..12).flat_map(|row| (0..12).map(move |column| (row, column)));
        cells
            .map(|(row, column)| settled(store, output, row, column))
            .collect()
    };

    let (mut edited, sales, output) = sales_pivot(&["East", "Nowhere"], rows, columns);
    for region in ["", "Nowhere", "West", ""] {
        if region.is_empty() {
            edited.clear_cell(sales, 2, 0, 0);
        } else {
            edited.set_string(sales, 2, 0, region, 0);
        }
        edited.recompute_changed();

        let (new, _, new_output) = sales_pivot(&["East", region], rows, columns);
        assert_eq!(
            shown(&edited, output),
            shown(&new, new_output),
            "{region:?}"
        );
    }
}
