//! Pivots that the document has, beside the same ones that `setPivots` sends.

use sheetwrite_base::{Col, Row};
use sheetwrite_document::{
    from_json, to_json, Change, ObjectChange, ObjectChanges, ObjectId, ObjectKey, ObjectScope,
    ObjectType, PivotFieldId, SheetCell, SheetId,
};

use super::*;
use crate::pivot::{PivotChartItem, PivotColumnKind};
use crate::store::pivots::{PivotCellItem, PivotCellPart, PivotMemory, VisibleCells};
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

fn put_on_output(store: &mut CellStore, object_type: &str, field: &str, more: &str) -> ObjectKey {
    let anchor =
        r#"{"fixed":{"fromLeftInEmu":0,"fromTopInEmu":0,"size":{"widthInEmu":1,"heightInEmu":1}}}"#;
    let json = format!(
        r#"[{{"type":"{object_type}","sheetId":"output","put":{{"id":"{object_type}","name":"{object_type}","anchor":{anchor},"layer":0,"connections":[{{"pivotId":"pivot","fieldId":"{field}"}}]{more}}}}}]"#
    );
    let answer = store.change_objects(&json);
    assert!(answer.contains(r#""changed""#), "{answer}");
    ObjectKey {
        scope: ObjectScope::Sheet(SheetId::new("output").unwrap()),
        object_type: if object_type == "slicer" {
            ObjectType::Slicer
        } else {
            ObjectType::Timeline
        },
        id: ObjectId::new(object_type).unwrap(),
    }
}

/// The filters keep the sales 1 and 2, in the quarters 1 and 2, and of the quarters only 1.
#[test]
fn a_slicer_shows_its_items_and_which_have_rows() {
    let (mut store, source, _) = named_fixture();
    let of_sales = r#"{"fieldId":"sales","keptItems":[1,2]}"#;
    put(
        &mut store,
        "A1",
        &format!(r#"{of_sales},{{"fieldId":"quarter","keptItems":[1]}}"#),
    );
    let slicer = put_on_output(&mut store, "slicer", "quarter", "");
    let mut memory = PivotMemory::default();
    // Each item, whether it is kept, and whether it has rows.
    let mut items = |store: &CellStore| -> Vec<(Value, bool, bool)> {
        let shown = store.slicer_items(&slicer, &mut memory).unwrap();
        let parts = shown.into_iter();
        parts
            .map(|one| (one.item, one.is_kept, one.has_rows))
            .collect()
    };
    let quarter = Value::number;

    let at_first = [
        (quarter(0.0), false, false),
        (quarter(1.0), true, true),
        (quarter(2.0), false, true),
    ];
    assert_eq!(items(&store), at_first);

    // A typed number gives the first quarter a row.
    store.set_number(source, 6, SALES, 1.0, 0);
    store.recompute(source);
    assert_eq!(items(&store)[0], (quarter(0.0), false, true));

    // Without a filter on its own field everything is kept.
    put(&mut store, "A1", of_sales);
    assert!(items(&store).iter().all(|(_, is_kept, _)| *is_kept));

    put_on_output(&mut store, "slicer", "quarter", r#","descending":true"#);
    assert_eq!(items(&store)[0].0, quarter(2.0));

    // Without its pivot it has nothing to show.
    store.change_objects(r#"[{"type":"pivot","remove":"pivot"}]"#);
    assert_eq!(
        store.slicer_items(&slicer, &mut PivotMemory::default()),
        None
    );
}

/// Asked between a typed number and its calculation, a slicer may show what the pivot's cells still
/// do. After the calculation it must not.
#[test]
fn a_slicer_asked_before_a_calculation_is_right_after_it() {
    let (mut store, source, _) = named_fixture();
    put(&mut store, "A1", r#"{"fieldId":"sales","keptItems":[1,2]}"#);
    let slicer = put_on_output(&mut store, "slicer", "quarter", "");
    let mut memory = PivotMemory::default();

    assert!(store.slicer_items(&slicer, &mut memory).is_some());
    for (row, sales) in [(6, 1.0), (6, 9.0), (3, 2.0)] {
        store.set_number(source, row, SALES, sales, 0);
        store.slicer_items(&slicer, &mut memory);
        store.recompute(source);

        let anew = store.slicer_items(&slicer, &mut PivotMemory::default());
        let kept = store.slicer_items(&slicer, &mut memory);
        assert_eq!(kept, anew, "after {sales} in row {row}");
    }
}

#[test]
fn a_timeline_knows_the_first_and_last_day_of_its_field() {
    let (mut store, source, _) = named_fixture();
    put(&mut store, "A1", r#"{"fieldId":"region","keptItems":[1]}"#);
    let timeline = put_on_output(&mut store, "timeline", "sales", "");
    let mut memory = PivotMemory::default();
    assert_eq!(
        store.timeline_days(&timeline, &mut memory),
        Some((1.0, 12.0))
    );

    store.set_number(source, 6, SALES, 40.0, 0);
    store.recompute(source);
    assert_eq!(
        store.timeline_days(&timeline, &mut memory),
        Some((1.0, 40.0))
    );
}

/// Recorded in Excel 16.0.20625: an error is a gap whatever the pivot shows for it, and an empty
/// cell only counts as the number that the pivot shows there.
#[test]
fn a_chart_has_gaps_where_a_pivot_shows_no_number() {
    let axes = r#"{"reportFilters":[],"rows":["region"],"columns":["quarter"]}"#;
    let cases = [
        ("", None),
        (r#","emptyText":"none","errorText":"0""#, None),
        (r#","emptyText":"0","errorText":"err""#, Some(0.0)),
    ];
    for (texts, empty) in cases {
        let (mut store, source, _) = named_fixture();
        // Region 0 has no row in quarter 0, and a text alone in quarter 1.
        for row in [6, 12] {
            store.set_number(source, row, REGION, 1.0, 0);
        }
        for row in [4, 10] {
            store.set_string(source, row, SALES, "x", 0);
        }
        store.recompute(source);
        let json = pivot_with("A1", "", "", axes).replace(r#""sum""#, r#""average""#);
        let json = format!("{}{texts}}}", &json[..json.len() - 1]);
        put_json(&mut store, &json);

        let drawn = store.pivot_chart_data("pivot", |_| true).unwrap();
        let of_region_0: Vec<_> = drawn.series.iter().map(|one| one.numbers[0]).collect();
        assert_eq!(of_region_0, [empty, None, Some(5.0)], "{texts}");
    }
}

/// The regions 0 and 1 repeat from row to row, as do the quarters 0 to 2.
#[test]
fn a_cell_of_a_pivot_says_what_it_is_and_which_rows_are_behind_it() {
    let (mut store, _, output) = named_fixture();
    let described = |store: &CellStore, a1: &str| {
        let at: SheetCell = from_json(&format!(r#"{{"sheetId":"output","cell":"{a1}"}}"#)).unwrap();
        let Some(cell) = store.pivot_cell(&at) else {
            return String::from("no pivot");
        };
        let items = |list: &[PivotCellItem]| {
            let parts = list.iter().map(|one| match &one.item {
                Value::Number(number) => format!(" {}={number}", one.field_id.as_str()),
                other => panic!("{other:?}"),
            });
            parts.collect::<String>()
        };
        let part = match &cell.part {
            PivotCellPart::ReportFilter(field) => format!("filter {}", field.as_str()),
            PivotCellPart::RowCaption(None) => String::from("Row Labels"),
            PivotCellPart::RowLabel(Some(field)) => format!("row label {}", field.as_str()),
            PivotCellPart::ColumnLabel(Some(field)) => format!("column label {}", field.as_str()),
            other => format!("{other:?}"),
        };
        let value = cell.value_id.map(|id| format!(" of {}", id.as_str()));
        format!(
            "{part}{}, rows{}, columns{}, behind {:?}",
            value.unwrap_or_default(),
            items(&cell.row_items),
            items(&cell.column_items),
            store.rows_behind(&at)
        )
    };

    put(&mut store, "B2", "");
    for (a1, wanted) in [
        ("A2", "no pivot"),
        ("B2", "ValueCaption of v, rows, columns, behind None"),
        ("C2", "ColumnCaption(None), rows, columns, behind None"),
        ("B3", "Row Labels, rows, columns, behind None"),
        (
            "D3",
            "column label quarter, rows, columns quarter=1, behind None",
        ),
        ("F3", "ColumnLabel(None), rows, columns, behind None"),
        (
            "B4",
            "row label region, rows region=0, columns, behind None",
        ),
        (
            "D4",
            "Value of v, rows region=0, columns quarter=1, behind Some([3, 9])",
        ),
        (
            "F5",
            "Value of v, rows region=1, columns, behind Some([0, 2, 4, 6, 8, 10])",
        ),
        ("B6", "RowLabel(None), rows, columns, behind None"),
        ("G4", "no pivot"),
    ] {
        assert_eq!(described(&store, a1), wanted, "{a1}");
    }

    let filtered = r#"{"reportFilters":["quarter"],"rows":["region"],"columns":[]}"#;
    put_json(&mut store, &pivot_with("B2", "", "", filtered));
    assert_eq!(
        described(&store, "C2"),
        "filter quarter, rows, columns, behind None"
    );
    assert_eq!(described(&store, "B3"), "Blank, rows, columns, behind None");

    store.set_number(output, 4, 1, 7.0, 0);
    store.recompute(output);
    assert_eq!(described(&store, "B2"), "Error, rows, columns, behind None");
    assert_eq!(described(&store, "C2"), "no pivot");
}

#[test]
fn a_pivot_tells_where_it_stands_and_what_its_source_has() {
    let (mut store, source, output) = named_fixture();
    put(&mut store, "B2", r#"{"fieldId":"region","keptItems":[1]}"#);
    let id = ObjectId::new("pivot").unwrap();
    let area = |store: &CellStore| to_json(&store.pivot_area(&id).unwrap());
    assert_eq!(area(&store), r#"{"sheetId":"output","area":"B2:F5"}"#);

    // It still needs the cells while something is in their way.
    store.set_number(output, 3, 3, 7.0, 0);
    store.recompute(output);
    assert_eq!(area(&store), r#"{"sheetId":"output","area":"B2:F5"}"#);

    // 60,000 and 60,400 are days in two years; the quarters 0 to 2 would be days of one month.
    store.set_string(source, 1, REGION, "a", 0);
    for row in 1..=12 {
        store.set_number(
            source,
            row,
            SALES,
            if row == 1 { 60_000.0 } else { 60_400.0 },
            0,
        );
    }
    store.recompute(source);
    let columns = store.pivot_columns(&id).unwrap();
    let described: Vec<_> = columns
        .iter()
        .map(|column| {
            (
                to_json(&column.source),
                column.kind,
                column.date_parts.len(),
            )
        })
        .collect();
    let named =
        |letter: &str| format!(r#"{{"sheetColumn":{{"sheetId":"source","column":"{letter}"}}}}"#);
    assert_eq!(
        described,
        [
            (named("A"), PivotColumnKind::Mixed, 0),
            (named("B"), PivotColumnKind::Number, 0),
            (named("C"), PivotColumnKind::Number, 3),
        ]
    );

    let items = |field: &str| {
        let field = PivotFieldId::new(field).unwrap();
        store.pivot_items(&id, &field, &mut PivotMemory::default())
    };
    let regions = items("region").unwrap().into_iter();
    let kept: Vec<_> = regions.map(|one| (one.item, one.is_kept)).collect();
    assert_eq!(
        kept,
        [
            (Value::number(0.0), false),
            (Value::number(1.0), true),
            (Value::text("a"), false),
        ]
    );
    assert_eq!(items("nothing"), None);
}

/// The two values are on rows, so the rows and not the columns say which format a value has.
#[test]
fn labels_and_values_of_a_pivot_have_formats_and_buttons() {
    let (mut store, source, _) = named_fixture();
    let of_regions = store
        .style_number(r#"{"numberFormat":{"code":"\"R\"0"}}"#)
        .unwrap();
    store.set_number(source, 1, REGION, 1.0, of_regions);
    store.recompute(source);

    let axes = r#"{"reportFilters":[],"rows":["region","quarter"],"columns":[]}"#;
    let sum = |id: &str, order: u32, shown_as: &str, more: &str| {
        format!(
            r#"{{"id":"{id}","order":{order},"source":{{"field":{{"fieldId":"sales","aggregation":"sum"{shown_as}}}}}{more}}}"#
        )
    };
    let values = [
        sum("v", 0, "", r#","numberFormat":"0.000""#),
        sum("share", 1, r#","shownAs":{"percentOfGrandTotal":true}"#, ""),
    ];
    let one_quarter = r#"{"fieldId":"quarter","keptItems":[0]}"#;
    let one_value = pivot_with("B2", one_quarter, "", axes);
    let (start, _) = one_value.split_once(r#""values":"#).unwrap();
    put_json(
        &mut store,
        &format!(
            r#"{start}"values":[{}],"valuesOnRows":true}}"#,
            values.join(",")
        ),
    );

    // Row Labels, region 0, quarter 0, both values, both subtotals of region 0, region 1 and so on.
    // The view is sorted, and a filter of the sheet hides two of these rows.
    let sheet = SheetId::new("output").unwrap();
    let rows = |indexes: &[u32]| -> Vec<_> {
        let all = indexes.iter();
        all.map(|&index| Row::new(index).unwrap()).collect()
    };
    let columns = [0, 1, 2].map(|index| Col::new(index).unwrap());
    let cells = VisibleCells {
        rows: &rows(&[40, 6, 5, 2, 1]),
        columns: &columns,
    };
    let below = VisibleCells {
        rows: &rows(&[41, 40]),
        columns: &columns,
    };
    let without_labels = VisibleCells {
        columns: &[columns[0], columns[2]],
        ..cells
    };
    let found = store.pivot_formats(&sheet, cells).unwrap();
    let codes: Vec<_> = found
        .places
        .chunks(3)
        .map(|row| {
            let shown = row.iter().map(|place| match place {
                Some(at) => to_json(&found.formats[*at as usize]),
                None => String::from("-"),
            });
            shown.collect::<Vec<_>>().join(" ")
        })
        .collect();
    let region = r#"{"code":"\"R\"0"}"#;
    assert_eq!(
        codes,
        [
            String::from("- - -"),
            format!(r#"- {region} {{"code":"0.000"}}"#),
            String::from(r#"- - {"builtIn":10}"#),
            format!("- {region} -"),
            String::from("- - -"),
        ]
    );
    let found = store.pivot_formats(&sheet, without_labels).unwrap();
    let with_format: Vec<_> = found.places.iter().map(Option::is_some).collect();
    let [none, value] = [[false, false], [false, true]];
    assert_eq!(with_format, [none, value, value, none, none].concat());
    assert_eq!(store.pivot_formats(&sheet, below), None);

    let [pivot] = &store.pivots_in_view(&sheet, cells)[..] else {
        panic!("one pivot is in view");
    };
    assert_eq!(to_json(&pivot.area), r#""B2:C16""#);
    let depths = pivot.row_depths.iter();
    let depths: Vec<_> = depths.map(|one| (one.row.index(), one.depth)).collect();
    assert_eq!(depths, [(6, 1), (5, 2), (2, 1)]);
    let buttons = pivot.buttons.iter();
    let buttons: Vec<_> = buttons
        .map(|one| (to_json(&one.cell), one.is_collapsed, one.depth))
        .collect();
    assert_eq!(buttons, [(String::from(r#""B3""#), false, 1)]);
    assert_eq!(store.pivots_in_view(&sheet, without_labels)[0].buttons, []);
    assert_eq!(store.pivots_in_view(&sheet, below), []);
}

#[test]
fn a_chart_draws_a_pivot_whose_output_is_blocked() {
    let (mut store, _, output) = named_fixture();
    put(&mut store, "A1", "");
    let drawn = store.pivot_chart_data("pivot", |_| true);
    assert!(drawn.is_some());

    store.set_number(output, 1, 1, 7.0, 0);
    store.recompute(output);
    assert_eq!(shown(&store, output, 0, 0), "#SPILL!");
    assert_eq!(store.pivot_chart_data("pivot", |_| true), drawn);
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
