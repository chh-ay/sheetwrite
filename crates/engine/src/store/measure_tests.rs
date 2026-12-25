//! Measures in model pivots against an independently flattened oracle: the
//! test selects each cell's rows itself and evaluates the same formula as an
//! ordinary cell formula over a scratch range holding only those rows.

use super::pivots::tests::{ModelSource, PivotPayload};
use super::*;
use crate::eval::settled_cell_value;
use crate::families::Module;
use crate::store::dax_measure_tests::TestModel;
use crate::tests::support::TEST_TIME;
use crate::types::Value;

const ROWS: usize = 72;
const REGION: usize = 0;
const SEGMENT: usize = 1;
const QUARTER: usize = 2;
const CHANNEL: usize = 3;
const AMOUNT: usize = 4;
const QTY: usize = 5;
const COLUMN_IDS: [&str; 6] = ["region", "segment", "quarter", "channel", "amount", "qty"];
const REGIONS: [&str; 3] = ["North", "South", "East"];
const SEGMENTS: [&str; 2] = ["Retail", "Online"];
/// Channels a report filter keeps; channel 2 rows, including the error
/// row, stay outside every cell.
const KEPT_CHANNELS: [f64; 2] = [0.0, 1.0];
const ERROR_ROW: usize = 7;

const ROW_TOTALS: u32 = 1;
const COLUMN_TOTALS: u32 = 1 << 1;
const SUBTOTALS: u32 = 1 << 2;
const TABULAR: u32 = 1 << 3;

/// Measure formulas over the model, with the scratch-range form the oracle
/// uses. Each is written so that DAX's BLANK for an aggregate of no values
/// gives what the worksheet formula gives: `COUNTA(...)+0` is 0 in both.
const MEASURES: [(&str, &str); 5] = [
    (
        "=SUM(orders[qty])/COUNTA(orders[amount])",
        "=SUM(B1:B{n})/COUNTA(A1:A{n})",
    ),
    (
        "=MAX(orders[qty])-MIN(orders[qty])",
        "=MAX(B1:B{n})-MIN(B1:B{n})",
    ),
    (
        "=SUM(orders[qty])-MIN(orders[qty])",
        "=SUM(B1:B{n})-MIN(B1:B{n})",
    ),
    ("=COUNTA(orders[amount])+0", "=COUNTA(A1:A{n})+0"),
    ("=AVERAGE(orders[qty])", "=AVERAGE(B1:B{n})"),
];
/// The measure that counts plus zero, which is 0 over no rows.
const COUNT_PLUS_ZERO: usize = 3;

#[expect(
    variant_size_differences,
    reason = "test data built once per fixture row; the size does not matter"
)]
#[derive(Clone)]
enum Amount {
    Number(f64),
    Text,
    Blank,
    Bool(bool),
    Error,
}

struct Order {
    region: usize,
    segment: usize,
    quarter: f64,
    channel: f64,
    amount: Amount,
    qty: f64,
}

struct MeasureFixture {
    store: CellStore,
    orders: u32,
    output: u32,
    scratch: u32,
    data: Vec<Order>,
    scratch_rows: usize,
    /// Measures of the last `set_measures`; a pivot shows each of them.
    measures: usize,
}

/// One measure cell of a pivot output and the labels that select its rows.
struct LabeledCell {
    slot: usize,
    row_labels: Vec<Value>,
    col_labels: Vec<Value>,
    actual: Value,
    at: (usize, usize),
}

/// A small deterministic generator, so failures reproduce.
struct Lcg(u64);

impl Lcg {
    const fn next(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % bound as u64) as usize
    }
}

impl MeasureFixture {
    fn new(seed: u64) -> Self {
        let mut store = CellStore::new();
        let orders = store.add_sheet(COLUMN_IDS.len(), ROWS + 1);
        let output = store.add_sheet(40, 80);
        let scratch = store.add_sheet(3, ROWS + 1);
        let ids: Vec<String> = COLUMN_IDS.map(String::from).to_vec();
        store.give_ids();
        assert!(
            store.set_table(
                "orders",
                "orders",
                orders,
                0,
                0,
                ROWS,
                COLUMN_IDS.len() - 1,
                true,
                false,
                ids.clone(),
                ids,
                crate::MadeBy::ThisPerson
            ),
            "the orders table installs"
        );
        for (column, header) in COLUMN_IDS.iter().enumerate() {
            store.set_string(orders, 0, column, header, 0);
        }

        let mut random = Lcg(seed);
        let data = (0..ROWS)
            .map(|row| Order {
                region: random.next(REGIONS.len()),
                segment: random.next(SEGMENTS.len()),
                quarter: (random.next(4) + 1) as f64,
                channel: if row == ERROR_ROW {
                    2.0
                } else {
                    random.next(3) as f64
                },
                amount: match (row == ERROR_ROW, random.next(10)) {
                    (true, _) => Amount::Error,
                    (false, 0) => Amount::Blank,
                    (false, 1) => Amount::Text,
                    (false, 2) => Amount::Bool(row % 2 == 0),
                    (false, value) => Amount::Number((value * 7 + row % 5) as f64),
                },
                qty: (random.next(5) + 1) as f64,
            })
            .collect();

        let mut fixture = Self {
            store,
            orders,
            output,
            scratch,
            data,
            scratch_rows: 0,
            measures: 0,
        };
        for row in 0..ROWS {
            fixture.write_order(row);
        }
        fixture.set_measures(&MEASURES.map(|(formula, _)| formula));
        fixture
    }

    fn write_order(&mut self, row: usize) {
        let order = &self.data[row];
        let (sheet, cell_row) = (self.orders, row + 1);
        self.store
            .set_string(sheet, cell_row, REGION, REGIONS[order.region], 0);
        self.store
            .set_string(sheet, cell_row, SEGMENT, SEGMENTS[order.segment], 0);
        self.store
            .set_number(sheet, cell_row, QUARTER, order.quarter, 0);
        self.store
            .set_number(sheet, cell_row, CHANNEL, order.channel, 0);
        self.store.set_number(sheet, cell_row, QTY, order.qty, 0);
        let amount = order.amount.clone();
        write_amount(&mut self.store, sheet, cell_row, AMOUNT, &amount);
    }

    /// The measures `m0`, `m1`, … are the only definitions of the model.
    fn set_measures(&mut self, formulas: &[&str]) {
        self.measures = formulas.len();
        let mut model = TestModel::default();
        for (index, formula) in formulas.iter().enumerate() {
            let (id, name) = (format!("m{index}"), format!("Measure {index}"));
            model = model.measure(&id, "orders", &name, formula);
        }
        model.install(&mut self.store);
    }

    /// Model pivot over `orders` with every measure as a value field.
    fn install(&mut self, rows: &[usize], columns: &[usize], flags: u32) {
        let mut strings: Vec<String> = vec!["pivot".into(), "orders".into()];
        strings.extend(COLUMN_IDS.map(String::from));
        let measure_strings = strings.len();
        strings.extend((0..self.measures).map(|index| format!("m{index}")));

        let fields: Vec<(usize, usize)> = (0..COLUMN_IDS.len())
            .map(|column| (1, 2 + column))
            .collect();
        let measure_slots: Vec<usize> = (measure_strings..strings.len()).collect();
        let numbers = PivotPayload {
            model: Some(ModelSource {
                table: 1,
                fields: &fields,
            }),
            rows,
            columns,
            measures: &measure_slots,
            filters: &[(CHANNEL, &KEPT_CHANNELS)],
            flags,
            ..PivotPayload::default()
        }
        .numbers();

        assert!(
            self.store.set_pivots(self.output, &numbers, strings),
            "the pivots install"
        );
        self.store.recompute_changed();
    }

    /// Every measure cell equals the same formula over the flattened rows
    /// that the cell's labels select. Over no rows, DAX's aggregates are
    /// BLANK, so only the count plus zero shows a number.
    fn assert_matches_flattened(&mut self, rows: &[usize], columns: &[usize], flags: u32) {
        let cells = self.measure_cells(rows, columns, flags);
        for cell in &cells {
            let selected = self.select(rows, &cell.row_labels, columns, &cell.col_labels);
            let expected = match (selected.is_empty(), cell.slot) {
                (true, COUNT_PLUS_ZERO) => Value::Number(0.0),
                (true, _) => Value::Blank,
                (false, _) => self.oracle(MEASURES[cell.slot].1, &selected),
            };
            assert_eq!(
                cell.actual, expected,
                "measure {} at {:?}",
                cell.slot, cell.at
            );
        }
        assert!(
            cells.len() > MEASURES.len() * 4,
            "the pivot has measure cells"
        );
    }

    /// Each measure cell of the output with the label paths of its row and
    /// column.
    fn measure_cells(&self, rows: &[usize], columns: &[usize], flags: u32) -> Vec<LabeledCell> {
        let status = self.store.pivot_status(self.output);
        assert_eq!(status[0], 0, "the pivot shows output");
        let (out_rows, out_cols) = (status[3] as usize, status[4] as usize);
        let label_cols = if flags & TABULAR != 0 { rows.len() } else { 1 };
        let (header_rows, page_rows) = (status[5] as usize, status[7] as usize);
        let mut cells = Vec::new();
        let mut outer = Value::Blank;
        let mut previous = Vec::new();

        for out_row in header_rows..out_rows {
            let row_labels = if flags & TABULAR != 0 {
                let labels = (0..label_cols)
                    .map(|column| self.output_value(out_row, column))
                    .collect();
                tabular_path(labels, &mut previous)
            } else {
                compact_path(rows, self.output_value(out_row, 0), &mut outer)
            };
            for out_col in label_cols..out_cols {
                let slot = (out_col - label_cols) % self.measures;
                // The report filter rows, then "Column Labels"; column field
                // `k` labels the next row `k`.
                let col_labels = (0..columns.len())
                    .map(|row| self.output_value(page_rows + row + 1, out_col - slot))
                    .collect();
                cells.push(LabeledCell {
                    slot,
                    row_labels: row_labels.clone(),
                    col_labels,
                    actual: self.output_value(out_row, out_col),
                    at: (out_row, out_col),
                });
            }
        }
        cells
    }

    fn output_value(&self, row: usize, column: usize) -> Value {
        settled(&self.store, self.output, row, column)
    }

    /// Rows passing the report filter whose fields equal the labels, level
    /// by level, until a total label or a blank label ends the path.
    fn select(
        &self,
        rows: &[usize],
        row_labels: &[Value],
        columns: &[usize],
        col_labels: &[Value],
    ) -> Vec<usize> {
        (0..ROWS)
            .filter(|&row| KEPT_CHANNELS.contains(&self.data[row].channel))
            .filter(|&row| {
                matches_path(&self.data[row], rows, row_labels)
                    && matches_path(&self.data[row], columns, col_labels)
            })
            .collect()
    }

    fn oracle(&mut self, template: &str, selected: &[usize]) -> Value {
        for row in 0..self.scratch_rows.max(selected.len()) {
            for column in 0..2 {
                self.store.clear_cell(self.scratch, row, column, 0);
            }
        }
        for (target, &row) in selected.iter().enumerate() {
            let amount = self.data[row].amount.clone();
            write_amount(&mut self.store, self.scratch, target, 0, &amount);
            self.store
                .set_number(self.scratch, target, 1, self.data[row].qty, 0);
        }
        self.scratch_rows = selected.len();

        let formula = template.replace("{n}", &selected.len().to_string());
        self.store.set_formula(self.scratch, 0, 2, &formula, 0);
        self.store.recompute(self.scratch);
        settled(&self.store, self.scratch, 0, 2)
    }
}

/// The settled value of a cell: a formula's result or a pivot's output.
fn settled(store: &CellStore, sheet: u32, row: usize, column: usize) -> Value {
    settled_cell_value(
        &store.sheets[SheetHandle::from_raw(sheet)],
        &store.strings,
        row,
        column,
        &store.formula_slots,
    )
}

fn write_amount(store: &mut CellStore, sheet: u32, row: usize, column: usize, amount: &Amount) {
    match amount {
        Amount::Number(number) => store.set_number(sheet, row, column, *number, 0),
        Amount::Text => store.set_string(sheet, row, column, "n/a", 0),
        Amount::Blank => store.clear_cell(sheet, row, column, 0),
        Amount::Bool(value) => store.set_bool(sheet, row, column, *value, 0),
        Amount::Error => {
            store.set_formula(sheet, row, column, "=1/0", 0);
        }
    }
}

fn field_value(order: &Order, field: usize) -> Value {
    match field {
        REGION => Value::text(REGIONS[order.region]),
        SEGMENT => Value::text(SEGMENTS[order.segment]),
        QUARTER => Value::Number(order.quarter),
        _ => Value::Number(order.channel),
    }
}

fn matches_path(order: &Order, fields: &[usize], labels: &[Value]) -> bool {
    for (&field, label) in fields.iter().zip(labels) {
        if *label == Value::Blank || is_total(label) {
            return true;
        }
        if field_value(order, field) != *label {
            return false;
        }
    }
    true
}

/// Whether `label` names a subtotal ("Total") or a grand total ("Grand
/// Total", or "Total <caption>" for one of several value fields).
fn is_total(label: &Value) -> bool {
    match label {
        Value::Text(text) => {
            &**text == "Total" || &**text == "Grand Total" || text.starts_with("Total ")
        }
        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => false,
    }
}

/// The full label path of a compact row. Compact rows name only their own
/// level and list each outer group before its children, so the last outer
/// label is the parent of an inner one.
fn compact_path(rows: &[usize], label: Value, outer: &mut Value) -> Vec<Value> {
    let is_outer = REGIONS.iter().any(|region| Value::text(*region) == label);
    if rows.len() == 1 || is_outer || is_total(&label) {
        *outer = label.clone();
        let mut path = vec![label];
        path.resize(rows.len(), Value::Blank);
        return path;
    }
    vec![outer.clone(), label]
}

/// The full label path of a tabular row. An outer label shows on the first
/// row of its block only, so a blank takes the label above it, and
/// "<item> Total" is that item's subtotal.
fn tabular_path(labels: Vec<Value>, previous: &mut Vec<Value>) -> Vec<Value> {
    let width = labels.len();
    let mut path = Vec::with_capacity(width + 1);
    for (column, label) in labels.into_iter().enumerate() {
        if is_total(&label) {
            path.push(label);
            break;
        }
        let subtotal = match &label {
            Value::Text(text) => text.strip_suffix(" Total").map(Value::text),
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => None,
        };
        if let Some(item) = subtotal {
            path.extend([item, Value::text("Total")]);
            break;
        }
        path.push(if label == Value::Blank {
            previous.get(column).cloned().unwrap_or(Value::Blank)
        } else {
            label
        });
    }
    path.resize(width, Value::Blank);
    if !path.iter().any(is_total) {
        previous.clone_from(&path);
    }
    path
}

/// The row fields, column fields and layout flags of one pivot.
#[derive(Clone, Copy)]
struct Layout {
    rows: &'static [usize],
    columns: &'static [usize],
    flags: u32,
}

/// Compact and tabular rows, with and without a column field.
const LAYOUTS: [Layout; 3] = [
    Layout {
        rows: &[REGION],
        columns: &[QUARTER],
        flags: ROW_TOTALS | COLUMN_TOTALS,
    },
    Layout {
        rows: &[REGION, SEGMENT],
        columns: &[QUARTER],
        flags: ROW_TOTALS | COLUMN_TOTALS | SUBTOTALS | TABULAR,
    },
    Layout {
        rows: &[REGION, SEGMENT],
        columns: &[],
        flags: ROW_TOTALS | SUBTOTALS,
    },
];

/// The labels of one axis of a cell, level by level, with their fields.
#[derive(Clone, Copy)]
struct LabelPath<'a> {
    fields: &'a [usize],
    labels: &'a [Value],
}

#[test]
fn measures_equal_their_formula_over_each_cells_flattened_rows() {
    for seed in [3, 29] {
        let mut fixture = MeasureFixture::new(seed);
        for Layout {
            rows,
            columns,
            flags,
        } in LAYOUTS
        {
            fixture.install(rows, columns, flags);
            fixture.assert_matches_flattened(rows, columns, flags);
        }
    }
}

#[test]
fn a_measure_waits_for_the_code_of_its_functions_and_then_calculates() {
    let every_module = u32::MAX;
    for (measure, expected) in [
        ("=SIN(0)+1", Value::Number(1.0)),
        ("=IFERROR(SIN(0),5)", Value::Number(0.0)),
        ("=REPT(\"ab\",2)", Value::text("abab")),
    ] {
        let mut fixture = MeasureFixture::new(5);
        crate::set_resident_families(every_module & !(Module::Math.bit() | Module::Text.bit()));
        fixture.set_measures(&[measure]);
        fixture.install(&[REGION], &[], ROW_TOTALS);
        let top = crate::convert::usize_from_u32(fixture.store.pivot_status(fixture.output)[7]);
        let shown = |store: &CellStore| settled(store, fixture.output, top + 2, 1);
        let waiting = shown(&fixture.store);

        crate::set_resident_families(every_module);
        fixture.store.recalculate_families();

        assert_eq!(waiting, Value::Error(FormulaError::Loading), "{measure}");
        assert_eq!(shown(&fixture.store), expected, "{measure}");
    }
}

/// `15 Jan` is a day of this year, also without a worksheet function around it.
#[test]
fn a_measure_with_a_day_of_this_year_follows_the_year() {
    const MILLISECONDS_PER_YEAR: f64 = 365.0 * 86_400_000.0;
    let measures = ["=\"15 Jan\"+1", "=DAY(\"15 Jan\")+YEAR(\"15 Jan\")"];
    let mut fixture = MeasureFixture::new(5);
    fixture.set_measures(&measures);
    fixture.install(&[REGION], &[], ROW_TOTALS);
    let top = crate::convert::usize_from_u32(fixture.store.pivot_status(fixture.output)[7]);
    let (output, scratch) = (fixture.output, fixture.scratch);
    let shown = |store: &CellStore| [1, 2].map(|column| settled(store, output, top + 2, column));

    // The serial of January 16, 2026.
    let in_2026 = [46_038.0, 2_041.0].map(Value::Number);
    assert_eq!(shown(&fixture.store), in_2026);

    TEST_TIME.set(TEST_TIME.get() + MILLISECONDS_PER_YEAR);
    fixture.store.set_number(scratch, 0, 0, 1.0, 0);
    fixture.store.recompute(scratch);
    let in_2027 = [46_403.0, 2_042.0].map(Value::Number);
    assert_eq!(shown(&fixture.store), in_2027);
}

#[test]
fn measure_errors_show_in_their_cells_and_a_missing_measure_at_the_anchor() {
    let mut fixture = MeasureFixture::new(5);
    fixture.set_measures(&[
        "=SUM(orders[amount]",
        "=SUM(orders[missing])",
        "=SUM(A1:A3)",
        "=SUM(orders[amount])",
        "=SUM(orders[qty])",
    ]);
    fixture.install(&[REGION], &[], ROW_TOTALS);
    // Below the channel report filter's rows.
    let top = fixture.store.pivot_status(fixture.output)[7] as usize;
    assert_eq!(
        settled(&fixture.store, fixture.output, top, 1),
        Value::text("Measure 0"),
        "the measure name heads its value column",
    );
    let errors: Vec<Value> = (1..=3)
        .map(|column| settled(&fixture.store, fixture.output, top + 2, column))
        .collect();
    assert_eq!(
        errors,
        [FormulaError::Name, FormulaError::Ref, FormulaError::Name]
            .map(Value::Error)
            .to_vec(),
    );

    fixture.set_measures(&["=SUM(orders[amount])"]);
    fixture.store.recompute_changed();
    assert_ne!(fixture.store.pivot_status(fixture.output)[0], 0);
}

/// A chain of operators is calculated in a loop, however long; nesting has a
/// limit and is an error past it.
#[test]
fn a_measure_as_long_as_excel_allows_is_a_value_or_an_error() {
    let repeat = |head: &str, part: &str, tail: &str| {
        let count = (8_192 - head.len() - tail.len()).div_euclid(part.len());
        format!("{head}{}{tail}", part.repeat(count))
    };
    let too_deep = Value::Error(FormulaError::Value);
    let cases = [
        (repeat("=1", "+1", ""), Value::Number(4_096.0)),
        (repeat("=1", "*1", ""), Value::Number(1.0)),
        (repeat("=TRUE", "&&TRUE", ""), Value::Bool(true)),
        (repeat("=1", " IN {1}", ""), Value::Bool(true)),
        (
            repeat("=CALCULATE(1,orders[qty]>0", "+0", ")"),
            Value::Number(1.0),
        ),
        (repeat("=1", "^1", ""), too_deep.clone()),
        (repeat("=", "NOT ", "TRUE"), too_deep.clone()),
        (repeat("=", "+-", "1"), too_deep.clone()),
        (repeat("=", "(", "1"), too_deep.clone()),
        (repeat("=", "VAR a=1 ", "RETURN a"), too_deep),
    ];

    let mut fixture = MeasureFixture::new(5);
    let formulas: Vec<&str> = cases.iter().map(|(text, _)| text.as_str()).collect();
    fixture.set_measures(&formulas);
    fixture.install(&[REGION], &[], ROW_TOTALS);
    let top = crate::convert::usize_from_u32(fixture.store.pivot_status(fixture.output)[7]);
    for (column, (text, expected)) in cases.iter().enumerate() {
        let shown = settled(&fixture.store, fixture.output, top + 2, column + 1);
        assert_eq!(&shown, expected, "{}", &text[..12]);
    }
}

/// Every measure calculates the one before it, each a long sum.
#[test]
fn long_measures_that_use_one_another_calculate() {
    let sum = "+1".repeat(1_000);
    let mut formulas = vec![format!("=0{sum}")];
    formulas.extend((0..19).map(|before| format!("=[Measure {before}]{sum}")));
    let mut fixture = MeasureFixture::new(5);
    fixture.set_measures(&formulas.iter().map(String::as_str).collect::<Vec<_>>());
    fixture.install(&[REGION], &[], ROW_TOTALS);
    let top = crate::convert::usize_from_u32(fixture.store.pivot_status(fixture.output)[7]);
    assert_eq!(
        settled(&fixture.store, fixture.output, top + 2, 20),
        Value::Number(20_000.0)
    );
}

/// Measures whose `CALCULATE` filters only remove fields with `ALL`.
const CALCULATE_MEASURES: [&str; 5] = [
    "=CALCULATE(SUM(orders[qty]), ALL(orders[region]))",
    "=SUM(orders[qty])/CALCULATE(SUM(orders[qty]), ALL(orders[segment]))",
    "=CALCULATE(SUM(orders[qty]), ALL(orders[quarter]), ALL(orders[region]))",
    "=CALCULATE(COUNTA(orders[amount]), ALL(orders[segment]))",
    "=CALCULATE(SUM(orders[qty]), ALL(orders[qty]))",
];
/// The fields each measure of [`CALCULATE_MEASURES`] removes from the
/// context; `qty` is no pivot field, so removing it changes nothing.
const CALCULATE_REMOVED: [&[usize]; 5] =
    [&[REGION], &[SEGMENT], &[QUARTER, REGION], &[SEGMENT], &[]];

/// Rows passing the report filter, unless `removed` holds its field, whose
/// fields equal the labels at every level of the paths except the
/// `removed` fields, until a total or blank label ends a path.
fn select_without(data: &[Order], paths: [LabelPath<'_>; 2], removed: &[usize]) -> Vec<usize> {
    (0..ROWS)
        .filter(|&row| removed.contains(&CHANNEL) || KEPT_CHANNELS.contains(&data[row].channel))
        .filter(|&row| {
            paths.iter().all(|LabelPath { fields, labels }| {
                fields
                    .iter()
                    .zip(labels.iter())
                    .take_while(|(_, label)| **label != Value::Blank && !is_total(label))
                    .all(|(&field, label)| {
                        removed.contains(&field) || field_value(&data[row], field) == *label
                    })
            })
        })
        .collect()
}

/// `CALCULATE` with `ALL` on axis fields: each cell sums the rows its labels
/// select, ignoring the removed fields, also for an inner row level, with
/// tabular and compact rows and subtotals. A share reads the cell's own rows
/// too, so it is blank where the cell has none.
#[test]
fn calculate_removes_axis_field_filters() {
    let mut fixture = MeasureFixture::new(17);
    fixture.set_measures(&CALCULATE_MEASURES);
    for Layout {
        rows,
        columns,
        flags,
    } in LAYOUTS
    {
        fixture.install(rows, columns, flags);
        for cell in fixture.measure_cells(rows, columns, flags) {
            let paths = [
                LabelPath {
                    fields: rows,
                    labels: &cell.row_labels,
                },
                LabelPath {
                    fields: columns,
                    labels: &cell.col_labels,
                },
            ];
            let context = select_without(&fixture.data, paths, CALCULATE_REMOVED[cell.slot]);
            let qty = |selected: &[usize]| {
                selected
                    .iter()
                    .map(|&row| fixture.data[row].qty)
                    .sum::<f64>()
            };
            let expected = match cell.slot {
                1 if select_without(&fixture.data, paths, &[]).is_empty() => Value::Blank,
                1 => Value::Number(qty(&select_without(&fixture.data, paths, &[])) / qty(&context)),
                3 => count_value(
                    context
                        .iter()
                        .filter(|&&row| !matches!(fixture.data[row].amount, Amount::Blank))
                        .count(),
                ),
                _ if context.is_empty() => Value::Blank,
                _ => Value::Number(qty(&context)),
            };
            match (&cell.actual, &expected) {
                (Value::Number(actual_number), Value::Number(expected_number)) => {
                    assert!(
                        (actual_number - expected_number).abs() < 1e-9,
                        "measure {} at {:?}: {actual_number} vs {expected_number}",
                        cell.slot,
                        cell.at
                    );
                }
                _ => assert_eq!(
                    cell.actual, expected,
                    "measure {} at {:?}",
                    cell.slot, cell.at
                ),
            }
        }
    }
}

/// Errors inside `CALCULATE` reach the enclosing expression, so `IFERROR`
/// and `ISERROR` see them: the error row of the base table, which `ALL` of
/// the channel brings back, and text where a number must be. `COUNTA` over
/// the error row is that error too, not a count.
const CALCULATE_ERROR_MEASURES: [&str; 6] = [
    "=CALCULATE(SUM(orders[amount]), ALL(orders[channel]))",
    "=IFERROR(CALCULATE(SUM(orders[amount]), ALL(orders[channel])), -1)",
    "=ISERROR(CALCULATE(SUM(orders[amount]), ALL(orders[channel])))",
    "=IFERROR(CALCULATE(SUM(orders[qty]) + \"x\", ALL(orders[region])), -2)",
    "=ISERROR(CALCULATE(SUM(orders[qty]) + \"x\", ALL(orders[region])))",
    "=CALCULATE(COUNTA(orders[amount]), ALL(orders[channel]))",
];

#[test]
fn errors_inside_calculate_reach_iferror_and_iserror() {
    let Layout {
        rows,
        columns,
        flags,
    } = LAYOUTS[0];
    let mut fixture = MeasureFixture::new(23);
    fixture.set_measures(&CALCULATE_ERROR_MEASURES);
    fixture.install(rows, columns, flags);
    let mut errors = 0;

    for cell in fixture.measure_cells(rows, columns, flags) {
        let paths = [
            LabelPath {
                fields: rows,
                labels: &cell.row_labels,
            },
            LabelPath {
                fields: columns,
                labels: &cell.col_labels,
            },
        ];
        let context = select_without(&fixture.data, paths, &[CHANNEL]);
        let amount_error = context.contains(&ERROR_ROW);
        let amount: f64 = context
            .iter()
            .filter_map(|&row| match fixture.data[row].amount {
                Amount::Number(number) => Some(number),
                Amount::Text | Amount::Blank | Amount::Bool(_) | Amount::Error => None,
            })
            .sum();
        let filled = context
            .iter()
            .filter(|&&row| !matches!(fixture.data[row].amount, Amount::Blank))
            .count();
        let expected = match (cell.slot, amount_error) {
            (0 | 5, true) => Value::Error(FormulaError::DivZero),
            (0 | 1, false) => Value::Number(amount),
            (1, true) => Value::Number(-1.0),
            (2, error) => Value::Bool(error),
            (3, _) => Value::Number(-2.0),
            (5, false) => count_value(filled),
            _ => Value::Bool(true),
        };
        errors += usize::from(amount_error && cell.slot == 0);
        assert_eq!(
            cell.actual, expected,
            "measure {} at {:?}",
            cell.slot, cell.at
        );
    }
    assert!(errors > 0, "some cells see the error row");
}

/// A count as DAX gives it: BLANK for none.
const fn count_value(count: usize) -> Value {
    if count == 0 {
        Value::Blank
    } else {
        Value::Number(crate::convert::f64_from_usize(count))
    }
}
