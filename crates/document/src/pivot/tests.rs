use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineMove, LineShift, Lines, Row, Shift};

use super::{Pivot, PivotFieldId, PivotFieldSource, PivotProblem, PivotSource, PivotValueId};
use crate::document::Document;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{from_json, to_json};

/// The four columns B to E of rows 3 to 9.
const CELLS: &str = r#"{"cells":{"sheetId":"s1","area":"B3:E9"}}"#;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

/// Its output starts in H2.
fn pivot_json(source: &str, fields: &str, more: &str) -> String {
    format!(
        r#"{{"id":"p1","name":"Sales","source":{source},"startCell":{{"sheetId":"s1","cell":"H2"}},"fields":[{fields}],{more}}}"#
    )
}

fn pivot(source: &str, fields: &str, more: &str) -> Pivot {
    let json = pivot_json(source, fields, more);
    from_json(&json).unwrap_or_else(|error| panic!("{error:?}: {json}"))
}

/// One field for each of the four columns.
fn pivot_over_cells() -> Pivot {
    let fields = ["B", "C", "D", "E"].map(|column| {
        format!(
            r#"{{"id":"{column}","source":{{"sheetColumn":{{"sheetId":"s1","column":"{column}"}}}}}}"#
        )
    });
    pivot(
        CELLS,
        &fields.join(","),
        r#""filters":[],"axes":{"reportFilters":[],"rows":["B","C"],"columns":["D"]},"values":[{"id":"v1","order":0,"source":{"field":{"fieldId":"E","aggregation":"sum"}}}]"#,
    )
}

/// What the pivot reads, each field's place among the columns of the source (in the sheet
/// if that is broken), and where it starts.
fn shown(pivot: &Pivot) -> String {
    let (source, first_column) = if let PivotSource::Cells(cells) = &pivot.source {
        let (first, last) = (cells.area.first(), cells.area.last());
        let written = format!(
            "{} {}..{} {}..{}",
            cells.sheet_id.as_str(),
            first.row.index(),
            last.row.index(),
            first.col.index(),
            last.col.index()
        );
        (written, first.col.index())
    } else {
        (to_json(&pivot.source), 0)
    };

    let places = pivot.fields.as_slice().iter().map(|field| {
        if let PivotFieldSource::CellsColumn(own) = &field.source {
            (own.column.index() - first_column).to_string()
        } else {
            "-".to_owned()
        }
    });
    let start = &pivot.start_cell;

    format!(
        "{source} [{}] {} {},{}",
        places.collect::<Vec<_>>().join(" "),
        start.sheet_id.as_str(),
        start.cell.row.index(),
        start.cell.col.index()
    )
}

fn shown_after(moved: &MovedCells<'_>) -> String {
    let before = pivot_over_cells();
    let followed = before.after_move(&ObjectScope::Workbook, moved);
    let after = if let AfterMove::Changed { on_own_sheet, .. } = followed {
        on_own_sheet.unwrap()
    } else {
        before
    };

    assert_eq!(after.problem(), None, "{moved:?}");
    shown(&after)
}

fn lines(axis: Axis, first: u32, last: u32) -> Lines {
    Lines::between(axis, first, last).unwrap()
}

fn move_line(axis: Axis, from: u32, to: u32) -> LineShift {
    LineShift::Move(LineMove::new(lines(axis, from, from), to).unwrap())
}

#[test]
fn fields_and_start_cell_follow_rows_and_columns() {
    let sheet = SheetId::new("s1").unwrap();

    for (shift, expected) in [
        (
            LineShift::Insert(lines(Axis::Column, 2, 3)),
            "s1 2..8 1..6 [0 3 4 5] s1 1,9",
        ),
        (
            LineShift::Insert(lines(Axis::Row, 0, 0)),
            "s1 3..9 1..4 [0 1 2 3] s1 2,7",
        ),
        (
            LineShift::Remove(lines(Axis::Column, 2, 2)),
            "s1 2..8 1..3 [0 - 1 2] s1 1,6",
        ),
        (
            LineShift::Remove(lines(Axis::Column, 1, 4)),
            r#"{"broken":true} [1 2 3 4] s1 1,3"#,
        ),
        // The next column takes the place of the start cell.
        (
            LineShift::Remove(lines(Axis::Column, 6, 9)),
            "s1 2..8 1..4 [0 1 2 3] s1 1,6",
        ),
        (
            move_line(Axis::Column, 2, 3),
            "s1 2..8 1..4 [0 2 1 3] s1 1,7",
        ),
    ] {
        let moved = MovedCells::on_sheet(&sheet, Shift::Lines(shift));
        assert_eq!(shown_after(&moved), expected, "{shift:?}");
    }
}

/// Recorded in Excel 16.0 (build 20625), but for the one that says so.
#[test]
fn a_source_and_a_pivot_move_as_in_excel() {
    let (own, other) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let on_sheet = |shift| MovedCells::on_sheet(&own, Shift::Lines(shift));
    let cut = |first, last| Cut::new(Area::new(first, last), cell(20, 0)).unwrap();
    let source = cut(cell(2, 1), cell(8, 4));
    let column_to_i = |column| {
        let cells = Area::new(cell(2, column), cell(8, column));
        MovedCells::on_sheet(&own, Shift::Cut(Cut::new(cells, cell(2, 8)).unwrap()))
    };

    for (moved, expected) in [
        // A column or row that is moved to the edge of the source leaves it.
        (
            on_sheet(move_line(Axis::Column, 4, 1)),
            "s1 2..8 2..4 [0 1 2 -] s1 1,7",
        ),
        (
            on_sheet(move_line(Axis::Row, 4, 8)),
            "s1 2..7 1..4 [0 1 2 3] s1 1,7",
        ),
        (
            on_sheet(move_line(Axis::Row, 6, 0)),
            "s1 3..8 1..4 [0 1 2 3] s1 2,7",
        ),
        (
            MovedCells::on_sheet(&own, Shift::Cut(source)),
            "s1 20..26 0..3 [0 1 2 3] s1 1,7",
        ),
        // Excel then reads wrong cells of the old sheet.
        (
            MovedCells::cut(&own, &other, source),
            "s2 20..26 0..3 [0 1 2 3] s1 1,7",
        ),
        // The source follows its corner cells, and the last field its column.
        (column_to_i(4), "s1 2..8 1..8 [0 1 2 7] s1 1,7"),
        // The source stays, and its second column is empty now.
        (column_to_i(2), "s1 2..8 1..4 [0 1 2 3] s1 1,7"),
        (
            MovedCells::cut(&own, &other, cut(cell(2, 2), cell(8, 2))),
            "s1 2..8 1..4 [0 1 2 3] s1 1,7",
        ),
        (
            MovedCells::cut(&own, &other, cut(cell(1, 7), cell(5, 9))),
            "s1 2..8 1..4 [0 1 2 3] s2 20,0",
        ),
    ] {
        assert_eq!(shown_after(&moved), expected, "{moved:?}");
    }
}

#[test]
fn a_pivot_goes_with_its_sheet_and_loses_a_source_that_goes() {
    let tabs_of = |sheets: &[&str]| Document::with_sheets(sheets).tabs().clone();
    let on_s2 = pivot_over_cells_from("s2");

    let both = on_s2.without_missing_sheets(&tabs_of(&["s1", "s2"]));
    assert_eq!(both, WithoutMissingSheets::Same);

    let without_own = on_s2.without_missing_sheets(&tabs_of(&["s1"]));
    let own_sheet_id = SheetId::new("s2").unwrap();
    assert_eq!(
        without_own,
        WithoutMissingSheets::OnMissingSheet {
            sheet_id: own_sheet_id,
            left: None
        }
    );

    let without_source = on_s2.without_missing_sheets(&tabs_of(&["s2"]));
    let WithoutMissingSheets::Changed(broken) = without_source else {
        panic!("{without_source:?}");
    };
    assert_eq!(shown(&broken), r#"{"broken":true} [1 2 3 4] s2 1,7"#);
    assert_eq!(broken.problem(), None);
}

/// It reads `s1` as before, and starts on another sheet.
fn pivot_over_cells_from(sheet: &str) -> Pivot {
    let mut pivot = pivot_over_cells();
    pivot.start_cell.sheet_id = SheetId::new(sheet).unwrap();
    pivot
}

#[test]
fn everything_a_pivot_can_say_is_written_as_it_was_read() {
    let fields = [
        r#"{"id":"day","source":{"columnId":"Day"},"sort":{"descending":true,"byValue":{"valueId":"v2","otherAxisItem":["x",2024]}}}"#,
        r#"{"id":"half","source":{"group":{"fieldId":"day","grouping":{"numbers":{"width":0.5}}}}}"#,
        r#"{"id":"lost","source":{"missingColumn":true}}"#,
        r#"{"id":"margin","source":{"calculation":{"name":"Margin","formula":"=Net/Gross"}}}"#,
        r#"{"id":"part","source":{"group":{"fieldId":"region","grouping":{"items":[{"name":"South","items":["a","b"]}]}}}}"#,
        r#"{"id":"region","source":{"columnId":"Region"},"caption":"Unit\nPrice","sort":{},"itemOrder":["b"],"itemNames":[{"item":null,"name":"none"}],"collapsedItems":{"allBut":["b"]},"layout":{"form":"outline","subtotals":"automatic","repeatsLabels":false,"pageBreakAfterItems":true}}"#,
        r#"{"id":"week","source":{"group":{"fieldId":"day","grouping":{"dates":{"part":"day","dayCount":7,"start":45000}}}}}"#,
    ];
    let filters = [
        r#"{"fieldId":"day","keptDates":{"first":45000,"last":45000}}"#,
        r#"{"fieldId":"half","byValue":{"valueId":"v1","condition":{"notBetween":{"from":-1,"to":2}}}}"#,
        r#"{"fieldId":"part","byValue":{"valueId":"v1","condition":{"largest":{"amount":10,"unit":"percent"}}}}"#,
        r#"{"fieldId":"region","keptItems":[null,true,1.5,"North"]}"#,
        r#"{"fieldId":"week","byLabel":{"between":{"from":"a","to":3}}}"#,
    ];
    // The report filters keep their order, which isn't that of their ids.
    let more = format!(
        r#""filters":[{}],"axes":{{"reportFilters":["half","day"],"rows":["region","week"],"columns":["part"]}},"values":[{{"id":"v2","order":-1,"source":{{"field":{{"fieldId":"margin","aggregation":"sum","shownAs":{{"percentOf":{{"fieldId":"region","comparedWith":{{"item":{{"value":null}}}}}}}}}}}},"caption":"M","numberFormat":"0%"}},{{"id":"v1","order":0,"source":{{"field":{{"fieldId":"region","aggregation":"populationVariance","shownAs":{{"index":true}}}}}}}}],"form":"tabular","subtotals":"none","indent":0,"valuesOnRows":true,"valuesPosition":0,"hidesGrandTotalRow":true,"errorText":"","style":{{"bandedRows":true}}"#,
        filters.join(",")
    );
    let json = pivot_json(r#"{"tableId":"t1"}"#, &fields.join(","), &more);

    let read: Pivot = from_json(&json).unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(to_json(&read), json);
    assert_eq!(read.problem(), None);
}

const TABLE: &str = r#"{"tableId":"t1"}"#;
const FIRST: &str = r#"{"id":"first","source":{"columnId":"a"}}"#;
const SECOND: &str = r#"{"id":"second","source":{"columnId":"b"}}"#;
const GROUP: &str =
    r#"{"id":"group","source":{"group":{"fieldId":"first","grouping":{"numbers":{"width":1}}}}}"#;
const GROUP_OF_GROUP: &str =
    r#"{"id":"again","source":{"group":{"fieldId":"group","grouping":{"numbers":{"width":1}}}}}"#;
const CALCULATED: &str = r#"{"id":"sum","source":{"calculation":{"name":"M","formula":"=1"}}}"#;
const PAST_THE_END: &str =
    r#"{"id":"past","source":{"sheetColumn":{"sheetId":"s1","column":"F"}}}"#;
const ON_OTHER_SHEET: &str =
    r#"{"id":"other","source":{"sheetColumn":{"sheetId":"s2","column":"C"}}}"#;

fn id(text: &str) -> PivotFieldId {
    PivotFieldId::new(text).unwrap()
}

type Texts<'t> = &'t [&'t str];

#[derive(Default)]
struct More<'t> {
    filters: &'t str,
    report_filters: &'t str,
    rows: &'t str,
    columns: &'t str,
    values: &'t str,
}

fn problem_of(source: &str, fields: &[&str], more: &More<'_>) -> Option<PivotProblem> {
    let More {
        filters,
        report_filters,
        rows,
        columns,
        values,
    } = more;
    let more = format!(
        r#""filters":[{filters}],"axes":{{"reportFilters":[{report_filters}],"rows":[{rows}],"columns":[{columns}]}},"values":[{values}]"#
    );
    pivot(source, &fields.join(","), &more).problem()
}

#[test]
fn a_pivot_with_fields_it_can_not_place_says_why() {
    use PivotProblem::{
        ColumnNotInSource, DatesReversed, FieldNotFound, FieldPlacedTwice, WrongKindOfField,
    };

    let nothing = More::default();
    let rows = |rows| More {
        rows,
        ..More::default()
    };
    let reversed = More {
        filters: r#"{"fieldId":"first","keptDates":{"first":2,"last":1}}"#,
        ..More::default()
    };
    let everywhere = More {
        report_filters: r#""second""#,
        rows: r#""first""#,
        columns: r#""group""#,
        ..More::default()
    };
    let on_two_axes = More {
        report_filters: r#""first""#,
        columns: r#""first""#,
        ..More::default()
    };
    let cases: [(_, Texts<'_>, _, _); 11] = [
        (TABLE, &[FIRST, SECOND, GROUP], &everywhere, None),
        (
            TABLE,
            &[FIRST],
            &rows(r#""first","second""#),
            Some(FieldNotFound(id("second"))),
        ),
        (TABLE, &[GROUP], &nothing, Some(FieldNotFound(id("first")))),
        (
            TABLE,
            &[FIRST],
            &on_two_axes,
            Some(FieldPlacedTwice(id("first"))),
        ),
        (
            TABLE,
            &[CALCULATED],
            &rows(r#""sum""#),
            Some(WrongKindOfField(id("sum"))),
        ),
        (
            TABLE,
            &[FIRST, GROUP, GROUP_OF_GROUP],
            &nothing,
            Some(WrongKindOfField(id("group"))),
        ),
        (
            CELLS,
            &[FIRST],
            &nothing,
            Some(ColumnNotInSource(id("first"))),
        ),
        (
            CELLS,
            &[PAST_THE_END],
            &nothing,
            Some(ColumnNotInSource(id("past"))),
        ),
        (
            CELLS,
            &[ON_OTHER_SHEET],
            &nothing,
            Some(ColumnNotInSource(id("other"))),
        ),
        (TABLE, &[FIRST], &reversed, Some(DatesReversed(id("first")))),
        (TABLE, &[], &reversed, Some(FieldNotFound(id("first")))),
    ];

    for (source, fields, more, expected) in cases {
        assert_eq!(problem_of(source, fields, more), expected, "{fields:?}");
    }
}

#[test]
fn an_id_stands_for_one_field_and_one_value() {
    let value = r#"{"id":"v1","order":0,"source":{"measureId":"m1"}}"#;
    let json = |fields: &str, values: &str| {
        let more = format!(
            r#""filters":[],"axes":{{"reportFilters":[],"rows":[],"columns":[]}},"values":[{values}]"#
        );
        pivot_json(r#"{"modelTableId":"t1"}"#, fields, &more)
    };
    let calculated_twice = format!("{CALCULATED},{CALCULATED}");
    let value_twice = format!("{value},{value}");

    assert!(from_json::<Pivot>(&json(CALCULATED, value)).is_ok());
    assert!(from_json::<Pivot>(&json(&calculated_twice, value)).is_err());
    assert!(from_json::<Pivot>(&json(CALCULATED, &value_twice)).is_err());
}

#[test]
fn a_pivot_with_values_it_can_not_calculate_says_why() {
    use PivotProblem::{FieldNotFound, MeasureWithoutModel, ValueNotFound, WrongKindOfField};

    let model = r#"{"modelTableId":"t1"}"#;
    let measure = r#"{"id":"v1","order":0,"source":{"measureId":"m1"}}"#;
    let sum = |field: &str| {
        format!(
            r#"{{"id":"v1","order":0,"source":{{"field":{{"fieldId":"{field}","aggregation":"sum"}}}}}}"#
        )
    };
    let running = r#"{"id":"v1","order":0,"source":{"field":{"fieldId":"first","aggregation":"sum","shownAs":{"runningTotal":"sum"}}}}"#;
    let sorted = r#"{"id":"sorted","source":{"columnId":"c"},"sort":{"byValue":{"valueId":"v2"}}}"#;
    let other_value = PivotValueId::new("v2").unwrap();

    let cases: [(_, Texts<'_>, &str, _); 7] = [
        (TABLE, &[CALCULATED], &sum("sum"), None),
        (
            TABLE,
            &[FIRST],
            &sum("gone"),
            Some(FieldNotFound(id("gone"))),
        ),
        (
            TABLE,
            &[FIRST, CALCULATED],
            running,
            Some(WrongKindOfField(id("sum"))),
        ),
        (
            TABLE,
            &[FIRST, sorted],
            &sum("first"),
            Some(ValueNotFound(other_value)),
        ),
        (TABLE, &[], measure, Some(MeasureWithoutModel)),
        (CELLS, &[], measure, Some(MeasureWithoutModel)),
        (model, &[], measure, None),
    ];

    for (source, fields, values, expected) in cases {
        let more = More {
            values,
            ..More::default()
        };
        assert_eq!(problem_of(source, fields, &more), expected, "{values}");
    }
}
