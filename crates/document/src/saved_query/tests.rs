use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineShift, Lines, Row, Shift};

use super::{
    PublicLocator, QueryCondition, QueryConditions, QueryFilter, QuerySource, QuerySteps,
    SavedQuery,
};
use crate::column_id::ColumnId;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells};
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::on_demand_object::OnDemandObject;
use crate::record::{from_json, to_json, RecordError};
use crate::saved_query::QueryStep;

const COLUMNS: &str = r#"[{"id":"a","name":"A","type":"number"}]"#;

fn saved(step: &str) -> String {
    format!(r#"{{"id":"1","order":0,"step":{step}}}"#)
}

fn query(source: &str, steps: &str) -> String {
    format!(r#"{{"id":"q1","name":"Sales","source":{source},"steps":[{steps}]}}"#)
}

fn host() -> String {
    format!(r#"{{"host":{{"sourceId":"s","columns":{COLUMNS}}}}}"#)
}

fn refused_field(json: &str) -> String {
    match from_json::<SavedQuery>(json) {
        Err(RecordError::InvalidField(field)) => field,
        other => panic!("{other:?}: {json}"),
    }
}

#[test]
fn each_source_and_step_is_written_as_it_was_read() {
    let csv = format!(
        r#"{{"csv":{{"sourceId":"s","locator":"https://example.com/a.csv","columns":{COLUMNS},"delimiter":";","hasNoHeaderRow":true,"keepsEmptyText":true}}}}"#
    );
    let json =
        format!(r#"{{"json":{{"sourceId":"s","columns":{COLUMNS},"path":["data","items"]}}}}"#);
    for source in [csv, json, host()] {
        let text = query(&source, "");
        assert_eq!(to_json(&from_json::<SavedQuery>(&text).unwrap()), text);
    }

    for step in [
        r#"{"select":["b","a"]}"#,
        r#"{"rename":[{"columnId":"a","name":"B"}]}"#,
        r#"{"changeType":{"columnId":"a","type":"dateTime"}}"#,
        r#"{"changeType":{"columnId":"a","type":"text","turnsErrorsIntoNull":true}}"#,
        r#"{"join":{"queryId":"q2","kind":"leftAnti","keys":[{"leftColumnId":"a","rightColumnId":"b"}]}}"#,
        r#"{"group":{"keyColumnIds":["a"],"aggregates":[{"id":"n","name":"N","summary":{"rowCount":true}},{"id":"m","name":"M","summary":{"max":"a"}}]}}"#,
        r#"{"unpivot":{"columnIds":["a"],"nameColumn":{"id":"n","name":"N"},"valueColumn":{"id":"v","name":"V"}}}"#,
        r#"{"filter":{"not":{"or":[{"isNull":"a"},{"isTrue":"a"},{"contains":{"columnId":"a","text":""}}]}}}"#,
        r#"{"filter":{"and":[]}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"lessOrEqual","value":-0.1}}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"equal","value":null}}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"notEqual","value":"x"}}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"greater","value":false}}}"#,
    ] {
        let text = query(&host(), &saved(step));
        let read: SavedQuery = from_json(&text).unwrap_or_else(|error| panic!("{error:?}: {text}"));
        assert_eq!(to_json(&read), text);
    }

    let output = r#","output":{"tableId":"t1","tableName":"Sales","startCell":{"sheetId":"s1","cell":"C4"}}}"#;
    let with_output = query(&host(), "").replace("[]}", &format!("[]{output}"));
    let read: SavedQuery = from_json(&with_output).unwrap();
    assert_eq!(to_json(&read), with_output);
}

#[test]
fn a_usual_value_is_left_out() {
    let source = format!(
        r#"{{"csv":{{"sourceId":"s","columns":{COLUMNS},"delimiter":",","hasNoHeaderRow":false}}}}"#
    );
    let read: SavedQuery = from_json(&query(&source, "")).unwrap();

    let short = format!(r#"{{"csv":{{"sourceId":"s","columns":{COLUMNS}}}}}"#);
    assert_eq!(to_json(&read), query(&short, ""));
}

#[test]
fn a_value_no_query_can_have_is_refused() {
    for step in [
        "{}",
        r#"{"select":null}"#,
        r#"{"select":["a"],"filter":{"isNull":"a"}}"#,
    ] {
        let field = refused_field(&query(&host(), &saved(step)));
        assert_eq!(field, "steps[0].step", "{step}");
    }

    for (step, field) in [
        (r#"{"select":[""]}"#, "select[0]"),
        (
            r#"{"filter":{"compare":{"columnId":"a","operator":"equal","value":1e999}}}"#,
            "filter.compare.value",
        ),
        (
            r#"{"filter":{"compare":{"columnId":"a","operator":"equal","value":[]}}}"#,
            "filter.compare.value",
        ),
        (
            r#"{"group":{"keyColumnIds":[],"aggregates":[{"id":"n","name":"N","summary":{"rowCount":false}}]}}"#,
            "group.aggregates[0].summary.rowCount",
        ),
    ] {
        let expected = format!("steps[0].step.{field}");
        let refused = refused_field(&query(&host(), &saved(step)));
        assert_eq!(refused, expected, "{step}");
    }

    for delimiter in ["", ";;", "é", "\\n", "\\\"", "\\u0000"] {
        let source = format!(
            r#"{{"csv":{{"sourceId":"s","columns":{COLUMNS},"delimiter":"{delimiter}"}}}}"#
        );
        let field = refused_field(&query(&source, ""));
        assert_eq!(field, "source.csv.delimiter", "{source}");
    }

    let no_columns = r#"{"host":{"sourceId":"s","columns":[]}}"#;
    assert!(from_json::<QuerySource>(no_columns).is_err());
    let too_many = vec![saved(r#"{"select":["a"]}"#); 257].join(",");
    let expected = RecordError::TooManyEntries {
        field: "steps".to_owned(),
        count_max: 256,
    };
    let refused = from_json::<SavedQuery>(&query(&host(), &too_many)).err();
    assert_eq!(refused, Some(expected));
}

#[test]
fn a_source_has_at_most_as_many_columns_as_a_sheet() {
    let with_columns = |count: u32| {
        let columns: Vec<_> = (0..count)
            .map(|column| format!(r#"{{"id":"c{column}","name":"C{column}","type":"text"}}"#))
            .collect();
        let source = format!(
            r#"{{"host":{{"sourceId":"s","columns":[{}]}}}}"#,
            columns.join(",")
        );
        from_json::<QuerySource>(&source)
    };

    assert!(with_columns(16_384).is_ok());
    assert!(with_columns(16_385).is_err());
}

#[test]
fn a_condition_that_can_be_saved_can_be_read() {
    let nested = |depth: usize| {
        let innermost = QueryCondition::IsTrue(ColumnId::new("a").unwrap());
        let condition = (1..depth).fold(innermost, |inner, _| {
            QueryCondition::And(QueryConditions::new(vec![inner]).unwrap())
        });
        QuerySteps::in_this_order(vec![QueryStep::Filter(QueryFilter::new(condition)?)])
    };

    let deepest = to_json(&nested(48).unwrap());
    // A whole document puts the query about ten levels deep.
    let in_document = format!("{}{deepest}{}", "[".repeat(16), "]".repeat(16));
    assert!(from_json::<QuerySteps>(&deepest).is_ok());
    assert_ne!(
        from_json::<QuerySteps>(&in_document).err(),
        Some(RecordError::NotJson)
    );
    assert_eq!(nested(49), None);
}

#[test]
fn a_locator_names_no_user() {
    for refused in [
        "https://user:pw@example.com/a.csv",
        "https://user@example.com",
        " HTTPS:\\\\user:pw@example.com",
        "http:user:pw@example.com",
        "ht\ntps://user:p\tw@example.com",
        "sftp://user:pw@example.com/a.csv",
        "jdbc:postgresql://user:pw@example.com/sales",
        "//user:pw@example.com/a.csv",
        "",
    ] {
        assert_eq!(PublicLocator::new(refused), None, "{refused}");
    }

    for allowed in [
        "https://example.com/a@b.csv?mail=c@d#e@f",
        "C:\\data\\a@b.csv",
        "mailto:user@example.com",
        "reports/a@b.csv",
        "reports//a@b.csv",
        "jdbc:postgresql://example.com/a@b",
        "sales",
    ] {
        assert!(PublicLocator::new(allowed).is_some(), "{allowed}");
    }
}

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn patched(before: &DocumentObject, fields: &str) -> DocumentObject {
    let patch = ObjectPatch::read(ObjectScope::Workbook, before, fields).unwrap();
    patch.applied_to(before).unwrap()
}

fn step(id: &str, order: i64, step: &str) -> String {
    format!(r#"{{"id":"{id}","order":{order},"step":{step}}}"#)
}

fn whole(steps: &[String]) -> DocumentObject {
    let read = from_json::<SavedQuery>(&query(&host(), &steps.join(","))).unwrap();
    OnDemandObject::SavedQuery(Box::new(read)).into()
}

/// My undo of two steps, while Ana has changed one of them, or both, or another one.
#[test]
fn an_undo_gives_up_only_the_steps_that_somebody_else_changed() {
    let (kept, chosen) = (r#"{"filter":{"isTrue":"a"}}"#, r#"{"select":["a"]}"#);
    let (new_filter, renamed) = (r#"{"filter":{"isNull":"a"}}"#, r#"{"rename":[]}"#);
    let before = whole(&[step("keep", 0, kept), step("choose", 10, chosen)]);
    let patch = |steps: &[String]| {
        let puts: Vec<_> = steps
            .iter()
            .map(|own| format!(r#"{{"put":{own}}}"#))
            .collect();
        let fields = format!(r#"{{"steps":[{}]}}"#, puts.join(","));
        ObjectPatch::read(ObjectScope::Workbook, &before, &fields).unwrap()
    };
    let mine = patch(&[step("keep", 0, new_filter), step("choose", 10, renamed)]);
    let left_beside = |theirs: &ObjectPatch| mine.clone().without_fields(theirs.fields());

    let one = left_beside(&patch(&[step("keep", 3, kept)])).unwrap();
    assert_eq!(
        one.applied_to(&before),
        Some(whole(&[step("keep", 0, kept), step("choose", 10, renamed)]))
    );
    let both = patch(&[step("keep", 3, kept), step("choose", 12, chosen)]);
    assert_eq!(left_beside(&both), None);
    let another = patch(&[step("name", 5, renamed)]);
    assert_eq!(left_beside(&another), Some(mine.clone()));
}

/// Ana changes what is filtered while Ben, who hasn't seen it, puts a step between the two.
#[test]
fn two_people_who_change_different_steps_both_keep_their_change() {
    let (kept, chosen) = (r#"{"filter":{"isTrue":"a"}}"#, r#"{"select":["a"]}"#);
    let (new_filter, renamed) = (r#"{"filter":{"isNull":"a"}}"#, r#"{"rename":[]}"#);

    let before = whole(&[step("keep", 0, kept), step("choose", 10, chosen)]);
    let ana = format!(r#"{{"steps":[{{"put":{}}}]}}"#, step("keep", 0, new_filter));
    let ben = format!(r#"{{"steps":[{{"put":{}}}]}}"#, step("name", 5, renamed));
    let both = whole(&[
        step("keep", 0, new_filter),
        step("name", 5, renamed),
        step("choose", 10, chosen),
    ]);

    let bens = ObjectPatch::read(ObjectScope::Workbook, &before, &ben).unwrap();
    assert_eq!(bens.applied_to(&patched(&before, &ana)), Some(both));

    let without = patched(&before, r#"{"steps":[{"remove":"keep"}]}"#);
    assert_eq!(without, whole(&[step("choose", 10, chosen)]));
    let of_a_gone_step = ObjectPatch::read(ObjectScope::Workbook, &before, &ana).unwrap();
    assert_eq!(of_a_gone_step.applied_to(&without), Some(without.clone()));
}

/// A place is a sheet, a row and a column.
#[test]
fn the_start_cell_follows_its_cell_or_stays() {
    let (own, other) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let rows = |first, last| Lines::between(Axis::Row, first, last).unwrap();
    let insert = Shift::Lines(LineShift::Insert(rows(0, 1)));
    let remove = Shift::Lines(LineShift::Remove(rows(3, 3)));
    let cut = |from: CellPos, to: CellPos| Cut::new(Area::new(from, from), to).unwrap();
    let (start, far) = (cell(3, 2), cell(8, 5));

    for (moved, new_place) in [
        (MovedCells::on_sheet(&own, insert), Some(("s1", "C6"))),
        (MovedCells::on_sheet(&other, insert), None),
        (
            MovedCells::cut(&own, &other, cut(start, far)),
            Some(("s2", "F9")),
        ),
        // Its cell is gone, but the output table can still be there.
        (MovedCells::on_sheet(&own, remove), None),
        (MovedCells::cut(&other, &own, cut(far, start)), None),
    ] {
        let place = |(sheet, cell): (&str, &str)| {
            let output = format!(
                r#","output":{{"tableId":"t1","tableName":"Sales","startCell":{{"sheetId":"{sheet}","cell":"{cell}"}}}}}}"#
            );
            let json = query(&host(), "").replace("[]}", &format!("[]{output}"));
            from_json::<SavedQuery>(&json).unwrap()
        };

        let after = place(("s1", "C4")).after_move(&ObjectScope::Workbook, &moved);
        let expected = new_place.map_or(AfterMove::Same, |followed| AfterMove::Changed {
            on_own_sheet: Some(place(followed)),
            on_target_sheet: None,
        });
        assert_eq!(after, expected, "{moved:?}");
    }
}
