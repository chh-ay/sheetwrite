use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;

use crate::cells::formula::a1_text::A1Text;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChange;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::on_demand_object::OnDemandObject;
use crate::document::Document;
use crate::edit::moved_cells::MovedCells;
use crate::pivot::slicer::Slicer;
use crate::pivot::slicer::Timeline;
use crate::record::{from_json, to_json};

const ANCHOR: &str =
    r#"{"fixed":{"fromLeftInEmu":0,"fromTopInEmu":0,"size":{"widthInEmu":1,"heightInEmu":1}}}"#;

fn slicer(id: &str, name: &str, pivots: &[&str]) -> String {
    let connections = pivots
        .iter()
        .map(|pivot| format!(r#"{{"pivotId":"{pivot}","fieldId":0}}"#));
    let list = connections.collect::<Vec<_>>().join(",");

    format!(r#"{{"id":"{id}","name":"{name}","anchor":{ANCHOR},"connections":[{list}]}}"#)
}

fn put(scope: ObjectScope, object: DocumentObject) -> ObjectChange {
    ObjectChange::Put { scope, object }
}

fn on_sheet(name: &str) -> ObjectScope {
    ObjectScope::Sheet(SheetId::new(name).unwrap())
}

fn pivot(id: &str, table: &str) -> ObjectChange {
    let json = format!(
        r#"{{"id":"{id}","name":"P","source":{{"tableId":"{table}"}},"startCell":{{"sheetId":"s1","cell":"A1"}},"fields":[],"rows":[],"columns":[],"values":[]}}"#
    );

    put(
        ObjectScope::Workbook,
        OnDemandObject::Pivot(from_json(&json).unwrap()).into(),
    )
}

#[test]
fn slicers_and_timelines_are_written_as_they_were_read() {
    let json = slicer("a", "Region", &["p1", "p2"]);
    let more = r#","columnCount":2,"buttonHeightInEmu":9525,"descending":true,"itemsWithoutData":"hidden"}"#;
    let full = json.strip_suffix('}').unwrap().to_owned() + more;
    let read = from_json::<Slicer>(&full).unwrap_or_else(|error| panic!("{error:?}: {full}"));
    assert_eq!(to_json(&read), full);

    let more = r#","level":"quarters"}"#;
    let timeline = json.strip_suffix('}').unwrap().to_owned() + more;
    assert_eq!(
        to_json(&from_json::<Timeline>(&timeline).unwrap()),
        timeline
    );

    let same_pivot_twice = slicer("a", "Region", &["p1", "p1"]);
    assert!(from_json::<Slicer>(&same_pivot_twice).is_err());
}

#[test]
fn a_name_belongs_to_one_slicer_or_timeline_of_the_workbook() {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    let read = |json: String| from_json::<Slicer>(&json).unwrap();
    let first = OnDemandObject::Slicer(Box::new(read(slicer("a", "Region", &[])))).into();
    assert_eq!(document.refusal_of(vec![put(on_sheet("s1"), first)]), None);

    let same_name = from_json(&slicer("b", "Region", &[])).unwrap();
    let on_other_sheet = put(on_sheet("s2"), OnDemandObject::Timeline(same_name).into());
    let in_the_way = ObjectKey {
        scope: on_sheet("s1"),
        object_type: ObjectType::Slicer,
        id: ObjectId::new("a").unwrap(),
    };
    assert_eq!(
        document.refusal_of(vec![on_other_sheet]),
        Some(ObjectRefusal::NameTaken(in_the_way))
    );
}

#[test]
fn a_slicer_filters_pivots_of_one_source() {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    let list = vec![pivot("p1", "t1"), pivot("p2", "t1"), pivot("p3", "t2")];
    assert_eq!(document.refusal_of(list), None);

    let put_slicer = |pivots: &[&str]| {
        let read = from_json(&slicer("a", "Region", pivots)).unwrap();
        vec![put(on_sheet("s1"), OnDemandObject::Slicer(read).into())]
    };
    let refusal = Some(ObjectRefusal::PivotsReadDifferentSources(ObjectKey {
        scope: on_sheet("s1"),
        object_type: ObjectType::Slicer,
        id: ObjectId::new("a").unwrap(),
    }));

    assert_eq!(document.refusal_of(put_slicer(&["p1", "p3"])), refusal);
    assert_eq!(document.refusal_of(put_slicer(&["p1", "gone", "p2"])), None);
    // The slicer was there first, so the pivot can't get another source.
    assert_eq!(document.refusal_of(vec![pivot("p2", "t2")]), refusal);
}

#[test]
fn a_sheet_with_more_slicers_than_can_be_added_can_still_be_changed() {
    let at_cell = r#"{"cell":{"corner":{"cell":"A1","xOffsetInEmu":0,"yOffsetInEmu":0},"size":{"widthInEmu":1,"heightInEmu":1}}}"#;
    let slicer_at_cell = |name: &str| {
        let json = slicer(name, name, &[]).replace(ANCHOR, at_cell);
        OnDemandObject::Slicer(from_json(&json).unwrap()).into()
    };
    let some_on = |sheet: &str, count: u32| {
        let names = (0..count).map(|number| format!("{sheet}-{number}"));
        names
            .map(|name| put(on_sheet(sheet), slicer_at_cell(&name)))
            .collect::<Vec<_>>()
    };
    let mut document = Document::with_sheets(&["s1", "s2"]);
    assert_eq!(document.refusal_of(some_on("s1", 100)), None);
    assert_eq!(document.refusal_of(some_on("s2", 5)), None);

    let corner = CellPos {
        row: Row::new(0).unwrap(),
        col: Col::new(0).unwrap(),
    };
    let cut = Cut::new(Area::new(corner, corner), corner).unwrap();
    let (from, to) = (SheetId::new("s2").unwrap(), SheetId::new("s1").unwrap());
    document
        .move_cells(
            &MovedCells::cut(&from, &to, cut),
            ObjectChanges::default(),
            &A1Text,
        )
        .unwrap();
    assert_eq!(
        document
            .objects()
            .iter(&on_sheet("s1"), ObjectType::Slicer)
            .count(),
        105
    );

    let removed = ObjectChange::Remove(ObjectKey {
        scope: on_sheet("s1"),
        object_type: ObjectType::Slicer,
        id: ObjectId::new("s1-7").unwrap(),
    });
    assert_eq!(document.refusal_of(vec![removed, pivot("p1", "t1")]), None);

    let one_more = vec![put(on_sheet("s1"), slicer_at_cell("one more"))];
    let too_many = Some(ObjectRefusal::TooMany(ObjectType::Slicer));
    assert_eq!(document.refusal_of(one_more), too_many);
}
