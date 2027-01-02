use super::{DashboardBox, DashboardItem};
use crate::document::Document;
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::{ObjectChange, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::record::{from_json, to_json};
use crate::tabs::SheetKind;

fn item_json(id: &str, place: [u32; 4], content: &str) -> String {
    let [column, row, column_count, row_count] = place;
    format!(
        r#"{{"id":"{id}","box":{{"column":{column},"row":{row},"columnCount":{column_count},"rowCount":{row_count}}},"content":{content}}}"#
    )
}

#[test]
fn each_content_is_written_as_it_was_read() {
    for content in [
        r#"{"pivotId":"p1"}"#,
        r#"{"chartId":"c1"}"#,
        r#"{"slicer":{"column":{"tableId":"t1","columnId":"Region"},"keptValues":{"only":["East"]},"itemsWithoutData":"shown"}}"#,
        r#"{"measure":{"measureId":"m1","title":"Net","numberFormat":"0.0"}}"#,
    ] {
        let json = item_json("i1", [0, 0, 12, 64], content);
        let read: DashboardItem = from_json(&json).unwrap();
        assert_eq!(to_json(&read), json);
    }
}

#[test]
fn a_box_lies_in_the_grid() {
    for (place, is_valid) in [
        ([11, 4_095, 1, 1], true),
        ([0, 4_032, 12, 64], true),
        ([11, 0, 2, 1], false),
        ([0, 4_095, 1, 2], false),
        ([0, 0, 0, 1], false),
        ([0, 0, 1, 0], false),
        ([0, 0, 1, 65], false),
        ([255, 0, 255, 1], false),
        ([0, 65_536, 1, 1], false),
    ] {
        let json = item_json("i1", place, r#"{"pivotId":"p1"}"#);
        assert_eq!(
            from_json::<DashboardItem>(&json).is_ok(),
            is_valid,
            "{place:?}"
        );
    }

    assert_eq!(DashboardBox::new(0, u16::MAX, 1, 1), None);
}

#[test]
fn items_of_one_dashboard_do_not_overlap() {
    let sheet = |name| ObjectScope::Sheet(SheetId::new(name).unwrap());
    let put = |name, id: &str, place| {
        let json = item_json(id, place, r#"{"pivotId":"p1"}"#);
        ObjectChange::Put {
            scope: sheet(name),
            object: OnDemandObject::DashboardItem(from_json(&json).unwrap()).into(),
        }
    };
    let mut document = Document::with_sheets_of_kind(SheetKind::Dashboard, &["s1", "s2"]);
    let mut change = |list| document.refusal_of(list);

    let side_by_side = vec![put("s1", "a", [0, 0, 6, 4]), put("s1", "b", [6, 0, 6, 4])];
    assert_eq!(change(side_by_side), None);
    assert_eq!(change(vec![put("s2", "c", [3, 1, 6, 4])]), None);
    assert_eq!(change(vec![put("s1", "d", [0, 4, 12, 1])]), None);

    let in_the_way = ObjectKey {
        scope: sheet("s1"),
        object_type: ObjectType::DashboardItem,
        id: crate::ids::ObjectId::new("b").unwrap(),
    };
    assert_eq!(
        change(vec![put("s1", "e", [11, 3, 1, 1])]),
        Some(ObjectRefusal::OverlapsDashboardItem(in_the_way))
    );

    // Two items can trade places in one change.
    let traded = vec![put("s1", "a", [6, 0, 6, 4]), put("s1", "b", [0, 0, 6, 4])];
    assert_eq!(change(traded), None);

    let on_worksheet =
        Document::with_sheets(&["s1"]).refusal_of(vec![put("s1", "a", [0, 0, 1, 1])]);
    let is_refused = matches!(on_worksheet, Some(ObjectRefusal::WrongKindOfSheet(_)));
    assert!(is_refused, "only a dashboard has items");
}
