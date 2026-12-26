//! Both integration tests write their sources and steps as a workbook saves them.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers: a fixture that does not parse fails the test"
)]

use sheetwrite_document::query::QuerySource;
use sheetwrite_document::query::QuerySteps;
use sheetwrite_document::record::from_json;
use sheetwrite_queries::{parse_source, Batch, Limits};

/// The id, name and type of each column.
pub(crate) type Columns<'a> = &'a [(&'a str, &'a str, &'a str)];

pub(crate) fn columns_json(columns: Columns<'_>) -> String {
    let list: Vec<String> = columns
        .iter()
        .map(|(id, name, kind)| format!(r#"{{"id":"{id}","name":"{name}","type":"{kind}"}}"#))
        .collect();
    format!("[{}]", list.join(","))
}

pub(crate) fn json_source(columns: Columns<'_>) -> QuerySource {
    let list = columns_json(columns);
    from_json(&format!(
        r#"{{"json":{{"sourceId":"s","columns":{list}}}}}"#
    ))
    .unwrap()
}

pub(crate) fn json_batch(text: &str, columns: Columns<'_>) -> Batch {
    parse_source(text.as_bytes(), &json_source(columns), &Limits::default()).unwrap()
}

pub(crate) fn steps(list: &str) -> QuerySteps {
    from_json(&format!("[{list}]")).unwrap()
}
