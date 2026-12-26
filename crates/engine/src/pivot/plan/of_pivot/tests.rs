use sheetwrite_document::{from_json, Pivot, PivotFieldSource};

use crate::pivot::grouping::{DatePart, FieldGroup, GroupBounds, GroupRule};
use crate::pivot::plan::{PivotDefinition, ValueSort, GROUP_FIELD_BASE};

/// Of a table with the columns A to F.
fn plan(fields: &str, more: &str) -> PivotDefinition {
    let json = format!(
        r#"{{"id":"p","name":"P","source":{{"tableId":"t"}},"startCell":{{"sheetId":"s1","cell":"H1"}},"fields":[{fields}],{more}}}"#
    );
    let pivot: Pivot = from_json(&json).unwrap_or_else(|error| panic!("{error:?}"));
    PivotDefinition::of(&pivot, |source| {
        let PivotFieldSource::TableColumn(id) = source else {
            panic!("a table has only its own columns: {source:?}");
        };
        let mut columns = ["A", "B", "C", "D", "E", "F"].iter();
        columns.position(|column| *column == id.as_str())
    })
    .unwrap()
}

/// The first field on the rows and the first value have lost their column.
#[test]
fn what_stands_on_a_missing_column_is_left_out_and_nothing_else_changes() {
    let fields = r#"
        {"id":"gone","source":{"missingColumn":true}},
        {"id":"half","source":{"group":{"fieldId":"gone","grouping":{"numbers":{"width":5}}}}},
        {"id":"month","source":{"group":{"fieldId":"day","grouping":{"dates":{"part":"month"}}}},
            "caption":"My months"},
        {"id":"day","source":{"columnId":"D"}},
        {"id":"unit","source":{"columnId":"F"},
            "sort":{"descending":true,"byValue":{"valueId":"kept"}}},
        {"id":"net","source":{"columnId":"B"}}"#;
    let more = r#"
        "filters":[
            {"fieldId":"gone","keptItems":["x"]},
            {"fieldId":"unit","byValue":{"valueId":"lost","condition":{"greater":1}}}],
        "axes":{"reportFilters":["half","day"],"rows":["gone","month","unit"],"columns":[]},
        "values":[
            {"id":"lost","order":0,"source":{"field":{"fieldId":"gone","aggregation":"sum"}}},
            {"id":"kept","order":1,"source":{"field":{"fieldId":"net","aggregation":"sum"}}}],
        "valuesOnRows":true,"valuesPosition":2"#;

    let plan = plan(fields, more);

    assert_eq!(plan.rows, [GROUP_FIELD_BASE, 5]);
    let months = GroupRule::Dates {
        part: DatePart::Months,
        days: 1,
        bounds: GroupBounds::default(),
    };
    // The name is in the group itself, where GETPIVOTDATA looks for it.
    let my_months = FieldGroup::new(3, Some("My months".to_owned()), months);
    assert_eq!(plan.groups, [my_months]);
    assert_eq!(plan.options.report_filters, [3]);
    let values: Vec<_> = plan.values.iter().map(|value| value.field).collect();
    assert_eq!(values, [1]);
    assert_eq!(plan.options.values_position, 1);
    assert_eq!((plan.filters.len(), plan.value_filters.len()), (0, 0));
    let by_the_kept_value = ValueSort {
        on_rows: true,
        level: 1,
        slot: 0,
        path: Vec::new(),
        descending: true,
    };
    assert_eq!(plan.value_sorts, [by_the_kept_value]);
}
