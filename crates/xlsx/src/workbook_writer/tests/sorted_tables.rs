//! The filter, the sort and the style of a table.

use super::{cell, inside, open, part, plain_sheet, table, write_with_tables};
use crate::{FileTable, WrittenCell, WrittenValue};

const CONDITIONS: [&str; 13] = [
    r#"{"values":{"texts":["a\nb","7.50","_x000A_"],"includesBlanks":true,"periods":[]}}"#,
    r#"{"values":{"texts":[],"periods":[{"year":2024},{"year":2025,"month":2,"day":1,"hour":0,"minute":5,"second":59}]}}"#,
    r#"{"compare":{"first":{"operator":"equal","operand":{"text":"a*"}}}}"#,
    r#"{"compare":{"first":{"operator":"notEqual","operand":{"text":""}}}}"#,
    r#"{"compare":{"first":{"operator":"greater","operand":{"number":2}},"second":{"join":"and","comparison":{"operator":"lessOrEqual","operand":{"number":5.5}}}}}"#,
    r#"{"compare":{"first":{"operator":"equal","operand":{"text":"x"}},"second":{"join":"or","comparison":{"operator":"equal","operand":{"number":-1}}}}}"#,
    r#"{"top":{"count":10}}"#,
    r#"{"top":{"count":25,"countsPercent":true,"takesLowest":true}}"#,
    r#"{"dynamic":"M2"}"#,
    r##"{"fillColor":{"color":"#ff0000"}}"##,
    r#"{"fillColor":{}}"#,
    r##"{"fontColor":{"color":"#ff0000"}}"##,
    r#"{"fontColor":{}}"#,
];

/// Writes the table with its header in the first row, and gives the file with the table's part.
fn written(sales: &FileTable) -> (Vec<u8>, String) {
    let names: Vec<_> = sales.table.columns.as_slice().iter().collect();
    let header: Vec<WrittenCell<'_>> = names
        .iter()
        .zip('A'..)
        .map(|(column, letter)| {
            let name = WrittenValue::TypedText(column.name.as_str());
            cell(&format!("{letter}1"), name)
        })
        .collect();

    let tables = std::slice::from_ref(sales);
    let file = write_with_tables(tables, &plain_sheet(), &header).unwrap();
    let xml = part(&file, "xl/tables/table1.xml");
    (file, xml)
}

#[test]
fn every_kind_of_condition_comes_back() {
    let numbered: Vec<String> = (1..=CONDITIONS.len() + 1)
        .map(|place| format!("c{place}"))
        .collect();
    let names: Vec<&str> = numbered.iter().map(String::as_str).collect();
    let columns: Vec<String> = (1..)
        .zip(CONDITIONS)
        .map(|(place, condition)| {
            format!(r#"{{"columnId":"xlsx-table-1-column-{place}","condition":{condition}}}"#)
        })
        .collect();
    let without_button = format!(
        r#"{{"columnId":"xlsx-table-1-column-{}","hidesButton":true}}"#,
        names.len()
    );
    let fields = format!(
        r#""name":"Sales","area":"A1:N4","filter":{{"columns":[{},{without_button}]}}"#,
        columns.join(",")
    );
    let sales = FileTable {
        is_filtered: true,
        ..table(&fields, &names)
    };

    let (file, _) = written(&sales);

    assert_eq!(open(file).tables(), [sales]);
}

/// As Excel writes it: the filter with the header, the sort without it, and both without the totals.
#[test]
fn a_sort_has_the_cells_that_it_ordered() {
    let sales = table(
        r##""name":"Sales","area":"A1:C5","filter":{"columns":[]},
            "style":{"name":"TableStyleMedium2","rowStripes":true},
            "sortKeys":[
                {"columnId":"xlsx-table-1-column-2","by":{"value":{"isCaseSensitive":true,"customList":["low","high"]}},"isDescending":true},
                {"columnId":"xlsx-table-1-column-1","by":{"fillColor":{"color":"#ff0000"}}},
                {"columnId":"xlsx-table-1-column-1","by":{"fontColor":{}}}
            ]"##,
        &["a", "b", "c"],
    );

    let (file, xml) = written(&sales);

    assert!(
        xml.contains("<autoFilter ref=\"A1:C5\"/><sortState "),
        "{xml}"
    );
    assert_eq!(
        inside(&xml, "sortState"),
        "<sortState caseSensitive=\"1\" ref=\"A2:C5\">\
         <sortCondition descending=\"1\" ref=\"B2:B5\" customList=\"low,high\"/>\
         <sortCondition sortBy=\"cellColor\" ref=\"A2:A5\" dxfId=\"0\"/>\
         <sortCondition sortBy=\"fontColor\" ref=\"A2:A5\" dxfId=\"1\"/></sortState>"
    );
    assert!(
        xml.ends_with(
            "</tableColumns><tableStyleInfo name=\"TableStyleMedium2\" showFirstColumn=\"0\" \
             showLastColumn=\"0\" showRowStripes=\"1\" showColumnStripes=\"0\"/></table>"
        ),
        "{xml}"
    );
    assert_eq!(open(file).tables(), [sales]);
}

#[test]
fn the_totals_row_is_neither_filtered_nor_sorted() {
    let sales = table(
        r#""name":"Sales","area":"A1:B4","totals":true,"filter":{"columns":[]},
           "sortKeys":[{"columnId":"xlsx-table-1-column-2","by":{"value":{}}}]"#,
        &["a", "b"],
    );

    let (_, xml) = written(&sales);

    assert!(
        xml.contains(
            "<autoFilter ref=\"A1:B3\"/><sortState ref=\"A2:B3\"><sortCondition ref=\"B2:B3\"/>"
        ),
        "{xml}"
    );
}
