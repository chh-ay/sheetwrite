use sheetwrite_base::{Axis, CellPos, LineMove, LineShift, Lines, Shift};

use super::super::recorded_edits::{area, cell, edit, empty_document, objects, sheet};
use super::super::{Document, DocumentRefusal};
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectId, ObjectScope};
use crate::merge::{Merge, MergeArea};
use crate::moved_cells::{MadeBy, MovedCells};
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::sort_keys::TableSortKeys;
use crate::table::{HeaderText, Table, TableColumn, TableColumns, TableName};
use crate::ColumnId;

/// A name, a table, the edits, and what Excel makes of the table: nothing when it
/// goes, and `None` when Excel refuses. A table is written as `s1 B3:D8 totals
/// H1,H2,H3`.
type Recorded = (
    &'static str,
    &'static str,
    &'static [&'static str],
    Option<&'static str>,
);

/// Recorded in Excel 16.0 (build 20625).
const RECORDED: &[Recorded] = &[
    (
        "shift_down_part",
        "s1 B3:D7 H1,H2,H3",
        &["insert B5:C5 down"],
        None,
    ),
    (
        "shift_down_width",
        "s1 B3:D7 H1,H2,H3",
        &["insert B5:D5 down"],
        Some("s1 B3:D8 H1,H2,H3"),
    ),
    (
        "shift_down_wider",
        "s1 B3:D7 H1,H2,H3",
        &["insert A5:F5 down"],
        None,
    ),
    (
        "shift_down_above",
        "s1 B3:D7 H1,H2,H3",
        &["insert B2:C2 down"],
        None,
    ),
    (
        "shift_up_width",
        "s1 B3:D7 H1,H2,H3",
        &["delete B5:D5 up"],
        Some("s1 B3:D6 H1,H2,H3"),
    ),
    (
        "shift_up_above",
        "s1 B3:D7 H1,H2,H3",
        &["delete B2:C2 up"],
        None,
    ),
    (
        "shift_right_part",
        "s1 B3:D7 H1,H2,H3",
        &["insert C5:C6 right"],
        None,
    ),
    (
        "shift_left_beside",
        "s1 B3:D7 H1,H2,H3",
        &["delete A4:A5 left"],
        None,
    ),
    (
        "delete_header_row",
        "s1 B3:D7 H1,H2,H3",
        &["delete rows 3:3"],
        None,
    ),
    (
        "delete_all_rows",
        "s1 B3:D7 H1,H2,H3",
        &["delete rows 3:7"],
        Some(""),
    ),
    (
        "delete_last_row",
        "s1 B3:D7 H1,H2,H3",
        &["delete rows 7:7"],
        Some("s1 B3:D6 H1,H2,H3"),
    ),
    (
        "insert_row",
        "s1 B3:D7 H1,H2,H3",
        &["insert rows 5:5"],
        Some("s1 B3:D8 H1,H2,H3"),
    ),
    (
        "insert_below_header",
        "s1 B3:D7 H1,H2,H3",
        &["insert rows 4:4"],
        Some("s1 B3:D8 H1,H2,H3"),
    ),
    (
        "insert_below_table",
        "s1 B3:D7 H1,H2,H3",
        &["insert rows 8:8"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "insert_column",
        "s1 B3:D7 H1,H2,H3",
        &["insert columns C:C"],
        Some("s1 B3:E7 H1,H12,H2,H3"),
    ),
    (
        "delete_column",
        "s1 B3:D7 H1,H2,H3",
        &["delete columns C:C"],
        Some("s1 B3:C7 H1,H3"),
    ),
    (
        "delete_all_columns",
        "s1 B3:D7 H1,H2,H3",
        &["delete columns B:D"],
        Some(""),
    ),
    (
        "cut_whole",
        "s1 B3:D7 H1,H2,H3",
        &["cut B3:D7 to G3"],
        Some("s1 G3:I7 H1,H2,H3"),
    ),
    (
        "cut_whole_overlap",
        "s1 B3:D7 H1,H2,H3",
        &["cut B3:D7 to C4"],
        Some("s1 C4:E8 H1,H2,H3"),
    ),
    (
        "cut_whole_other",
        "s1 B3:D7 H1,H2,H3",
        &["cut B3:D7 to Other!G3"],
        Some("Other G3:I7 H1,H2,H3"),
    ),
    (
        "cut_data_part",
        "s1 B3:D7 H1,H2,H3",
        &["cut B5:C5 to G3"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "cut_data_row",
        "s1 B3:D7 H1,H2,H3",
        &["cut B5:D5 to G3"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "cut_wider",
        "s1 B3:D7 H1,H2,H3",
        &["cut A2:E9 to G2"],
        Some("s1 H3:J7 H1,H2,H3"),
    ),
    (
        "cut_onto_part",
        "s1 B3:D7 H1,H2,H3",
        &["cut G3:G4 to C5"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "cut_over_whole",
        "s1 B3:D7 H1,H2,H3",
        &["cut G1:L9 to A1"],
        Some(""),
    ),
    (
        "cut_over_whole_other",
        "Other B3:D7 H1,H2,H3",
        &["cut G1:L9 to Other!A1"],
        Some(""),
    ),
    (
        "cut_onto_header",
        "s1 B3:D7 H1,H2,H3",
        &["cut G3:G4 to C3"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "row_moved_inside",
        "s1 B3:D7 H1,H2,H3",
        &["move rows 4:4 before 7"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "first_row_moved_last",
        "s1 B3:D7 H1,H2,H3",
        &["move rows 4:4 before 8"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "last_row_moved_first",
        "s1 B3:D7 H1,H2,H3",
        &["move rows 7:7 before 4"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "row_moved_out",
        "s1 B3:D7 H1,H2,H3",
        &["move rows 5:5 before 12"],
        None,
    ),
    (
        "row_moved_in",
        "s1 B3:D7 H1,H2,H3",
        &["move rows 12:12 before 5"],
        Some("s1 B3:D8 H1,H2,H3"),
    ),
    (
        "header_row_moved",
        "s1 B3:D7 H1,H2,H3",
        &["move rows 3:3 before 12"],
        None,
    ),
    (
        "shift_down_above_width",
        "s1 B3:D7 H1,H2,H3",
        &["insert B2:D2 down"],
        Some("s1 B4:D8 H1,H2,H3"),
    ),
    (
        "shift_down_above_wider",
        "s1 B3:D7 H1,H2,H3",
        &["insert A2:E2 down"],
        Some("s1 B4:D8 H1,H2,H3"),
    ),
    (
        "shift_up_above_width",
        "s1 B3:D7 H1,H2,H3",
        &["delete B2:D2 up"],
        Some("s1 B2:D6 H1,H2,H3"),
    ),
    (
        "shift_up_wider",
        "s1 B3:D7 H1,H2,H3",
        &["delete A5:E5 up"],
        None,
    ),
    (
        "shift_right_beside",
        "s1 B3:D7 H1,H2,H3",
        &["insert A3:A7 right"],
        Some("s1 C3:E7 H1,H2,H3"),
    ),
    (
        "shift_right_taller",
        "s1 B3:D7 H1,H2,H3",
        &["insert A2:A9 right"],
        Some("s1 C3:E7 H1,H2,H3"),
    ),
    (
        "shift_left_height",
        "s1 B3:D7 H1,H2,H3",
        &["delete A3:A7 left"],
        Some("s1 A3:C7 H1,H2,H3"),
    ),
    (
        "shift_right_column",
        "s1 B3:D7 H1,H2,H3",
        &["insert C3:C7 right"],
        Some("s1 B3:E7 H1,H12,H2,H3"),
    ),
    (
        "shift_left_column",
        "s1 B3:D7 H1,H2,H3",
        &["delete C3:C7 left"],
        Some("s1 B3:C7 H1,H3"),
    ),
    (
        "delete_from_above",
        "s1 B3:D7 H1,H2,H3",
        &["delete rows 2:5"],
        None,
    ),
    (
        "insert_two_columns",
        "s1 B3:D7 H1,H2,H3",
        &["insert columns C:D"],
        Some("s1 B3:F7 H1,H12,H13,H2,H3"),
    ),
    (
        "insert_column_twice",
        "s1 B3:D7 H1,H2,H3",
        &["insert columns C:C", "insert columns C:C"],
        Some("s1 B3:F7 H1,H13,H12,H2,H3"),
    ),
    (
        "insert_before_table",
        "s1 B3:D7 H1,H2,H3",
        &["insert columns B:B"],
        Some("s1 C3:E7 H1,H2,H3"),
    ),
    (
        "insert_after_table",
        "s1 B3:D7 H1,H2,H3",
        &["insert columns E:E"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "column_moved_inside",
        "s1 B3:D7 H1,H2,H3",
        &["move columns B:B before D"],
        Some("s1 B3:D7 H2,H1,H3"),
    ),
    (
        "column_moved_out",
        "s1 B3:D7 H1,H2,H3",
        &["move columns C:C before H"],
        None,
    ),
    (
        "column_moved_in",
        "s1 B3:D7 H1,H2,H3",
        &["move columns G:G before C"],
        None,
    ),
    (
        "all_columns_moved",
        "s1 B3:D7 H1,H2,H3",
        &["move columns B:D before H"],
        Some("s1 E3:G7 H1,H2,H3"),
    ),
    (
        "all_rows_moved",
        "s1 B3:D7 H1,H2,H3",
        &["move rows 3:7 before 13"],
        Some("s1 B8:D12 H1,H2,H3"),
    ),
    ("sort_with_part", "s1 B3:D7 H1,H2,H3", &["sort B5:D9"], None),
    (
        "totals_delete_row",
        "s1 B3:D8 totals H1,H2,H3",
        &["delete rows 8:8"],
        Some("s1 B3:D7 H1,H2,H3"),
    ),
    (
        "totals_delete_last_two",
        "s1 B3:D8 totals H1,H2,H3",
        &["delete rows 7:8"],
        Some("s1 B3:D6 H1,H2,H3"),
    ),
    (
        "totals_insert_at_row",
        "s1 B3:D8 totals H1,H2,H3",
        &["insert rows 8:8"],
        Some("s1 B3:D9 totals H1,H2,H3"),
    ),
    (
        "totals_row_moved",
        "s1 B3:D8 totals H1,H2,H3",
        &["move rows 8:8 before 5"],
        None,
    ),
    (
        "plain_delete_first",
        "s1 B4:D7 no-header H1,H2,H3",
        &["delete rows 4:4"],
        Some("s1 B4:D6 no-header H1,H2,H3"),
    ),
    (
        "plain_insert_at_first",
        "s1 B4:D7 no-header H1,H2,H3",
        &["insert rows 4:4"],
        Some("s1 B5:D8 no-header H1,H2,H3"),
    ),
    (
        "plain_delete_all",
        "s1 B4:D7 no-header H1,H2,H3",
        &["delete rows 4:7"],
        Some(""),
    ),
    (
        "insert_column_words",
        "s1 B3:D7 Sales total,H2,H3",
        &["insert columns C:C"],
        Some("s1 B3:E7 Sales total,Column1,H2,H3"),
    ),
    (
        "insert_column_number",
        "s1 B3:D7 Year 9,H2,H3",
        &["insert columns C:C"],
        Some("s1 B3:E7 Year 9,Year 10,H2,H3"),
    ),
];

type NewHeader = (&'static str, &'static str, &'static str);

/// The header to the left of a new column, the new one, and the one that Excel
/// takes instead when that is in use.
const NEW_HEADERS: &[NewHeader] = &[
    ("Q4", "Q1", "Q42"),
    ("Qtr 2", "Qtr 3", "Qtr 22"),
    ("Jan", "Feb", "Jan2"),
    ("Monday", "Tuesday", "Monday2"),
    ("Item 09", "Item 10", "Item 092"),
    ("Item 99", "Item 100", "Item 992"),
    ("2024", "2025", "20242"),
    ("9 lives", "10 lives", "9 lives2"),
    ("v1.9", "v1.10", "v1.92"),
    ("a-1", "a-2", "a-12"),
    ("Column1", "Column2", "Column12"),
    ("Column7", "Column8", "Column72"),
    ("Rate (2)", "Column1", "Column2"),
    ("H1 ", "H2", "H1 2"),
    ("5%", "Column1", "Column2"),
    ("1st", "2nd", "1st2"),
];

/// Texts put into the header `H1,H2,H3` of `B3:D7`, and Excel's names afterwards.
type Typed = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

const TYPED: &[Typed] = &[
    ("type_header", &[("C3", "Price")], &["H1", "Price", "H3"]),
    ("type_same", &[("C3", "H1")], &["H1", "H12", "H3"]),
    ("type_same_case", &[("C3", "h1")], &["H1", "h12", "H3"]),
    (
        "type_same_twice",
        &[("C3", "H1"), ("D3", "H1")],
        &["H1", "H12", "H13"],
    ),
    ("type_own_case", &[("C3", "h2")], &["H1", "h2", "H3"]),
    ("type_number", &[("C3", "2024.5")], &["H1", "2024.5", "H3"]),
    (
        "type_blank_twice",
        &[("C3", ""), ("D3", "")],
        &["H1", "Column1", "Column2"],
    ),
    (
        "type_spaces",
        &[("C3", "  Qty  ")],
        &["H1", "  Qty  ", "H3"],
    ),
    (
        "type_lines",
        &[("C3", "Two\nlines")],
        &["H1", "Two\nlines", "H3"],
    ),
    ("type_signs", &[("C3", "a[b]#'@")], &["H1", "a[b]#'@", "H3"]),
    (
        "type_column_taken",
        &[("B3", "Column1"), ("C3", "")],
        &["Column1", "Column2", "H3"],
    ),
    (
        "paste_over_header",
        &[("C3", "P"), ("D3", "H1")],
        &["H1", "P", "H12"],
    ),
    ("cut_text_onto_header", &[("C3", "P")], &["H1", "P", "H3"]),
    ("cut_one_header", &[("C3", "")], &["H1", "Column1", "H3"]),
    (
        "cut_header_onto_header",
        &[("B3", "H2"), ("C3", "")],
        &["H2", "Column1", "H3"],
    ),
];

fn columns(names: &[&str]) -> TableColumns {
    let columns = names
        .iter()
        .enumerate()
        .map(|(position, name)| TableColumn {
            id: ColumnId::new(&format!("c{position}")).unwrap(),
            name: HeaderText::new(name).unwrap(),
            formula: None,
            hidden_total: None,
        });

    TableColumns::new(columns.collect()).unwrap()
}

fn table(name: &str, words: &str) -> ObjectChange {
    let mut parts = words.splitn(3, ' ');
    let (sheet_name, at) = (parts.next().unwrap(), parts.next().unwrap());
    let rest = parts.next().unwrap();
    let (flag, names) = match rest.split_once(' ') {
        Some((flag @ ("totals" | "no-header"), names)) => (flag, names),
        _ => ("", rest),
    };

    ObjectChange::Put {
        scope: ObjectScope::Sheet(sheet(sheet_name)),
        object: DocumentObject::Table(Box::new(Table {
            id: ObjectId::new(name).unwrap(),
            name: TableName::new(name).unwrap(),
            area: area(at),
            hides_header: flag == "no-header",
            has_totals: flag == "totals",
            columns: columns(&names.split(',').collect::<Vec<_>>()),
            style: None,
            filter: None,
            sort_keys: None,
        })),
    }
}

fn with(objects: Vec<ObjectChange>) -> Document {
    let mut document = empty_document();
    document
        .change_as_this_person(ObjectChanges::new(objects).unwrap().into())
        .unwrap();
    document
}

fn names(table: &Table) -> Vec<&str> {
    let columns = table.columns.as_slice().iter();

    columns.map(|column| column.name.as_str()).collect()
}

/// As in [`RECORDED`].
fn described(document: &Document) -> String {
    let all = objects(document);
    let Some((ObjectScope::Sheet(sheet_id), object)) = all.first() else {
        return String::new();
    };
    let DocumentObject::Table(table) = object else {
        return String::new();
    };

    let column = |cell: CellPos| char::from(b'A' + u8::try_from(cell.col.index()).unwrap());
    let place = |cell: CellPos| format!("{}{}", column(cell), cell.row.index() + 1);
    let header = if table.hides_header { " no-header" } else { "" };
    let totals = if table.has_totals { " totals" } else { "" };

    format!(
        "{} {}:{}{header}{totals} {}",
        sheet_id.as_str(),
        place(table.area.first()),
        place(table.area.last()),
        names(table).join(",")
    )
}

type FilteredCase = (&'static str, &'static str, Option<&'static str>);

/// Recorded in Excel 16.0 (build 20625): the table B2:D8 was sorted by its column
/// C and shows only the rows with more than 2 there. An edit, the table's area
/// afterwards, and the column of the condition and the sort key, if they are left.
/// Without the condition, Excel does the same with the sort key.
const FILTERED: &[FilteredCase] = &[
    ("delete C2:C8 left", "B2:C8", None),
    ("delete columns C:C", "B2:C8", None),
    ("move columns C:C before B", "B2:D8", None),
    ("insert C2:C8 right", "B2:E8", Some("D")),
    ("insert columns C:C", "B2:E8", Some("D")),
    ("insert columns B:B", "C2:E8", Some("D")),
    ("delete B2:B8 left", "B2:C8", Some("B")),
];

#[test]
fn a_filter_and_a_sort_key_go_with_their_column_as_in_excel() {
    for (words, area_after, column_after) in FILTERED {
        let mut start = table("T", "s1 B2:D8 H1,H2,H3");
        let ObjectChange::Put {
            object: DocumentObject::Table(sorted),
            ..
        } = &mut start
        else {
            unreachable!()
        };
        sorted.filter = Some(crate::from_json(
            r#"{"columns":[{"columnId":"c1","condition":{"compare":{"first":{"operator":"greater","operand":{"number":2}}}}}]}"#,
        )
        .unwrap());
        sorted.sort_keys =
            Some(crate::from_json(r#"[{"columnId":"c1","by":{"value":{}}}]"#).unwrap());

        let mut document = with(vec![start]);
        edit(&mut document, words).unwrap();

        let all = objects(&document);
        let DocumentObject::Table(after) = &all[0].1 else {
            unreachable!()
        };
        let column_of = |id: &ColumnId| {
            let place = after
                .columns
                .as_slice()
                .iter()
                .position(|own| own.id == *id);
            let index = after.area.first().col.index() + u32::try_from(place.unwrap()).unwrap();
            char::from(b'A' + u8::try_from(index).unwrap()).to_string()
        };
        let conditions = after.filter.as_ref().unwrap().columns.as_slice();
        let keys = after.sort_keys.iter().flat_map(TableSortKeys::as_slice);

        assert_eq!(after.area, area(area_after), "{words}");
        assert_eq!(
            conditions
                .first()
                .map(|own| column_of(&own.column_id))
                .as_deref(),
            *column_after,
            "{words}: condition"
        );
        assert_eq!(
            keys.map(|key| column_of(&key.column_id)).next().as_deref(),
            *column_after,
            "{words}: sort key"
        );
    }
}

/// An edit, the formula of the column and the hidden total afterwards.
type EditOfFormulas = (&'static str, &'static str, &'static str);

/// The table B3:D8 with `=B4*2+F4+$H$1+F20` in its column D and a hidden total `=C9/2`.
const WITH_FORMULAS: &[EditOfFormulas] = &[
    ("insert rows 1:1", "=B5*2+F5+$H$2+F21", "=C10/2"),
    ("insert rows 4:4", "=B4*2+F4+$H$1+F20", "=C10/2"),
    ("insert rows 6:6", "=B4*2+F4+$H$1+F21", "=C10/2"),
    ("delete rows 4:4", "=B4*2+F4+$H$1+F20", "=C8/2"),
    ("insert columns B:B", "=C4*2+G4+$I$1+G20", "=D9/2"),
    ("insert columns C:C", "=B4*2+G4+$I$1+G20", "=D9/2"),
    ("delete columns F:F", "=B4*2+#REF!+$G$1+#REF!", "=C9/2"),
    ("cut B3:D8 to K3", "=K4*2+F4+$H$1+F20", "=C9/2"),
    // The first cell leaves the table, and what it reads goes along with it.
    ("cut D4:D4 to K9", "=B4*2+F4+$H$1+F20", "=C9/2"),
];

#[test]
fn the_formulas_of_a_column_follow_moved_cells() {
    for (words, formula, total) in WITH_FORMULAS {
        let columns = r#"[{"id":"c0","name":"H1"},
            {"id":"c1","name":"H2","hiddenTotal":{"formula":"=C9/2"}},
            {"id":"c2","name":"H3","formula":"=B4*2+F4+$H$1+F20"}]"#;
        let mut document = empty_document();
        document
            .change_from_json(&format!(
                r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t","name":"T","area":"B3:D8","columns":{columns}}}}}]"#
            ))
            .unwrap();
        edit(&mut document, words).unwrap();

        let all = objects(&document);
        let DocumentObject::Table(after) = &all[0].1 else {
            unreachable!()
        };
        let texts: Vec<_> = after
            .columns
            .as_slice()
            .iter()
            .flat_map(TableColumn::formulas)
            .map(|text| text.as_str())
            .collect();
        assert_eq!(texts, [*total, *formula], "{words}");
    }
}

#[test]
fn a_shown_totals_row_has_no_hidden_total() {
    let put = |has_totals: bool| {
        let json = format!(
            r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t","name":"T","area":"B2:B8","totals":{has_totals},"columns":[{{"id":"c0","name":"H1","hiddenTotal":{{"function":"sum"}}}}]}}}}]"#
        );
        empty_document().change_from_json(&json)
    };

    assert!(put(false).is_ok());
    assert!(put(true).is_err());
}

/// The buttons are in the header row.
#[test]
fn a_table_without_a_header_has_no_filter() {
    let put = |hides_header: bool| {
        let json = format!(
            r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t","name":"T","area":"B2:B8","hideHeader":{hides_header},"columns":[{{"id":"c0","name":"H1"}}],"filter":{{"columns":[]}}}}}}]"#
        );
        empty_document().change_from_json(&json)
    };

    assert!(put(false).is_ok());
    assert!(put(true).is_err());
}

#[test]
fn a_table_follows_moved_cells_as_in_excel() {
    let mut wrong = Vec::new();
    for (name, start, edits, recorded) in RECORDED {
        let mut document = with(vec![table("T", start)]);
        let done: Result<Vec<_>, _> = edits
            .iter()
            .map(|words| edit(&mut document, words))
            .collect();

        let found = done.ok().map(|_| described(&document));
        if found.as_deref() != *recorded {
            wrong.push(format!("{name}: {found:?}, Excel: {recorded:?}"));
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_new_column_goes_on_from_the_header_to_its_left() {
    let mut wrong = Vec::new();
    for (left, next, next_when_taken) in NEW_HEADERS {
        let mut document = with(vec![table("T", &format!("s1 B3:C6 {left},Last"))]);
        for expected in [next, next_when_taken] {
            edit(&mut document, "insert columns C:C").unwrap();

            let all = objects(&document);
            let DocumentObject::Table(after) = &all[0].1 else {
                panic!()
            };
            if names(after)[1] != *expected {
                wrong.push(format!("{left}: {:?}, Excel: {expected}", names(after)));
            }
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_typed_header_renames_its_column_and_the_undo_takes_it_back() {
    for (name, typed, recorded) in TYPED {
        let mut document = with(vec![table("T", "s1 B3:D7 H1,H2,H3")]);
        let before = objects(&document);
        let texts: Vec<_> = typed.iter().map(|(at, text)| (cell(at), *text)).collect();

        let headers = document.type_headers(&sheet("s1"), &texts);
        let renamed = ObjectChanges::new(headers.tables).unwrap_or_default();
        let undo = document.change_as_this_person(renamed.into()).unwrap();

        let all = objects(&document);
        let DocumentObject::Table(after) = &all[0].1 else {
            panic!()
        };
        assert_eq!(names(after), *recorded, "{name}");
        for (at, _) in &texts {
            let shown = headers.shown.iter().find(|(header, _)| header == at);
            let position = after.header_at(*at).unwrap();
            assert_eq!(shown.unwrap().1.as_str(), recorded[position], "{name}");
        }

        document.change_as_this_person(undo).unwrap();
        assert_eq!(objects(&document), before, "{name}");
    }
}

#[test]
fn of_two_texts_for_one_header_the_later_one_counts() {
    let document = with(vec![table("T", "s1 B3:D7 H1,H2,H3")]);
    let typed = [
        (cell("C3"), "Net"),
        (cell("D3"), "Gross"),
        (cell("C3"), "Net"),
    ];

    let headers = document.type_headers(&sheet("s1"), &typed);
    let shown: Vec<_> = headers
        .shown
        .iter()
        .map(|(_, name)| name.as_str())
        .collect();
    assert_eq!(shown, ["Net", "Gross"]);
}

/// Recorded in Excel: it keeps the first data row and empties it.
#[test]
fn removing_every_data_row_leaves_one_empty_row() {
    let rows = |first: u32, last: u32| Lines::between(Axis::Row, first - 1, last - 1).unwrap();
    let cases = [
        (
            "s1 B3:D7 H1,H2,H3",
            rows(4, 7),
            vec![rows(5, 7)],
            vec!["B4:D4"],
        ),
        (
            "s1 B3:D7 H1,H2,H3",
            rows(4, 9),
            vec![rows(5, 9)],
            vec!["B4:D4"],
        ),
        (
            "s1 B3:D8 totals H1,H2,H3",
            rows(4, 7),
            vec![rows(5, 7)],
            vec!["B4:D4"],
        ),
        ("s1 B3:D7 H1,H2,H3", rows(4, 6), vec![rows(4, 6)], vec![]),
        ("s1 B3:D7 H1,H2,H3", rows(3, 7), vec![rows(3, 7)], vec![]),
        (
            "s1 B4:D7 no-header H1,H2,H3",
            rows(4, 7),
            vec![rows(4, 7)],
            vec![],
        ),
    ];

    for (start, removed, expected, cleared) in cases {
        let document = with(vec![table("T", start)]);
        let plan = document.rows_to_remove(&sheet("s1"), removed);

        assert_eq!(plan.removed, expected, "{start}");
        assert_eq!(
            plan.cleared,
            cleared.into_iter().map(area).collect::<Vec<_>>(),
            "{start}"
        );
    }

    let mut document = with(vec![table("T", "s1 B3:D7 H1,H2,H3")]);
    let refusal = edit(&mut document, "delete rows 4:7").unwrap_err();
    assert!(matches!(refusal, ObjectRefusal::RemovesTableRows(_)));
}

fn merge(at: &str) -> ObjectChange {
    ObjectChange::Put {
        scope: ObjectScope::Sheet(sheet("s1")),
        object: DocumentObject::Merge(Merge {
            id: ObjectId::new("m").unwrap(),
            area: MergeArea::new(area(at)).unwrap(),
        }),
    }
}

#[test]
fn tables_overlap_neither_each_other_nor_a_merge() {
    let mut document = with(vec![table("T", "s1 B3:D7 H1,H2,H3"), merge("G4:H4")]);

    let mut refused = |at: &str| {
        let change = ObjectChanges::new(vec![table("U", at)]).unwrap();
        document.change_as_this_person(change.into()).err()
    };
    assert!(matches!(
        refused("s1 D7:E9 a,b"),
        Some(DocumentRefusal::Object(ObjectRefusal::OverlapsTable(_)))
    ));
    assert!(matches!(
        refused("s1 G3:H7 a,b"),
        Some(DocumentRefusal::Object(ObjectRefusal::OverlapsMerge(_)))
    ));
    assert!(matches!(
        refused("s1 L3:M7 a"),
        Some(DocumentRefusal::Object(
            ObjectRefusal::TableDoesntFitItsArea(_)
        ))
    ));
    assert!(matches!(
        refused("s1 L3:M3 a,b"),
        Some(DocumentRefusal::Object(
            ObjectRefusal::TableDoesntFitItsArea(_)
        ))
    ));
    assert_eq!(refused("s1 E3:F7 a,b"), None);
}

/// Excel lets the table that was cut vanish without a word. We refuse the edit.
#[test]
fn a_table_or_a_merge_is_not_put_onto_a_table() {
    let mut document = with(vec![
        table("T", "s1 B3:D7 H1,H2,H3"),
        table("U", "s1 G3:H7 a,b"),
        merge("K1:L1"),
    ]);
    let before = objects(&document);

    for words in ["cut B3:D7 to F5", "cut K1:L1 to C5"] {
        let refusal = edit(&mut document, words).unwrap_err();
        assert!(
            matches!(refusal, ObjectRefusal::OverlapsTable(_)),
            "{words}"
        );
    }

    let onto_table = ObjectChanges::new(vec![merge("D7:E7")]).unwrap();
    let refusal = document
        .change_as_this_person(onto_table.into())
        .unwrap_err();
    assert!(matches!(
        refusal,
        DocumentRefusal::Object(ObjectRefusal::OverlapsTable(_))
    ));
    assert_eq!(objects(&document), before);
}

#[test]
fn a_merge_goes_where_it_meets_a_table_that_somebody_else_made() {
    let the_table = || table("T", "s1 B3:D7 H1,H2,H3");
    let alone = objects(&with(vec![the_table()]));

    for made_by in [MadeBy::Undo, MadeBy::Peer] {
        for (there, arriving) in [(the_table(), merge("D7:E7")), (merge("D7:E7"), the_table())] {
            let mut document = with(vec![there]);
            let before = objects(&document);

            let arrived = ObjectChanges::new(vec![arriving]).unwrap();
            let changed = document.change_tabs_and_objects(Vec::new(), arrived, made_by);
            assert_eq!(objects(&document), alone, "{made_by:?}");

            let (_, undo) = changed.unwrap();
            document.change_as_this_person(undo.into()).unwrap();
            assert_eq!(objects(&document), before, "{made_by:?}");
        }
    }
}

#[test]
fn what_was_there_first_stays_when_somebody_else_puts_another_one_there() {
    let put = |kind: &str, object: &str| {
        let change = format!(r#"{{"type":"{kind}","sheetId":"s1","put":{object}}}"#);
        crate::from_json::<ObjectChange>(&change).unwrap()
    };
    let note = |id: &str, cell: &str| {
        let object = format!(r#"{{"id":"{id}","cell":"{cell}","text":"{id}"}}"#);
        put("note", &object)
    };
    let merged = |id: &str, area: &str| {
        let object = format!(r#"{{"id":"{id}","area":"{area}"}}"#);
        put("merge", &object)
    };

    for (there, arriving, staying) in [
        (
            note("n2", "B2"),
            vec![note("n1", "B2"), note("n3", "C3")],
            vec![note("n2", "B2"), note("n3", "C3")],
        ),
        (
            merged("m2", "B2:C3"),
            vec![merged("m1", "C3:D4")],
            vec![merged("m2", "B2:C3")],
        ),
        // The second gives way to the first, so the third has room.
        (
            note("n", "A1"),
            vec![
                merged("m1", "B2:C3"),
                merged("m2", "C3:D4"),
                merged("m3", "D4:E5"),
            ],
            vec![
                note("n", "A1"),
                merged("m1", "B2:C3"),
                merged("m3", "D4:E5"),
            ],
        ),
    ] {
        let mut document = with(vec![there]);
        let arrived = ObjectChanges::new(arriving).unwrap();
        document
            .change_tabs_and_objects(Vec::new(), arrived, MadeBy::Peer)
            .unwrap();
        assert_eq!(objects(&document), objects(&with(staying)));
    }
}

/// The merge only moves along with its row, so nothing but the undo knows where it was.
#[test]
fn a_merge_in_a_row_that_a_peer_moves_into_a_table_comes_back_with_the_undo() {
    let mut document = with(vec![table("T", "s1 B3:D7 H1,H2,H3"), merge("B10:C10")]);
    let before = objects(&document);
    let sheet_id = sheet("s1");
    let row = Lines::new(Axis::Row, 9, 1).unwrap();
    let into_table = Shift::Lines(LineShift::Move(LineMove::new(row, 4).unwrap()));
    let moved = MovedCells::on_sheet(&sheet_id, into_table).made_by(MadeBy::Peer);
    let make = |document: &mut Document| {
        let nothing_else = ObjectChanges::default();
        document.move_objects(&moved, nothing_else, &A1Text)
    };

    let outcome = make(&mut document).unwrap();
    assert_eq!(described(&document), "s1 B3:D8 H1,H2,H3");
    assert_eq!(objects(&document).len(), 1);
    document.take_back_objects(outcome);
    assert_eq!(objects(&document), before);

    let lost = make(&mut document).unwrap().not_restored_by_moving_back;
    let back = moved.reversed().made_by(MadeBy::Undo);
    document.move_objects(&back, lost, &A1Text).unwrap();
    assert_eq!(objects(&document), before);
}

/// Excel refuses a name spelled like a table on every sheet.
#[test]
fn a_name_is_spelled_like_no_table_and_unlike_the_others_in_its_scope() {
    let name = |id: &str, scope: ObjectScope, text: &str| ObjectChange::Put {
        scope,
        object: DocumentObject::DefinedName(
            crate::from_json(&format!(
                r#"{{"id":"{id}","name":"{text}","target":{{"formula":"=1"}}}}"#
            ))
            .unwrap(),
        ),
    };
    let on_sheet = |sheet_name| ObjectScope::Sheet(sheet(sheet_name));
    let mut document = with(vec![
        table("Sales", "s1 B3:D7 H1,H2,H3"),
        name("n1", ObjectScope::Workbook, "Rate"),
        name("n1", on_sheet("s1"), "rate"),
        name("n1", on_sheet("Other"), "RATE"),
    ]);

    for (scope, text) in [
        (ObjectScope::Workbook, "sales"),
        (on_sheet("s1"), "SALES"),
        (on_sheet("Other"), "Sales"),
        (ObjectScope::Workbook, "RATE"),
        (on_sheet("s1"), "Rate"),
    ] {
        let change = ObjectChanges::new(vec![name("n2", scope, text)]).unwrap();
        let refusal = document.change_as_this_person(change.into()).unwrap_err();
        assert!(
            matches!(
                refusal,
                DocumentRefusal::Object(ObjectRefusal::NameTaken(_))
            ),
            "{text}"
        );
    }
}
