use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::{
    Pivot, PivotFieldId, PivotFieldSource, PivotItemChoice, PivotItems, PivotProblem, PivotSource,
    PivotValueIndex,
};
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::Document;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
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
fn pivot_json(source: &str, fields: &str, placed: &str) -> String {
    format!(
        r#"{{"id":"p1","name":"Sales","source":{source},"startCell":{{"sheetId":"s1","cell":"H2"}},"fields":[{fields}],{placed}}}"#
    )
}

fn pivot(source: &str, fields: &str, placed: &str) -> Pivot {
    let json = pivot_json(source, fields, placed);
    from_json(&json).unwrap_or_else(|error| panic!("{error:?}: {json}"))
}

/// One field for each of the four columns.
fn pivot_over_cells() -> Pivot {
    let fields = [0, 1, 2, 3]
        .map(|offset| format!(r#"{{"id":{offset},"source":{{"columnOffset":{offset}}}}}"#));
    pivot(
        CELLS,
        &fields.join(","),
        r#""rows":[0,1],"columns":[2],"values":[{"source":{"field":{"fieldId":3,"aggregation":"sum"}}}]"#,
    )
}

/// What the pivot reads, the offset of each field, and where it starts.
fn shown(pivot: &Pivot) -> String {
    let source = if let PivotSource::Cells(cells) = &pivot.source {
        let (first, last) = (cells.area.first(), cells.area.last());
        format!(
            "{} {}..{} {}..{}",
            cells.sheet_id.as_str(),
            first.row.index(),
            last.row.index(),
            first.col.index(),
            last.col.index()
        )
    } else {
        to_json(&pivot.source)
    };

    let offsets = pivot.fields.as_slice().iter().map(|field| {
        if let PivotFieldSource::CellsColumn(offset) = &field.source {
            offset.get().to_string()
        } else {
            "-".to_owned()
        }
    });
    let start = &pivot.start_cell;

    format!(
        "{source} [{}] {} {},{}",
        offsets.collect::<Vec<_>>().join(" "),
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
            r#"{"broken":true} [0 1 2 3] s1 1,3"#,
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
        // The source stays, and its second column is empty now.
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
    assert_eq!(shown(&broken), r#"{"broken":true} [0 1 2 3] s2 1,7"#);
    assert_eq!(broken.problem(), None);
}

/// It reads `s1` as before, and starts on another sheet.
fn pivot_over_cells_from(sheet: &str) -> Pivot {
    let mut pivot = pivot_over_cells();
    pivot.start_cell.sheet_id = SheetId::new(sheet).unwrap();
    pivot
}

#[test]
fn everything_a_field_can_say_is_written_as_it_was_read() {
    let fields = [
        r#"{"id":0,"source":{"columnId":"Region"},"caption":"Unit\nPrice","keptItems":{"only":[null,true,1.5,"North"]},"sort":{},"itemOrder":["b"],"itemNames":[{"item":null,"name":"none"}],"collapsedItems":{"allBut":["b"]},"layout":{"form":"outline","subtotals":"automatic","repeatsLabels":false,"pageBreakAfterItems":true}}"#,
        r#"{"id":7,"source":{"columnId":"Day"},"keptDates":{"first":45000,"last":45000},"sort":{"descending":true,"byValue":{"valueIndex":1,"otherAxisItem":["x",2024]}}}"#,
        r#"{"id":8,"source":{"group":{"fieldId":7,"grouping":{"dates":{"part":"day","dayCount":7,"start":45000}}}},"labelFilter":{"between":{"from":"a","to":3}}}"#,
        r#"{"id":9,"source":{"group":{"fieldId":0,"grouping":{"items":[{"name":"South","items":["a","b"]}]}}},"valueFilter":{"valueIndex":0,"condition":{"largest":{"amount":10,"unit":"percent"}}}}"#,
        r#"{"id":10,"source":{"group":{"fieldId":7,"grouping":{"numbers":{"width":0.5}}}},"valueFilter":{"valueIndex":0,"condition":{"notBetween":{"from":-1,"to":2}}}}"#,
        r#"{"id":11,"source":{"calculation":{"name":"Margin","formula":"=Net/Gross"}}}"#,
        r#"{"id":12,"source":{"missingColumn":true}}"#,
    ];
    let placed = r#""rows":[0,8],"columns":[9],"values":[{"source":{"field":{"fieldId":11,"aggregation":"sum","shownAs":{"percentOf":{"fieldId":0,"comparedWith":{"item":{"value":null}}}}}},"caption":"M","numberFormat":"0%"},{"source":{"field":{"fieldId":0,"aggregation":"populationVariance","shownAs":{"index":true}}}}],"layout":{"form":"tabular","subtotals":"none","indent":0,"valuesOnRows":true,"valuesPosition":0,"hidesGrandTotalRow":true,"errorText":""},"style":{"bandedRows":true}"#;
    let json = pivot_json(r#"{"tableId":"t1"}"#, &fields.join(","), placed);

    let read: Pivot = from_json(&json).unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(to_json(&read), json);
    assert_eq!(read.problem(), None);
}

/// Excel also refuses a filter without any item.
#[test]
fn a_choice_names_only_some_items_or_all_but_some() {
    let too_many = vec!["0"; PivotItems::COUNT_MAX + 1].join(",");
    for (choice, is_valid) in [
        (r#"{"only":["a",null]}"#, true),
        (r#"{"allBut":["a"]}"#, true),
        (r#"{"allBut":[]}"#, true),
        (r#"{"only":[]}"#, false),
        (r#"["a"]"#, false),
        (r#"{"only":["a"],"allBut":["b"]}"#, false),
        (&format!(r#"{{"only":[{too_many}]}}"#), false),
        (&format!(r#"{{"allBut":[{too_many}]}}"#), false),
    ] {
        let read = from_json::<PivotItemChoice>(choice);
        assert_eq!(read.is_ok(), is_valid, "{choice:.40}");
    }
}

const TABLE: &str = r#"{"tableId":"t1"}"#;
const FIRST: &str = r#"{"id":1,"source":{"columnId":"a"}}"#;
const SECOND: &str = r#"{"id":2,"source":{"columnId":"b"}}"#;
const GROUP: &str =
    r#"{"id":3,"source":{"group":{"fieldId":1,"grouping":{"numbers":{"width":1}}}}}"#;
const GROUP_OF_GROUP: &str =
    r#"{"id":4,"source":{"group":{"fieldId":3,"grouping":{"numbers":{"width":1}}}}}"#;
const CALCULATED: &str = r#"{"id":5,"source":{"calculation":{"name":"M","formula":"=1"}}}"#;

fn id(number: u16) -> PivotFieldId {
    PivotFieldId::new(number).unwrap()
}

type Texts<'t> = &'t [&'t str];

fn problem_of(
    source: &str,
    fields: &[&str],
    axes: [&str; 2],
    values: &str,
) -> Option<PivotProblem> {
    let [rows, columns] = axes;
    let placed = format!(r#""rows":[{rows}],"columns":[{columns}],"values":[{values}]"#);
    pivot(source, &fields.join(","), &placed).problem()
}

#[test]
fn a_pivot_with_fields_it_can_not_place_says_why() {
    use PivotProblem::{
        ColumnNotInSource, DatesReversed, FieldIdTaken, FieldNotFound, FieldPlacedTwice,
        WrongKindOfField,
    };

    let past_the_end = r#"{"id":6,"source":{"columnOffset":4}}"#;
    let reversed = r#"{"id":8,"source":{"columnId":"c"},"keptDates":{"first":2,"last":1}}"#;
    let cases: [(_, Texts<'_>, _, _); 10] = [
        (TABLE, &[FIRST, SECOND, GROUP], ["1,3", "2"], None),
        (TABLE, &[FIRST, FIRST], ["", ""], Some(FieldIdTaken(id(1)))),
        (TABLE, &[FIRST], ["1,2", ""], Some(FieldNotFound(id(2)))),
        (TABLE, &[GROUP], ["", ""], Some(FieldNotFound(id(1)))),
        (TABLE, &[FIRST], ["1", "1"], Some(FieldPlacedTwice(id(1)))),
        (
            TABLE,
            &[CALCULATED],
            ["5", ""],
            Some(WrongKindOfField(id(5))),
        ),
        (
            TABLE,
            &[FIRST, GROUP, GROUP_OF_GROUP],
            ["", ""],
            Some(WrongKindOfField(id(3))),
        ),
        (CELLS, &[FIRST], ["", ""], Some(ColumnNotInSource(id(1)))),
        (
            CELLS,
            &[past_the_end],
            ["", ""],
            Some(ColumnNotInSource(id(6))),
        ),
        (TABLE, &[reversed], ["", ""], Some(DatesReversed(id(8)))),
    ];

    for (source, fields, axes, expected) in cases {
        assert_eq!(problem_of(source, fields, axes, ""), expected, "{fields:?}");
    }
}

#[test]
fn a_pivot_with_values_it_can_not_calculate_says_why() {
    use PivotProblem::{FieldNotFound, MeasureWithoutModel, ValueNotFound, WrongKindOfField};

    let model = r#"{"modelTableId":"t1"}"#;
    let measure = r#"{"source":{"measureId":"m1"}}"#;
    let sum = |field: u16| {
        format!(r#"{{"source":{{"field":{{"fieldId":{field},"aggregation":"sum"}}}}}}"#)
    };
    let running =
        r#"{"source":{"field":{"fieldId":1,"aggregation":"sum","shownAs":{"runningTotal":5}}}}"#;
    let sorted = r#"{"id":7,"source":{"columnId":"c"},"sort":{"byValue":{"valueIndex":1}}}"#;
    let second_value = PivotValueIndex::new(1).unwrap();

    let cases: [(_, Texts<'_>, &str, _); 7] = [
        (TABLE, &[CALCULATED], &sum(5), None),
        (TABLE, &[FIRST], &sum(9), Some(FieldNotFound(id(9)))),
        (
            TABLE,
            &[FIRST, CALCULATED],
            running,
            Some(WrongKindOfField(id(5))),
        ),
        (
            TABLE,
            &[FIRST, sorted],
            &sum(1),
            Some(ValueNotFound(second_value)),
        ),
        (TABLE, &[], measure, Some(MeasureWithoutModel)),
        (CELLS, &[], measure, Some(MeasureWithoutModel)),
        (model, &[], measure, None),
    ];

    for (source, fields, values, expected) in cases {
        assert_eq!(
            problem_of(source, fields, ["", ""], values),
            expected,
            "{values}"
        );
    }
}
