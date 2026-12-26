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
use crate::record::{from_json, Record};

fn key(object_type: ObjectType, id: &str) -> ObjectKey {
    ObjectKey {
        scope: ObjectScope::Workbook,
        object_type,
        id: ObjectId::new(id).unwrap(),
    }
}

fn put(object: DocumentObject) -> ObjectChange {
    ObjectChange::Put {
        scope: ObjectScope::Workbook,
        object,
    }
}

fn read<T: Record>(json: &str) -> T {
    from_json(json).unwrap_or_else(|error| panic!("{error:?}: {json}"))
}

/// `a.x>b.y`: many rows of `a` belong to one of `b`. `~` before it for inactive.
fn relationship(id: &str, link: &str) -> ObjectChange {
    let (is_inactive, active_link) = link
        .strip_prefix('~')
        .map_or((false, link), |rest| (true, rest));
    let column = |text: &str| {
        let (table, name) = text.split_once('.').unwrap();
        format!(r#"{{"tableId":"{table}","columnId":"{name}"}}"#)
    };
    let (from, to) = active_link.split_once('>').unwrap();
    let (foreign, primary) = (column(from), column(to));

    put(OnDemandObject::Relationship(read(&format!(
        r#"{{"id":"{id}","foreignKey":{foreign},"primaryKey":{primary},"inactive":{is_inactive}}}"#
    )))
    .into())
}

fn measure(id: &str, name: &str) -> ObjectChange {
    put(OnDemandObject::Measure(read(&format!(
        r#"{{"id":"{id}","name":"{name}","tableId":"t","formula":"=1"}}"#
    )))
    .into())
}

fn calculated_column(id: &str, table: &str, name: &str) -> ObjectChange {
    put(OnDemandObject::CalculatedColumn(read(&format!(
        r#"{{"id":"{id}","name":"{name}","tableId":"{table}","formula":"=1","position":0}}"#
    )))
    .into())
}

fn hierarchy(id: &str, table: &str, name: &str) -> ObjectChange {
    put(OnDemandObject::Hierarchy(read(&format!(
        r#"{{"id":"{id}","name":"{name}","tableId":"{table}","levels":["a"]}}"#
    )))
    .into())
}

#[test]
fn relationships_leave_one_way_between_two_tables() {
    use ObjectRefusal::{
        ClosesRelationshipCycle, ColumnsAlreadyRelated, RelatesTableToItself, TablesAlreadyRelated,
    };
    let related = |id| key(ObjectType::Relationship, id);

    for (link, expected) in [
        ("c.x>d.x", None),
        ("~a.y>b.y", None),
        ("~a.x>c.x", None),
        ("a.x>a.y", Some(RelatesTableToItself(related("new")))),
        ("a.x>b.x", Some(ColumnsAlreadyRelated(related("r1")))),
        ("~a.x>b.x", Some(ColumnsAlreadyRelated(related("r1")))),
        ("a.y>b.x", Some(TablesAlreadyRelated(related("r1")))),
        ("b.x>a.x", Some(TablesAlreadyRelated(related("r1")))),
        ("a.y>c.y", Some(ClosesRelationshipCycle(related("new")))),
        ("c.y>a.y", Some(ClosesRelationshipCycle(related("new")))),
    ] {
        let mut document = Document::default();
        let first = vec![relationship("r1", "a.x>b.x"), relationship("r2", "b.x>c.x")];
        assert_eq!(document.refusal_of(first), None);

        let refusal = document.refusal_of(vec![relationship("new", link)]);
        assert_eq!(refusal, expected, "{link}");
    }
}

#[test]
fn a_name_means_one_thing_where_a_formula_reads_it() {
    let mut document = Document::default();
    let first = vec![
        measure("m1", "Total"),
        calculated_column("c1", "t", "Net"),
        hierarchy("h1", "t", "Place"),
    ];
    assert_eq!(document.refusal_of(first), None);

    let taken = |object_type, id| Some(ObjectRefusal::NameTaken(key(object_type, id)));
    let by_measure = taken(ObjectType::Measure, "m1");
    let by_column = taken(ObjectType::CalculatedColumn, "c1");
    let by_hierarchy = taken(ObjectType::Hierarchy, "h1");

    for (added, expected) in [
        (measure("m2", "TOTAL"), by_measure.clone()),
        (measure("m2", "net"), by_column.clone()),
        (measure("m2", "Place"), None),
        (calculated_column("c2", "other", "total"), by_measure),
        (calculated_column("c2", "t", "NET"), by_column.clone()),
        (calculated_column("c2", "other", "Net"), None),
        (calculated_column("c2", "t", "place"), by_hierarchy.clone()),
        (hierarchy("h2", "t", "net"), by_column),
        (hierarchy("h2", "t", "PLACE"), by_hierarchy),
        (hierarchy("h2", "other", "Place"), None),
        (hierarchy("h2", "t", "Total"), None),
    ] {
        let text = format!("{added:?}");
        let mut tried = document.clone();
        assert_eq!(tried.refusal_of(vec![added]), expected, "{text}");
    }
}

#[test]
fn two_measures_can_trade_names_in_one_change() {
    let mut document = Document::default();
    document.refusal_of(vec![measure("m1", "A"), measure("m2", "B")]);

    let traded = vec![measure("m1", "B"), measure("m2", "A")];
    assert_eq!(document.refusal_of(traded), None);
}

#[test]
fn a_workbook_holds_at_most_1024_measures() {
    let mut document = Document::default();
    let many = (0..1_024).map(|index| measure(&format!("m{index}"), &format!("M{index}")));
    assert_eq!(document.refusal_of(many.collect()), None);

    let one_more = document.refusal_of(vec![measure("more", "More")]);
    assert_eq!(one_more, Some(ObjectRefusal::TooMany(ObjectType::Measure)));
}

/// The rules look at the workbook only.
#[test]
fn a_measure_can_not_be_put_on_a_sheet() {
    let sheet = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    let ObjectChange::Put { object, .. } = measure("m1", "Total") else {
        panic!("not a put");
    };

    let on_sheet = ObjectChange::Put {
        scope: sheet,
        object,
    };
    assert_eq!(ObjectChanges::new(vec![on_sheet]), None);
}
