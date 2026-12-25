use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::{ObjectChange, ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::record::from_json;
use crate::sheet_name::SheetName;
use crate::tabs::{SheetKind, SheetVisibility, Tab, TabChange, TabRefusal};

fn workbook(id: &str, name: &str, sheet_id: &str) -> ObjectChange {
    let json = format!(
        r#"{{"id":"{id}","name":"{name}","address":"{name}","names":[],"sheets":[{{"id":"{sheet_id}","name":"Annual"}}]}}"#
    );

    ObjectChange::Put {
        scope: ObjectScope::Workbook,
        object: OnDemandObject::LinkedWorkbook(from_json(&json).unwrap()).into(),
    }
}

fn id_in_use(id: &str) -> Result<DocumentChanges, DocumentRefusal> {
    let sheet_id = SheetId::new(id).unwrap();
    Err(DocumentRefusal::Tab(TabRefusal::IdInUse(sheet_id)))
}

#[test]
fn a_linked_workbook_has_a_name_of_its_own() {
    let mut document = Document::with_sheets(&["s1"]);
    let first = document.refusal_of(vec![workbook("a", "Über.xlsx", "l1")]);
    assert_eq!(first, None);

    let same_name = document.refusal_of(vec![workbook("b", "ÜBER.XLSX", "l2")]);
    let taken = ObjectRefusal::NameTaken(ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::LinkedWorkbook,
        id: ObjectId::new("a").unwrap(),
    });
    assert_eq!(same_name, Some(taken));
}

#[test]
fn no_two_sheets_have_one_id_be_they_tabs_or_linked() {
    let mut document = Document::with_sheets(&["s1"]);
    let mut add = |change: ObjectChange| {
        document.change_as_this_person(ObjectChanges::new(vec![change]).unwrap().into())
    };
    assert_eq!(add(workbook("a", "A.xlsx", "s1")), id_in_use("s1"));
    assert!(add(workbook("a", "A.xlsx", "l1")).is_ok());
    assert_eq!(add(workbook("b", "B.xlsx", "l1")), id_in_use("l1"));

    let before = document.clone();
    let tab = Tab {
        sheet_id: SheetId::new("l1").unwrap(),
        name: SheetName::new("New").unwrap(),
        visibility: SheetVisibility::Visible,
        kind: SheetKind::Worksheet,
        color: None,
    };
    let added = document.change_as_this_person(DocumentChanges {
        tabs: vec![TabChange::Add { place: 1, tab }],
        ..DocumentChanges::default()
    });
    assert_eq!(added, id_in_use("l1"));
    assert_eq!(document, before);
}
