//! Pivots over a data model: related tables joined through relationships,
//! checked against a lookup-flattened range of the same rows.

use super::*;
use crate::store::dax_measure_tests::TestModel;

/// A lookup-flattened range and model pivot over the same generated orders.
/// The oracle joins by a linear scan, independent of the engine's index.
struct RelatedFixture {
    store: CellStore,
    orders: u32,
    customers: u32,
    regions: u32,
    flat: u32,
    model_output: u32,
    flat_output: u32,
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
        for (column, header) in ["name", "credit", "amount", "customer"].iter().enumerate() {
            fixture.store.set_string(flat, 0, column, header, 0);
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
            self.store.give_ids();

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
                    crate::MadeBy::ThisPerson,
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
            store.set_number(self.orders, row + 1, 1, (row % 17) as f64, 0);
        }
        for (row, region) in self.customer_regions.iter().enumerate() {
            store.set_string(self.customers, row + 1, 0, &format!("C{row}"), 0);
            if let Some(region_id) = region {
                store.set_number(self.customers, row + 1, 1, *region_id as f64, 0);
            }
            store.set_number(self.customers, row + 1, 2, (row * 3) as f64, 0);
        }
        for row in 0..4 {
            store.set_number(self.regions, row + 1, 0, row as f64, 0);
            store.set_string(self.regions, row + 1, 1, &format!("Region {row}"), 0);
        }
    }

    /// Relates orders to customers by customer id, and customers to regions
    /// by region id.
    fn relate_tables(&mut self) {
        let model = TestModel::default()
            .relate("r1", ["orders", "customer"], ["customers", "id"])
            .relate("r2", ["customers", "region"], ["regions", "id"]);
        model.install(&mut self.store);
    }

    fn flatten(&mut self) {
        for (row, key) in self.keys.iter().enumerate() {
            let customer = key.and_then(|id| (0..9).find(|&candidate| candidate == id));
            let region = customer
                .and_then(|index| self.customer_regions[index])
                .and_then(|id| (0..4).find(|&candidate| candidate == id));
            for column in 0..4 {
                self.store.clear_cell(self.flat, row + 1, column, 0);
            }

            if let Some(region_id) = region {
                self.store
                    .set_string(self.flat, row + 1, 0, &format!("Region {region_id}"), 0);
            }
            if let Some(index) = customer {
                self.store
                    .set_number(self.flat, row + 1, 1, (index * 3) as f64, 0);
            }
            self.store
                .set_number(self.flat, row + 1, 2, (row % 17) as f64, 0);
            if let Some(id) = key {
                self.store
                    .set_string(self.flat, row + 1, 3, &format!("c{id}"), 0);
            }
        }
    }

    fn install(&mut self, value_field: usize, aggregations: &[u32]) {
        let flat = PivotPayload {
            source: self.flat,
            last_row: self.keys.len(),
            last_col: 3,
            rows: &[0],
            columns: &[],
            value_field,
            aggregations,
            ..PivotPayload::default()
        };
        let payload = flat.numbers();
        assert!(
            self.store
                .set_pivots(self.flat_output, &payload, vec!["flat".into()]),
            "the flat pivot installs"
        );

        let model = PivotPayload {
            model: Some(ModelSource {
                table: 1,
                fields: &[(2, 3), (4, 5), (1, 6), (1, 7)],
            }),
            ..flat
        }
        .numbers();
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
        for row in 0..actual[STATUS_ROWS] as usize {
            for column in 0..actual[STATUS_COLS] as usize {
                let actual = self.store.get_cell(self.model_output, row, column);
                let expected = self.store.get_cell(self.flat_output, row, column);
                assert_eq!(
                    (actual.kind(), actual.num().to_bits(), actual.string()),
                    (expected.kind(), expected.num().to_bits(), expected.string()),
                    "at ({row}, {column})",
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

/// In place of the model pivot that was sent.
fn put_into_document(fixture: &mut RelatedFixture, source: &str, row: &str, value: &str) {
    assert!(fixture
        .store
        .set_pivots(fixture.model_output, &[], Vec::new()));
    let sheet_id = format!("Unnamed{}", fixture.model_output);
    let pivot = format!(
        r#"{{"id":"p","name":"P","source":{source},"startCell":{{"sheetId":"{sheet_id}","cell":"A1"}},"fields":[{{"id":"row","source":{row}}},{{"id":"value","source":{value}}}],"filters":[],"axes":{{"reportFilters":[],"rows":["row"],"columns":[]}},"values":[{{"id":"v","order":0,"source":{{"field":{{"fieldId":"value","aggregation":"sum"}}}}}}]}}"#
    );
    let changes = format!(r#"[{{"type":"pivot","put":{pivot}}}]"#);
    let answer = fixture.store.change_objects(&changes);
    assert!(answer.contains(r#""changed""#), "{answer}");
}

#[test]
fn pivots_of_the_document_read_the_data_model_and_a_table_by_the_ids_of_their_columns() {
    let mut fixture = RelatedFixture::new(199);
    fixture.install(2, &[SUM]);
    let column = |table: &str, id: &str| {
        format!(r#"{{"modelColumn":{{"tableId":"{table}","columnId":"{id}"}}}}"#)
    };
    put_into_document(
        &mut fixture,
        r#"{"modelTableId":"orders"}"#,
        &column("regions", "name"),
        &column("orders", "amount"),
    );
    fixture.assert_equal();

    fixture.customer_regions[3] = Some(2);
    fixture.store.set_number(fixture.customers, 4, 1, 2.0, 0);
    fixture.flatten();
    fixture.store.recompute_changed();
    fixture.assert_equal();

    let by_customer = PivotPayload {
        source: fixture.flat,
        last_row: fixture.keys.len(),
        last_col: 3,
        rows: &[3],
        value_field: 2,
        aggregations: &[SUM],
        ..PivotPayload::default()
    };
    let sent = by_customer.numbers();
    assert!(fixture
        .store
        .set_pivots(fixture.flat_output, &sent, vec!["flat".into()]));
    put_into_document(
        &mut fixture,
        r#"{"tableId":"orders"}"#,
        r#"{"columnId":"customer"}"#,
        r#"{"columnId":"amount"}"#,
    );
    fixture.store.recompute_changed();
    fixture.assert_equal();

    // The amounts are in the third column of the table then.
    fixture.store.insert_cols(fixture.orders, 1, 1);
    fixture.store.set_number(fixture.orders, 14, 2, 500.0, 0);
    fixture.store.set_number(fixture.flat, 14, 2, 500.0, 0);
    fixture.store.recompute_changed();
    fixture.assert_equal();
}

#[test]
fn related_pivot_key_failures_recover_and_missing_relationships_show_ref() {
    let mut fixture = RelatedFixture::new(31);
    // An initially invalid key set must wake when a dimension key is repaired.
    fixture.store.set_string(fixture.customers, 9, 0, "c0", 0);
    fixture.install(2, &[SUM]);
    let value_error = FormulaError::Value.slot() as u32 + 1;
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

    TestModel::default().install(&mut fixture.store);
    let ref_error = FormulaError::Ref.slot() as u32 + 1;
    assert_eq!(
        fixture.store.pivot_status(fixture.model_output)[0],
        ref_error
    );
    fixture.relate_tables();
    fixture.assert_equal();

    // Malformed field indices must not access memory outside the virtual source.
    let model = PivotPayload {
        model: Some(ModelSource {
            table: 1,
            fields: &[(2, 3)],
        }),
        anchor: (1, 0),
        rows: &[0],
        value_field: 2,
        aggregations: &[SUM],
        ..PivotPayload::default()
    }
    .numbers();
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
    let model = PivotPayload {
        model: Some(ModelSource {
            table: 1,
            fields: &[(2, 3), (4, 5)],
        }),
        anchor: (2, 1),
        rows: &[0],
        value_field: 1,
        aggregations: &[SUM],
        ..PivotPayload::default()
    }
    .numbers();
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
