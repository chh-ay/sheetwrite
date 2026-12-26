//! Pivots that the document has, beside the same ones that `setPivots` sends.

use sheetwrite_document::{
    Change, ObjectChange, ObjectChanges, ObjectId, ObjectKey, ObjectScope, ObjectType,
};

use super::*;
use crate::pivot::PivotChartItem;
use crate::types::Value;

/// The fixture with named sheets, before any pivot.
fn named_fixture() -> (CellStore, u32, u32) {
    let (mut store, source, output) = fixture(12);
    store.set_sheet_name(source, "source", "Source");
    store.set_sheet_name(output, "output", "Output");
    (store, source, output)
}

/// The fixture pivot as the document has it: regions down, quarters across, the sum of sales.
fn pivot_json(start: &str, filters: &str) -> String {
    let axes = r#"{"reportFilters":[],"rows":["region"],"columns":["quarter"]}"#;
    pivot_with(start, filters, "", axes)
}

/// `region` is what the field of regions has besides its source, after a comma.
fn pivot_with(start: &str, filters: &str, region: &str, axes: &str) -> String {
    let column = |id: &str, column: &str, more: &str| {
        format!(
            r#"{{"id":"{id}","source":{{"sheetColumn":{{"sheetId":"source","column":"{column}"}}}}{more}}}"#
        )
    };
    let fields = [
        column("quarter", "B", ""),
        column("region", "A", region),
        column("sales", "C", ""),
    ];

    format!(
        r#"{{"id":"pivot","name":"P","source":{{"cells":{{"sheetId":"source","area":"A1:C13"}}}},"startCell":{{"sheetId":"output","cell":"{start}"}},"fields":[{}],"filters":[{filters}],"axes":{axes},"values":[{{"id":"v","order":0,"source":{{"field":{{"fieldId":"sales","aggregation":"sum"}}}}}}]}}"#,
        fields.join(",")
    )
}

fn put(store: &mut CellStore, start: &str, filters: &str) {
    put_json(store, &pivot_json(start, filters));
}

fn put_json(store: &mut CellStore, pivot: &str) {
    let answer = store.change_objects(&format!(r#"[{{"type":"pivot","put":{pivot}}}]"#));
    assert!(answer.contains(r#""changed""#), "{answer}");
}

fn grid(store: &CellStore, sheet: u32) -> Vec<Vec<String>> {
    (0..12)
        .map(|row| {
            (0..8)
                .map(|column| {
                    if store.get_cell(sheet, row, column).kind() == KIND_EMPTY {
                        String::new()
                    } else {
                        shown(store, sheet, row, column)
                    }
                })
                .collect()
        })
        .collect()
}

fn is_blank(cells: &[Vec<String>]) -> bool {
    cells.iter().flatten().all(String::is_empty)
}

#[test]
fn a_pivot_of_the_document_shows_and_follows_what_a_sent_one_does() {
    type Step = (&'static str, fn(&mut CellStore, u32, u32));
    let steps: [Step; 5] = [
        ("made", |_, _, _| {}),
        ("a sale changes", |store, source, _| {
            store.set_number(source, 6, SALES, 106.0, 0);
            store.recompute(source);
        }),
        ("a row comes into the source", |store, source, _| {
            store.add_rows(source, 4, 1);
            store.set_number(source, 4, REGION, 1.0, 0);
            store.set_number(source, 4, QUARTER, 2.0, 0);
            store.set_number(source, 4, SALES, 1000.0, 0);
            store.recompute(source);
        }),
        ("rows come above the source", |store, source, _| {
            store.add_rows(source, 0, 2);
            store.recompute(source);
        }),
        ("rows come above the output", |store, _, output| {
            store.add_rows(output, 1, 3);
            store.recompute(output);
        }),
    ];

    let (mut of_document, source, output) = named_fixture();
    put(&mut of_document, "B3", "");
    let (mut sent, _, _) = named_fixture();
    let payload = PivotPayload {
        anchor: (2, 1),
        ..fixture_pivot(source, 12, &[SUM])
    };
    assert!(sent.set_pivots(output, &payload.numbers(), vec!["pivot".into()]));
    sent.recompute(output);

    for (step, change) in steps {
        change(&mut of_document, source, output);
        change(&mut sent, source, output);

        let shown_now = grid(&of_document, output);
        assert!(!is_blank(&shown_now), "{step}");
        assert_eq!(shown_now, grid(&sent, output), "{step}");
    }
}

#[test]
fn a_changed_pivot_of_the_document_leaves_nothing_of_the_old_one() {
    let (mut store, _, output) = named_fixture();
    put(&mut store, "A1", "");
    let at_the_top = grid(&store, output);
    let updates =
        |store: &CellStore| store.pivot_aggregate_updates(SheetHandle::from_raw(output), 0);
    let built = updates(&store);

    // Other row filters move only the rows that they keep or drop.
    put(
        &mut store,
        "A1",
        r#"{"fieldId":"sales","keptItems":[1,2,3,4,5,6,7,8,9,10]}"#,
    );
    let total = shown(&store, output, 4, 4);
    assert_eq!((total.as_str(), updates(&store) > built), ("55", true));

    put(&mut store, "A6", "");
    let moved = grid(&store, output);
    assert!(is_blank(&moved[..5]), "{moved:?}");
    assert_eq!(moved[5..], at_the_top[..7]);

    // A cut takes the pivot along with its first cell.
    assert_eq!(store.move_cells(output, 5, 0, 1, 1, output, 1, 0, false), 0);
    store.recompute(output);
    let after_cut = grid(&store, output);
    assert!(is_blank(&after_cut[..1]), "{after_cut:?}");
    assert_eq!(after_cut[1..], at_the_top[..11]);

    let answer = store.change_objects(r#"[{"type":"pivot","remove":"pivot"}]"#);
    assert!(answer.contains(r#""changed""#), "{answer}");
    assert!(is_blank(&grid(&store, output)));
    assert!(store.pivots.is_none());
}

/// As in Excel's pivot chart: no totals, though the pivot shows them, and a collapsed item is one
/// point.
#[test]
fn a_chart_draws_the_items_of_a_pivot_without_its_totals() {
    let across = r#"{"reportFilters":[],"rows":["region"],"columns":["quarter"]}"#;
    let down = r#"{"reportFilters":[],"rows":["region","quarter"],"columns":[]}"#;
    let collapsed = r#","collapsedItems":{"only":[0]}"#;
    type Series<'a> = (&'a [f64], &'a [f64]);
    let cases: [(&str, &str, &[&[f64]], &[Series<'_>]); 2] = [
        (
            across,
            "",
            &[&[0.0], &[1.0]],
            &[
                (&[0.0], &[18.0, 12.0]),
                (&[1.0], &[14.0, 8.0]),
                (&[2.0], &[10.0, 16.0]),
            ],
        ),
        (
            down,
            collapsed,
            &[&[0.0], &[1.0, 0.0], &[1.0, 1.0], &[1.0, 2.0]],
            &[(&[], &[42.0, 12.0, 8.0, 16.0])],
        ),
    ];

    for (axes, region, points, series) in cases {
        let (mut store, _, _) = named_fixture();
        put_json(&mut store, &pivot_with("A1", "", region, axes));
        let drawn = store.pivot_chart_data("pivot", |_| true).unwrap();

        let labels = |item: &PivotChartItem| item.labels.clone();
        let numbers = |list: &[f64]| list.iter().copied().map(Value::number).collect::<Vec<_>>();
        let shown_points: Vec<_> = drawn.points.iter().map(labels).collect();
        let wanted: Vec<_> = points.iter().map(|point| numbers(point)).collect();
        assert_eq!(shown_points, wanted, "{axes}");

        let shown_series: Vec<_> = drawn
            .series
            .iter()
            .map(|one| (labels(&one.named_by), one.numbers.clone()))
            .collect();
        let wanted: Vec<_> = series
            .iter()
            .map(|(name, values)| (numbers(name), values.iter().copied().map(Some).collect()))
            .collect();
        assert_eq!(shown_series, wanted, "{axes}");
    }
}

#[test]
fn a_removed_pivot_of_the_document_comes_back_with_its_output() {
    let (mut store, _, output) = named_fixture();
    put(&mut store, "B3", "");
    let before = grid(&store, output);

    let key = ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::Pivot,
        id: ObjectId::new("pivot").unwrap(),
    };
    let removal = ObjectChanges::new(vec![ObjectChange::Remove(key)]).unwrap();
    let removed = [Change::Document(removal.into())];
    let undo = store.make_confirmed(&removed).unwrap().undo;
    store.recompute(output);
    assert!(is_blank(&grid(&store, output)));

    let redo = store.make_undo(&undo).unwrap().undo;
    store.recompute(output);
    assert_eq!(grid(&store, output), before);

    store.make_undo(&redo).unwrap();
    store.recompute(output);
    assert!(is_blank(&grid(&store, output)));
}

#[test]
fn a_pivot_of_the_document_goes_to_another_sheet_whole() {
    let (mut store, _, output) = named_fixture();
    let other = store.add_sheet(32, 22);
    store.set_sheet_name(other, "other", "Other");
    put(&mut store, "A1", "");
    let before = grid(&store, output);

    assert_eq!(store.move_cells(output, 0, 0, 1, 1, other, 0, 0, false), 0);
    store.recompute(output);
    store.recompute(other);

    assert!(is_blank(&grid(&store, output)));
    assert_eq!(grid(&store, other), before);
}

/// A field whose column is gone is left out, as Excel does at a refresh.
#[test]
fn a_pivot_of_the_document_goes_on_without_a_removed_column() {
    let (mut store, source, output) = named_fixture();
    put(&mut store, "A1", "");

    store.remove_cols(source, QUARTER, 1);
    store.recompute(source);

    let shown_now: Vec<Vec<String>> = grid(&store, output)[..4]
        .iter()
        .map(|row| row[..3].to_vec())
        .collect();
    assert_eq!(
        shown_now,
        [
            ["Row Labels", "Sum of Sales", ""],
            ["0", "42", ""],
            ["1", "36", ""],
            ["Grand Total", "78", ""],
        ]
    );
}

#[test]
fn a_pivot_of_the_document_is_not_sent_a_second_time() {
    let (mut store, source, output) = named_fixture();
    put(&mut store, "A1", "");
    let before = grid(&store, output);

    let same_id = fixture_pivot(source, 12, &[SUM]).numbers();
    assert!(!store.set_pivots(output, &same_id, vec!["pivot".into()]));

    // Another one beside it leaves it alone, also when that one goes again.
    let other = PivotPayload {
        anchor: (8, 0),
        ..fixture_pivot(source, 12, &[SUM])
    };
    assert!(store.set_pivots(output, &other.numbers(), vec!["copy".into()]));
    assert!(store.set_pivots(output, &[], Vec::new()));
    store.recompute(output);
    assert_eq!(grid(&store, output), before);
}
