use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::NamedView;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::record::{from_json, to_json};

/// A view with filters that `filters` lists.
fn json(filters: &str) -> String {
    format!(r#"{{"id":"v1","name":"Open orders","filters":[{filters}]}}"#)
}

fn sheet_filter(columns: &[&str], sorted: &str) -> String {
    let conditions: Vec<_> = columns
        .iter()
        .map(|column| format!(r#"{{"column":"{column}","condition":{{"dynamic":"today"}}}}"#))
        .collect();
    format!(
        r#"{{"sheet":{{"conditions":[{}],"sortKeys":[{{"column":"{sorted}","by":{{"value":{{}}}},"isDescending":true}}]}}}}"#,
        conditions.join(",")
    )
}

const TABLE_FILTER: &str = concat!(
    r#"{"table":{"tableId":"t1","conditions":[{"columnId":"c2","condition":{"dynamic":"M1"}}],"#,
    r#""sortKeys":[{"columnId":"c1","by":{"fontColor":{}}}]}}"#
);

#[test]
fn a_view_reads_back_as_it_was_written() {
    for filters in [
        String::new(),
        sheet_filter(&["B", "D"], "A"),
        format!("{},{TABLE_FILTER}", sheet_filter(&["B"], "C")),
    ] {
        let written = json(&filters);
        let view: NamedView = from_json(&written).expect(&written);
        assert_eq!(from_json(&to_json(&view)), Ok(view), "{written}");
    }
}

#[test]
fn filters_of_the_same_cells_or_column_are_refused() {
    let sheet = sheet_filter(&["B"], "A");
    let twice = r#"{"columnId":"c1","condition":{"dynamic":"today"}}"#;
    for filters in [
        format!("{sheet},{sheet}"),
        format!("{TABLE_FILTER},{TABLE_FILTER}"),
        sheet_filter(&["B", "B"], "A"),
        sheet_filter(&["D", "B"], "A"),
        format!(r#"{{"table":{{"tableId":"t1","conditions":[{twice},{twice}]}}}}"#),
        String::from(r#"{"table":{"conditions":[]}}"#),
        String::from("{}"),
    ] {
        assert!(
            from_json::<NamedView>(&json(&filters)).is_err(),
            "{filters}"
        );
    }
}

/// The columns of the sheet's conditions and its first sort key after `shift` on
/// the view's own sheet; `None` when the view stays as it is.
fn followed(shift: Shift) -> Option<String> {
    let filters = format!("{},{TABLE_FILTER}", sheet_filter(&["B", "D"], "D"));
    let view: NamedView = from_json(&json(&filters)).unwrap();
    let sheet_id = SheetId::new("s1").unwrap();
    let scope = ObjectScope::Sheet(sheet_id.clone());
    let moved = MovedCells::on_sheet(&sheet_id, shift);

    match view.after_move(&scope, &moved) {
        AfterMove::Same => None,
        AfterMove::Changed {
            on_own_sheet: Some(after),
            on_target_sheet: None,
        } => {
            let written = to_json(&after);
            assert!(written.contains(TABLE_FILTER), "{written}");
            let columns = written.split(r#""column":""#).skip(1);
            Some(columns.filter_map(|rest| rest.get(..1)).collect())
        }
        other @ (AfterMove::Changed { .. } | AfterMove::Refused(_)) => panic!("{other:?}"),
    }
}

#[test]
fn conditions_follow_the_columns_of_the_sheet_only() {
    let one = |axis, line| Lines::new(axis, line, 1).unwrap();
    let insert = |axis, line| Shift::Lines(LineShift::Insert(one(axis, line)));
    let remove = |axis, line| Shift::Lines(LineShift::Remove(one(axis, line)));
    let at = |column| CellPos {
        row: Row::new(0).unwrap(),
        col: Col::new(column).unwrap(),
    };
    let first_rows = sheetwrite_base::place::Area::new(at(0), at(3));

    assert_eq!(followed(insert(Axis::Column, 2)).as_deref(), Some("BEE"));
    assert_eq!(followed(remove(Axis::Column, 1)).as_deref(), Some("CC"));
    assert_eq!(followed(remove(Axis::Column, 3)).as_deref(), Some("B"));
    assert_eq!(followed(insert(Axis::Column, 9)), None);
    assert_eq!(followed(insert(Axis::Row, 0)), None);
    assert_eq!(followed(remove(Axis::Row, 0)), None);
    assert_eq!(
        followed(Shift::Cut(Cut::new(first_rows, at(7)).unwrap())),
        None
    );
}
