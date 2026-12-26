//! What the items of a dashboard show of two related tables.

use sheetwrite_document::{from_json, ObjectId, ObjectKey, ObjectScope, ObjectType, SheetId};

use super::*;
use crate::store::edits::tests::apply;
use crate::store::pivots::{DashboardChoice, PivotMemory, ShownDashboardItem};
use crate::tests::support::xorshift;
use crate::types::Value;

/// Customer 4 is the only one in the West and has no order.
const ORDERS: [(f64, f64); 4] = [(1.0, 10.0), (2.0, 20.0), (1.0, 30.0), (3.0, 40.0)];
const REGIONS: [&str; 4] = ["North", "South", "North", "West"];

struct Board {
    store: CellStore,
    orders: u32,
    customers: u32,
    id: SheetId,
    memory: PivotMemory,
}

impl Board {
    fn new() -> Self {
        let mut store = CellStore::new();
        let orders = store.add_sheet(2, 5);
        let customers = store.add_sheet(2, 5);
        store.set_sheet_name(orders, "s1", "OrderRows");
        store.set_sheet_name(customers, "s2", "CustomerRows");
        for (sheet, names) in [
            (orders, ["Customer", "Amount"]),
            (customers, ["Id", "Region"]),
        ] {
            for (column, name) in names.iter().enumerate() {
                store.set_string(sheet, 0, column, name, 0);
            }
        }
        for (row, (customer, amount)) in (1..).zip(ORDERS) {
            store.set_number(orders, row, 0, customer, 0);
            store.set_number(orders, row, 1, amount, 0);
        }
        for (row, region) in (1..).zip(REGIONS) {
            store.set_number(customers, row, 0, row as f64, 0);
            store.set_string(customers, row, 1, region, 0);
        }

        apply(
            &mut store,
            r#"[{"action":"addSheet","sheetName":"Board","kind":"dashboard"}]"#,
        );
        let mut tabs = store.document().tabs().as_slice().iter();
        let id = tabs.next_back().unwrap().sheet_id.clone();
        let mut board = Self {
            store,
            orders,
            customers,
            id,
            memory: PivotMemory::default(),
        };
        board.put_objects();
        board
    }

    fn put_objects(&mut self) {
        let sheet = self.id.as_str();
        let table = |sheet: &str, id: &str, names: [&str; 2]| {
            let columns = names.map(|name| format!(r#"{{"id":"{name}","name":"{name}"}}"#));
            format!(
                r#"{{"type":"table","sheetId":"{sheet}","put":{{"id":"{id}","name":"{id}","area":"A1:B5","columns":[{}]}}}}"#,
                columns.join(",")
            )
        };
        let pivot = format!(
            r#"{{"id":"p","name":"P","source":{{"tableId":"Orders"}},"startCell":{{"sheetId":"{sheet}","cell":"A1"}},"fields":[{{"id":"amount","source":{{"columnId":"Amount"}}}},{{"id":"customer","source":{{"columnId":"Customer"}}}}],"filters":[],"axes":{{"reportFilters":[],"rows":["customer"],"columns":[]}},"values":[{{"id":"v","order":0,"source":{{"field":{{"fieldId":"amount","aggregation":"sum"}}}}}}]}}"#
        );
        let anchor = r#"{"fixed":{"fromLeftInEmu":0,"fromTopInEmu":0,"size":{"widthInEmu":1,"heightInEmu":1}}}"#;
        let objects = [
            table("s1", "Orders", ["Customer", "Amount"]),
            table("s2", "Customers", ["Id", "Region"]),
            String::from(
                r#"{"type":"relationship","put":{"id":"r","foreignKey":{"tableId":"Orders","columnId":"Customer"},"primaryKey":{"tableId":"Customers","columnId":"Id"}}}"#,
            ),
            String::from(
                r#"{"type":"measure","put":{"id":"m","name":"Total","tableId":"Orders","formula":"=SUM(Orders[Amount])"}}"#,
            ),
            format!(r#"{{"type":"pivot","put":{pivot}}}"#),
            format!(
                r#"{{"type":"chart","sheetId":"{sheet}","put":{{"id":"c","anchor":{anchor},"layer":0,"chartType":"column","data":{{"pivot":{{"pivotId":"p"}}}}}}}}"#
            ),
        ];
        self.change(&objects.join(","));

        for (place, (id, content)) in [
            ("pivot", r#"{"pivotId":"p"}"#),
            ("chart", r#"{"chartId":"c"}"#),
            ("measure", r#"{"measure":{"measureId":"m"}}"#),
            (
                "regions",
                r#"{"slicer":{"column":{"tableId":"Customers","columnId":"Region"}}}"#,
            ),
            (
                "customers",
                r#"{"slicer":{"column":{"tableId":"Customers","columnId":"Id"}}}"#,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.put_item(place, id, content);
        }
    }

    fn put_item(&mut self, place: usize, id: &str, content: &str) {
        let sheet = self.id.as_str();
        let item = format!(
            r#"{{"type":"dashboardItem","sheetId":"{sheet}","put":{{"id":"{id}","box":{{"column":{},"row":0,"columnCount":2,"rowCount":1}},"content":{content}}}}}"#,
            place * 2
        );
        self.change(&item);
    }

    fn change(&mut self, changes: &str) {
        let answer = self.store.change_objects(&format!("[{changes}]"));
        assert!(answer.contains(r#""changed""#), "{answer}");
    }

    /// `regions` is what the viewer has chosen there. The answer doesn't depend on what the reader
    /// has asked before.
    fn shown(&mut self, id: &str, regions: Option<&str>) -> ShownDashboardItem {
        let kept = self.ask(id, regions);
        let reader = std::mem::take(&mut self.memory);
        let anew = self.ask(id, regions);
        self.memory = reader;
        assert_eq!(kept, anew, "{id} {regions:?}");
        kept
    }

    fn ask(&mut self, id: &str, regions: Option<&str>) -> ShownDashboardItem {
        let choices: Vec<_> = regions
            .map(|list| DashboardChoice {
                item_id: ObjectId::new("regions").unwrap(),
                kept_values: Some(from_json(list).unwrap()),
            })
            .into_iter()
            .collect();
        let item = ObjectKey {
            scope: ObjectScope::Sheet(self.id.clone()),
            object_type: ObjectType::DashboardItem,
            id: ObjectId::new(id).unwrap(),
        };

        self.store
            .dashboard_item(&item, &choices, &mut self.memory)
            .unwrap_or_else(|| panic!("{id} shows nothing"))
    }

    /// The numbers of the chart, the values of the pivot below its header, and the measure.
    fn numbers(&mut self, regions: Option<&str>) -> (Vec<f64>, Vec<f64>, f64) {
        let ShownDashboardItem::Chart(chart) = self.shown("chart", regions) else {
            panic!("no chart");
        };
        let ShownDashboardItem::Pivot(pivot) = self.shown("pivot", regions) else {
            panic!("no pivot");
        };
        let ShownDashboardItem::Measure(Value::Number(measure)) = self.shown("measure", regions)
        else {
            panic!("no number");
        };

        let rows = pivot.values.chunks(pivot.column_count);
        let below_header = rows.skip(pivot.header_row_count).map(|row| match row[1] {
            Value::Number(number) => number,
            ref other => panic!("{other:?} in {pivot:?}"),
        });
        let drawn = chart.series[0].numbers.iter().map(|point| point.unwrap());
        (drawn.collect(), below_header.collect(), measure)
    }

    /// Each item, whether it is kept, and whether it has rows.
    fn items(&mut self, id: &str, regions: Option<&str>) -> Vec<(Value, bool, bool)> {
        let ShownDashboardItem::Slicer(items) = self.shown(id, regions) else {
            panic!("no slicer");
        };
        let parts = items.into_iter();
        parts
            .map(|one| (one.item, one.is_kept, one.has_rows))
            .collect()
    }
}

#[test]
fn a_slicer_filters_the_items_that_reach_its_table() {
    let mut board = Board::new();
    let all = (vec![40.0, 20.0, 40.0], vec![40.0, 20.0, 40.0, 100.0], 100.0);
    assert_eq!(board.numbers(None), all);

    let north = Some(r#"["North"]"#);
    let of_north = (vec![40.0, 40.0], vec![40.0, 40.0, 80.0], 80.0);
    assert_eq!(board.numbers(north), of_north);
    // The choice belongs to the viewer.
    assert_eq!(board.numbers(None), all);

    board.store.set_number(board.orders, 1, 1, 11.0, 0);
    board.store.recompute(board.orders);
    let after_typing = (vec![41.0, 40.0], vec![41.0, 40.0, 81.0], 81.0);
    assert_eq!(board.numbers(north), after_typing);

    let kept_there = r#"{"slicer":{"column":{"tableId":"Customers","columnId":"Region"},"keptValues":["South"]}}"#;
    board.put_item(3, "regions", kept_there);
    assert_eq!(board.numbers(None), (vec![20.0], vec![20.0, 20.0], 20.0));
    assert_eq!(board.numbers(north), after_typing);

    // Customer 3 moves to the South, which changes no row of the orders.
    board.store.set_string(board.customers, 3, 1, "South", 0);
    board.store.recompute(board.customers);
    assert_eq!(board.numbers(north), (vec![41.0], vec![41.0, 41.0], 41.0));
    let south = (vec![20.0, 40.0], vec![20.0, 40.0, 60.0], 60.0);
    assert_eq!(board.numbers(None), south);
}

/// Nobody in the West has ordered. DAX sums up nothing to BLANK, and a pivot in cells shows the
/// same.
#[test]
fn a_measure_of_no_rows_is_calculated_too() {
    let mut board = Board::new();
    let west = Some(r#"["West"]"#);
    for (at, (formula, wanted)) in [
        ("SUM(Orders[Amount])", Value::Blank),
        ("SUM(Orders[Amount])+0", Value::number(0.0)),
        ("COUNTROWS(Customers)", Value::number(1.0)),
    ]
    .into_iter()
    .enumerate()
    {
        board.change(&format!(
            r#"{{"type":"measure","put":{{"id":"m","name":"Total","tableId":"Orders","formula":"={formula}"}}}}"#
        ));
        assert_eq!(
            board.shown("measure", west),
            ShownDashboardItem::Measure(wanted.clone()),
            "{formula}"
        );

        let cells = board.store.add_sheet(4, 8);
        let id = format!("cells{at}");
        board.store.set_sheet_name(cells, &id, &id);
        let region = r#"{"id":"region","source":{"modelColumn":{"tableId":"Customers","columnId":"Region"}}}"#;
        board.change(&format!(
            r#"{{"type":"pivot","put":{{"id":"{id}","name":"P","source":{{"modelTableId":"Orders"}},"startCell":{{"sheetId":"{id}","cell":"A1"}},"fields":[{region}],"filters":[{{"fieldId":"region","keptItems":["West"]}}],"axes":{{"reportFilters":[],"rows":[],"columns":[]}},"values":[{{"id":"v","order":0,"source":{{"measureId":"m"}}}}]}}}}"#
        ));
        board.store.recompute(cells);
        let value = board
            .store
            .model_rows()
            .cell_value(SheetHandle::from_raw(cells), 1, 0);
        assert_eq!(value, wanted, "{formula} in cells");
    }
}

/// A reader asks some items at any time, also before a calculation. After it, [`Board::shown`]
/// compares each answer with that of a new reader.
#[test]
fn a_reader_never_falls_behind() {
    let mut board = Board::new();
    let items = ["pivot", "chart", "measure", "regions", "customers"];
    let choices = [None, Some(r#"["North"]"#), Some(r#"["South","West"]"#)];
    let mut seed = 0x9E37_79B9;

    for _ in 0..600 {
        let row = 1 + xorshift(&mut seed, 4);
        let number = xorshift(&mut seed, 5) as f64;
        match xorshift(&mut seed, 4) {
            0 => board.store.set_number(board.orders, row, 0, number, 0),
            1 | 2 => board.store.set_number(board.orders, row, 1, number, 0),
            _ => {
                let region = REGIONS[xorshift(&mut seed, 4)];
                board.store.set_string(board.customers, row, 1, region, 0);
            }
        }

        let item = items[xorshift(&mut seed, items.len())];
        let choice = choices[xorshift(&mut seed, choices.len())];
        if xorshift(&mut seed, 3) == 0 {
            board.ask(item, choice);
            continue;
        }
        board.store.recompute(board.orders);
        board.store.recompute(board.customers);
        board.shown(item, choice);
    }
}

#[test]
fn a_reader_forgets_an_item_that_is_gone() {
    let mut board = Board::new();
    board.shown("measure", None);
    board.shown("pivot", None);
    let sheet = board.id.as_str().to_owned();
    board.change(&format!(
        r#"{{"type":"dashboardItem","sheetId":"{sheet}","remove":"measure"}}"#
    ));

    board.shown("pivot", None);
    let kept = format!("{:?}", board.memory);
    assert!(
        kept.contains("pivot") && !kept.contains("measure"),
        "{kept}"
    );
}

#[test]
fn a_slicer_of_a_dashboard_marks_what_the_others_leave_no_rows() {
    let mut board = Board::new();
    let north = Some(r#"["North"]"#);
    let region = |name: &str, is_kept: bool| (Value::text(name), is_kept, true);
    assert_eq!(
        board.items("regions", north),
        [
            region("North", true),
            region("South", false),
            region("West", false)
        ]
    );

    let customer = |id: f64, has_rows: bool| (Value::number(id), true, has_rows);
    assert_eq!(
        board.items("customers", north),
        [
            customer(1.0, true),
            customer(2.0, false),
            customer(3.0, true),
            customer(4.0, false)
        ]
    );
}
