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

use super::{Sparkline, SparklineGroup, Sparklines};
use crate::address::cell_reference::CellReference;
use crate::address::cell_reference::ReferencedAreas;
use crate::address::sheet_area::SheetArea;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChange;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::on_demand_object::OnDemandObject;
use crate::document::Document;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::record::{from_json, to_json};
use crate::table::sorted_rows::RowOrder;
use crate::table::sorted_rows::SortedRows;

/// Row numbers as Excel shows them.
fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row - 1).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

/// A sparkline in column B of row `at` that reads `A:C` of row `source`.
fn sparkline(at: u32, source: u32) -> Sparkline {
    let read = SheetArea {
        sheet_id: SheetId::new("source").unwrap(),
        area: Area::new(cell(source, 0), cell(source, 2)),
    };

    Sparkline {
        cell: cell(at, 1),
        source: CellReference::Areas(ReferencedAreas::new(vec![Some(read)]).unwrap()),
    }
}

fn group(sparklines: Vec<Sparkline>) -> SparklineGroup {
    let settings = concat!(
        r#"{"id":"g1","sparklineType":"line","minimum":{"sameForAll":true},"sparklines":"#,
        r#"[{"cell":"A1","source":{"name":"Totals"}}]}"#
    );

    SparklineGroup {
        sparklines: Sparklines::new(sparklines).unwrap(),
        ..from_json(settings).unwrap()
    }
}

/// `"5:9 6:2 7:-"`: the rows of the sparklines and of their sources.
fn show(group: Option<&SparklineGroup>) -> String {
    let Some(shown) = group else {
        return String::from("gone");
    };

    let pairs = shown.sparklines.as_slice().iter().map(|pair| {
        let CellReference::Areas(areas) = &pair.source else {
            panic!("a name")
        };
        let source = match &areas.as_slice()[0] {
            Some(read) => (read.area.first().row.index() + 1).to_string(),
            None => String::from("-"),
        };

        format!("{}:{source}", pair.cell.row.index() + 1)
    });

    pairs.collect::<Vec<_>>().join(" ")
}

fn rows(first: u32, last: u32) -> Lines {
    Lines::between(Axis::Row, first - 1, last - 1).unwrap()
}

fn after(before: &SparklineGroup, edited_sheet: &str, shift: LineShift) -> String {
    let edited = SheetId::new(edited_sheet).unwrap();
    let scope = ObjectScope::Sheet(SheetId::new("group").unwrap());

    match before.after_move(&scope, &MovedCells::on_sheet(&edited, Shift::Lines(shift))) {
        AfterMove::Same => String::from("same"),
        AfterMove::Changed { on_own_sheet, .. } => show(on_own_sheet.as_ref()),
        AfterMove::Refused(refusal) => format!("{refusal:?}"),
    }
}

/// Recorded in Excel 16.
#[test]
fn rows_inserted_inside_a_group_fill_it_down_as_in_excel() {
    let in_order = group((5..=14).map(|row| sparkline(row, row)).collect());
    let filled = "5:5 6:6 7:7 8:8 9:9 10:8 11:9 12:10 13:11 14:12 15:13 16:14";
    assert_eq!(
        after(&in_order, "group", LineShift::Insert(rows(8, 9))),
        filled
    );

    let pairs = [(5, 9), (6, 2), (7, 3), (8, 4), (9, 5)];
    let mixed = group(pairs.map(|(at, source)| sparkline(at, source)).to_vec());
    let cases = [
        ((7, 8), "5:9 6:2 7:3 8:4 9:3 10:4 11:5"),
        ((6, 6), "5:9 6:10 7:2 8:3 9:4 10:5"),
        ((5, 6), "7:9 8:2 9:3 10:4 11:5"),
        // Below the group.
        ((10, 11), "same"),
    ];

    for ((first, last), expected) in cases {
        let inserted = LineShift::Insert(rows(first, last));
        assert_eq!(after(&mixed, "group", inserted), expected, "{first}:{last}");
    }
}

/// Recorded in Excel 16 with Insert Cut Cells. Rows inserted that way get none.
#[test]
fn sparklines_follow_moved_rows_as_in_excel() {
    let on_own_sheet = |row: u32| Sparkline {
        source: CellReference::Areas(
            ReferencedAreas::new(vec![Some(SheetArea {
                sheet_id: SheetId::new("group").unwrap(),
                area: Area::new(cell(row, 3), cell(row, 5)),
            })])
            .unwrap(),
        ),
        ..sparkline(row, row)
    };
    let group = group((5..=14).map(on_own_sheet).collect());
    let moved = |first: u32, last: u32, to: u32| {
        let moved = LineMove::new(rows(first, last), to - 1).unwrap();
        after(&group, "group", LineShift::Move(moved))
    };

    assert_eq!(
        moved(7, 8, 28),
        "5:5 6:6 7:7 8:8 9:9 10:10 11:11 12:12 28:28 29:29"
    );
    assert_eq!(
        moved(30, 31, 8),
        "5:5 6:6 7:7 10:10 11:11 12:12 13:13 14:14 15:15 16:16"
    );
}

#[test]
fn a_fill_that_would_be_too_large_is_refused() {
    let beside = |row: u32| Sparkline {
        cell: cell(row, 2),
        ..sparkline(row, row)
    };
    let two_columns = group(vec![sparkline(5, 5), beside(5), sparkline(6, 6), beside(6)]);

    // Two columns: 4 sparklines and 2 × 524,287 more are 2 above the limit.
    let inserted = LineShift::Insert(rows(6, 5 + 524_287));
    assert_eq!(after(&two_columns, "group", inserted), "TooManyAreas");
}

/// Recorded in Excel 16.
#[test]
fn sources_follow_their_rows_as_in_excel() {
    let group = group((5..=14).map(|row| sparkline(row, row)).collect());
    let inserted = LineShift::Insert(rows(8, 9));
    let removed = LineShift::Remove(rows(8, 9));

    assert_eq!(
        after(&group, "source", inserted),
        "5:5 6:6 7:7 8:10 9:11 10:12 11:13 12:14 13:15 14:16"
    );
    assert_eq!(
        after(&group, "source", removed),
        "5:5 6:6 7:7 8:- 9:- 10:8 11:9 12:10 13:11 14:12"
    );
    assert_eq!(after(&group, "other", removed), "same");
}

#[test]
fn a_sort_leaves_a_group_where_it_is_as_in_excel() {
    let group = group((5..=7).map(|row| sparkline(row, row)).collect());
    let sheet_id = SheetId::new("group").unwrap();
    let area = Area::new(cell(5, 0), cell(7, 3));
    let order = RowOrder::from_permutation(vec![2, 0, 1]).unwrap();
    let sorted = SortedRows::new(area, &order).unwrap();

    let moved = MovedCells::sort(&sheet_id, &sorted);
    let after = group.after_move(&ObjectScope::Sheet(sheet_id.clone()), &moved);

    assert_eq!(after, AfterMove::Same);
}

#[test]
fn a_group_loses_the_sparklines_of_deleted_rows() {
    let group = group((5..=7).map(|row| sparkline(row, row)).collect());

    assert_eq!(
        after(&group, "group", LineShift::Remove(rows(6, 6))),
        "5:5 6:7"
    );
    assert_eq!(
        after(&group, "group", LineShift::Remove(rows(5, 7))),
        "gone"
    );
}

#[test]
fn a_group_cut_in_two_is_one_again_when_the_cut_is_undone() {
    let whole = group((5..=8).map(|row| sparkline(row, row)).collect());
    let [own, target] = ["group", "target"].map(|id| SheetId::new(id).unwrap());
    let cut = Cut::new(Area::new(cell(5, 1), cell(6, 1)), cell(5, 1)).unwrap();
    let moved = MovedCells::cut(&own, &target, cut);

    let AfterMove::Changed {
        on_own_sheet: Some(rest),
        on_target_sheet: Some(part),
    } = whole.after_move(&ObjectScope::Sheet(own.clone()), &moved)
    else {
        panic!("the group wasn't cut")
    };

    assert_eq!(show(Some(&rest)), "7:7 8:8");
    assert_eq!(show(Some(&part)), "5:5 6:6");
    assert_eq!(part.joined_with(&rest), Some(whole));

    let other_type = SparklineGroup {
        is_axis_shown: true,
        ..rest
    };
    assert_eq!(part.joined_with(&other_type), None);
}

#[test]
fn a_cell_has_one_sparkline_at_most() {
    assert!(Sparklines::new(vec![sparkline(5, 1), sparkline(5, 2)]).is_none());
    assert!(Sparklines::new(Vec::new()).is_none());
}

#[test]
fn two_groups_never_share_a_cell_of_a_sheet() {
    let put = |id: &str, sheet_id: &str, row: u32| ObjectChange::Put {
        scope: ObjectScope::Sheet(SheetId::new(sheet_id).unwrap()),
        object: OnDemandObject::SparklineGroup(Box::new(SparklineGroup {
            id: ObjectId::new(id).unwrap(),
            ..group(vec![sparkline(row, 1), sparkline(row + 1, 1)])
        }))
        .into(),
    };
    let mut document = Document::with_sheets(&["s1", "s2"]);
    let mut refusal_of = |list| document.refusal_of(list);

    let placed = vec![put("a", "s1", 5), put("b", "s1", 7), put("a", "s2", 5)];
    assert_eq!(refusal_of(placed), None);
    let refused = refusal_of(vec![put("c", "s1", 6)]);
    assert!(
        matches!(refused, Some(ObjectRefusal::CellHasSparkline(_))),
        "{refused:?}"
    );

    // Together they can trade places.
    let traded = vec![put("a", "s1", 7), put("b", "s1", 5)];
    assert_eq!(refusal_of(traded), None);
}

#[test]
fn json_gives_back_the_same_group() {
    let group = group(vec![sparkline(6, 2), sparkline(5, 9)]);

    assert_eq!(from_json(&to_json(&group)), Ok(group));
}
