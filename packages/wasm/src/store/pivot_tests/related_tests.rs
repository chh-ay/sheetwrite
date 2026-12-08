//! Pivots over a data model: related tables joined through relationships,
//! checked against a lookup-flattened range of the same rows.

use super::*;

/// A lookup-flattened range and model pivot over the same generated orders.
/// The oracle joins by a linear scan, independent of the engine's index.
struct RelatedFixture {
    store: CellStore,
    orders: usize,
    customers: usize,
    regions: usize,
    flat: usize,
    model_output: usize,
    flat_output: usize,
    keys: Vec<Option<usize>>,
    customer_regions: Vec<Option<usize>>,
}

impl RelatedFixture {
    fn new(rows: usize) -> Self {
        let mut store = CellStore::new();
        let orders = store.add_sheet(2, rows + 1);
        let customers = store.add_sheet(3, 10);
        let regions = store.add_sheet(2, 5);
        let flat = store.add_sheet(4, rows + 1);
        let model_output = store.add_sheet(32, 100);
        let flat_output = store.add_sheet(32, 100);
        let keys: Vec<_> = (0..rows)
            .map(|row| (row % 11 != 0).then_some(row * 7 % 12))
            .collect();
        let customer_regions: Vec<_> = (0..9)
            .map(|row| (row % 4 != 0).then_some(row % 5))
            .collect();
        let mut fixture = Self {
            store,
            orders,
            customers,
            regions,
            flat,
            model_output,
            flat_output,
            keys,
            customer_regions,
        };
        fixture.install_tables();
        fixture.write_tables();
        fixture.relate_tables();
        for (col, header) in ["name", "credit", "amount", "customer"].iter().enumerate() {
            fixture.store.set_string(flat, 0, col, header, 0);
        }
        fixture.flatten();
        fixture
    }

    /// Installs the `orders`, `customers` and `regions` tables over their
    /// sheets, each with a header row.
    fn install_tables(&mut self) {
        for (table_id, sheet, last_row, ids) in [
            (
                "orders",
                self.orders,
                self.keys.len(),
                vec!["customer", "amount"],
            ),
            (
                "customers",
                self.customers,
                9,
                vec!["id", "region", "credit"],
            ),
            ("regions", self.regions, 4, vec!["id", "name"]),
        ] {
            assert!(
                self.store.set_table(
                    table_id,
                    table_id,
                    sheet,
                    0,
                    0,
                    last_row,
                    ids.len() - 1,
                    true,
                    false,
                    ids.iter().map(|id| id.to_string()).collect(),
                    ids.iter().map(|id| id.to_string()).collect(),
                ),
                "the table installs"
            );
        }
    }

    /// Writes the generated orders, the customers with their regions and
    /// credit, and the four regions below the table headers.
    fn write_tables(&mut self) {
        let store = &mut self.store;
        for (row, key) in self.keys.iter().enumerate() {
            if let Some(customer) = key {
                store.set_string(self.orders, row + 1, 0, &format!("c{customer}"), 0);
            }
            store.set_number(self.orders, row + 1, 1, f64_from_usize(row % 17), 0);
        }
        for (row, region) in self.customer_regions.iter().enumerate() {
            store.set_string(self.customers, row + 1, 0, &format!("C{row}"), 0);
            if let Some(region_id) = region {
                store.set_number(self.customers, row + 1, 1, f64_from_usize(*region_id), 0);
            }
            store.set_number(self.customers, row + 1, 2, f64_from_usize(row * 3), 0);
        }
        for row in 0..4 {
            store.set_number(self.regions, row + 1, 0, f64_from_usize(row), 0);
            store.set_string(self.regions, row + 1, 1, &format!("Region {row}"), 0);
        }
    }

    /// Relates orders to customers by customer id, and customers to regions
    /// by region id.
    fn relate_tables(&mut self) {
        assert!(
            self.store.set_relationships(
                [
                    "r1",
                    "orders",
                    "customer",
                    "customers",
                    "id",
                    "r2",
                    "customers",
                    "region",
                    "regions",
                    "id"
                ]
                .map(String::from)
                .to_vec(),
            ),
            "the relationships install"
        );
    }

    fn flatten(&mut self) {
        for (row, key) in self.keys.iter().enumerate() {
            let customer = key.and_then(|id| (0..9).find(|&candidate| candidate == id));
            let region = customer
                .and_then(|index| self.customer_regions[index])
                .and_then(|id| (0..4).find(|&candidate| candidate == id));
            for col in 0..4 {
                self.store.clear_cell(self.flat, row + 1, col, 0);
            }
            if let Some(region_id) = region {
                self.store
                    .set_string(self.flat, row + 1, 0, &format!("Region {region_id}"), 0);
            }
            if let Some(index) = customer {
                self.store
                    .set_number(self.flat, row + 1, 1, f64_from_usize(index * 3), 0);
            }
            self.store
                .set_number(self.flat, row + 1, 2, f64_from_usize(row % 17), 0);
            if let Some(id) = key {
                self.store
                    .set_string(self.flat, row + 1, 3, &format!("c{id}"), 0);
            }
        }
    }

    fn install(&mut self, value_field: usize, aggregations: &[u32]) {
        let payload = PivotPayload {
            source: self.flat,
            last_row: self.keys.len(),
            last_col: 3,
            rows: &[0],
            columns: &[],
            value_field,
            aggregations,
            ..PivotPayload::default()
        }
        .numbers();
        assert!(
            self.store
                .set_pivots(self.flat_output, &payload, vec!["flat".into()]),
            "the flat pivot installs"
        );

        // Model source: kind 3, base table, field count, then table/column pairs.
        let mut model = payload;
        model.splice(
            1..7,
            [3.0, 1.0, 4.0, 2.0, 3.0, 4.0, 5.0, 1.0, 6.0, 1.0, 7.0],
        );
        assert!(
            self.store.set_pivots(
                self.model_output,
                &model,
                [
                    "model",
                    "orders",
                    "regions",
                    "name",
                    "customers",
                    "credit",
                    "amount",
                    "customer"
                ]
                .map(String::from)
                .to_vec()
            ),
            "the model pivot installs"
        );
        self.store.recompute_changed();
    }

    fn assert_equal(&self) {
        let actual = self.store.pivot_status(self.model_output);
        let expected = self.store.pivot_status(self.flat_output);
        assert_eq!(
            actual, expected,
            "the model pivot has the flat pivot's status"
        );
        for row in 0..usize_from_u32(actual[STATUS_ROWS]) {
            for col in 0..usize_from_u32(actual[STATUS_COLS]) {
                let actual = self.store.get_cell(self.model_output, row, col);
                let expected = self.store.get_cell(self.flat_output, row, col);
                assert_eq!(
                    (actual.kind(), actual.num().to_bits(), actual.string()),
                    (expected.kind(), expected.num().to_bits(), expected.string()),
                    "at ({row}, {col})",
                );
            }
        }
    }
}

#[test]
fn related_pivots_equal_a_lookup_flattened_range_through_key_and_value_edits() {
    let mut fixture = RelatedFixture::new(199);
    for value_field in [1, 2] {
        fixture.install(
            value_field,
            &[SUM, COUNT, AVERAGE, MIN, MAX, COUNTA, DISTINCT_COUNT],
        );
        fixture.assert_equal();

        // A fact key moves between groups; a dimension key changes every fact that uses it.
        fixture.keys[13] = Some(3);
        fixture.store.set_string(fixture.orders, 14, 0, "c3", 0);
        fixture.flatten();
        fixture.store.recompute_changed();
        fixture.assert_equal();

        fixture.customer_regions[3] = Some(2);
        fixture.store.set_number(fixture.customers, 4, 1, 2.0, 0);
        fixture.flatten();
        fixture.store.recompute_changed();
        fixture.assert_equal();

        fixture
            .store
            .set_string(fixture.regions, 3, 1, "Renamed", 0);
        for row in 0..fixture.keys.len() {
            let customer = fixture.keys[row].filter(|&key| key < 9);
            if customer.is_some_and(|index| fixture.customer_regions[index] == Some(2)) {
                fixture
                    .store
                    .set_string(fixture.flat, row + 1, 0, "Renamed", 0);
            }
        }
        fixture.store.recompute_changed();
        fixture.assert_equal();
        fixture
            .store
            .set_string(fixture.regions, 3, 1, "Region 2", 0);
        fixture.flatten();
    }
}

#[test]
fn related_pivot_key_failures_recover_and_missing_relationships_show_ref() {
    let mut fixture = RelatedFixture::new(31);
    // An initially invalid key set must wake when a dimension key is repaired.
    fixture.store.set_string(fixture.customers, 9, 0, "c0", 0);
    fixture.install(2, &[SUM]);
    let value_error = u32_from_usize(FormulaError::Value.slot()) + 1;
    assert_eq!(
        fixture.store.pivot_status(fixture.model_output)[0],
        value_error
    );

    fixture.store.set_string(fixture.customers, 9, 0, "C8", 0);
    fixture.store.recompute_changed();
    fixture.assert_equal();

    fixture.store.set_string(fixture.customers, 1, 1, "0", 0);
    fixture.store.recompute_changed();
    assert_eq!(
        fixture.store.pivot_status(fixture.model_output)[0],
        value_error
    );
    fixture.store.clear_cell(fixture.customers, 1, 1, 0);
    fixture.store.recompute_changed();
    fixture.assert_equal();

    // A many-side error is the related field's error, not a missing match.
    fixture.store.set_formula(fixture.orders, 2, 0, "=NA()", 0);
    fixture.store.set_formula(fixture.flat, 2, 0, "=NA()", 0);
    fixture.store.set_formula(fixture.flat, 2, 1, "=NA()", 0);
    fixture.store.recompute_changed();
    fixture.assert_equal();

    assert!(fixture.store.set_relationships(Vec::new()));
    let ref_error = u32_from_usize(FormulaError::Ref.slot()) + 1;
    assert_eq!(
        fixture.store.pivot_status(fixture.model_output)[0],
        ref_error
    );
    assert!(fixture.store.set_relationships(
        [
            "r1",
            "orders",
            "customer",
            "customers",
            "id",
            "r2",
            "customers",
            "region",
            "regions",
            "id"
        ]
        .map(String::from)
        .to_vec(),
    ));
    fixture.assert_equal();

    // Malformed field indices must not access memory outside the virtual source.
    let payload = PivotPayload {
        source: fixture.flat,
        last_row: 31,
        last_col: 3,
        anchor: (1, 0),
        rows: &[0],
        value_field: 2,
        aggregations: &[SUM],
        ..PivotPayload::default()
    }
    .numbers();
    let mut model = payload;
    model.splice(1..7, [3.0, 1.0, 1.0, 2.0, 3.0]);
    assert!(fixture.store.set_pivots(
        fixture.regions,
        &model,
        ["overlap", "orders", "regions", "name"]
            .map(String::from)
            .to_vec()
    ));
    fixture.store.recompute_changed();
    // The field count is one but the value references field 2: reject as a
    // missing field, rather than accessing unrelated memory.
    assert_eq!(fixture.store.pivot_status(fixture.regions)[0], ref_error);
}

#[test]
fn related_pivot_output_over_a_related_table_spills() {
    let mut fixture = RelatedFixture::new(31);
    let payload = PivotPayload {
        source: fixture.flat,
        last_row: 31,
        last_col: 3,
        anchor: (2, 1),
        rows: &[0],
        value_field: 1,
        aggregations: &[SUM],
        ..PivotPayload::default()
    }
    .numbers();
    let mut model = payload;
    model.splice(1..7, [3.0, 1.0, 2.0, 2.0, 3.0, 4.0, 5.0]);
    let strings = ["related", "orders", "regions", "name", "orders", "amount"];
    assert!(fixture
        .store
        .set_pivots(fixture.regions, &model, strings.map(String::from).to_vec()));
    fixture.store.recompute_changed();

    let status = fixture.store.pivot_status(fixture.regions);
    assert_eq!(status[STATUS_ERROR], FormulaError::Spill.slot() as u32 + 1);
    assert_eq!(
        fixture
            .store
            .get_cell(fixture.regions, 2, 1)
            .string()
            .as_deref(),
        Some("Region 1")
    );
}
