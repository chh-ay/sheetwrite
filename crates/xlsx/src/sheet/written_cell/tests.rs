use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;
use sheetwrite_base::value::CellError;

use super::{write_cell, write_value, WrittenCell, WrittenFormula, WrittenValue};
use crate::workbook::tests::read_sheet;

const FIRST_COLUMN: u32 = 0;

type Content<'a> = (Option<WrittenFormula<'a>>, WrittenValue<'a>);

fn position(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

/// Writes one cell into each row of column A, reads the sheet and gives each cell without its
/// place.
fn read_back(cells: &[Content<'_>]) -> Vec<String> {
    let mut rows = String::new();
    for (row, (formula, value)) in (0..).zip(cells) {
        rows.push_str("<row>");
        let cell = WrittenCell {
            style: 1,
            formula: *formula,
            ..WrittenCell::new(position(row, FIRST_COLUMN), *value)
        };
        write_cell(&mut rows, "", &cell);
        rows.push_str("</row>");
    }

    let (read, problems) = read_sheet(&rows).unwrap();
    assert_eq!(problems, []);
    (0..)
        .zip(read)
        .map(|(row, cell)| {
            let place = format!("{row},{FIRST_COLUMN} 1 ");
            cell.strip_prefix(&place).unwrap().to_owned()
        })
        .collect()
}

#[test]
fn every_number_reads_back_the_same() {
    let numbers = [
        0.0,
        -0.0,
        0.1,
        -1.5,
        1e-9,
        1e-10,
        1.5e300,
        f64::MAX,
        f64::MIN_POSITIVE,
        1e20,
        1e21,
        123_456_789_012_345_680_000.0,
        9_007_199_254_740_991.0,
    ];
    let cells = numbers.map(|number| (None, WrittenValue::Number(number)));

    assert_eq!(read_back(&cells), numbers.map(|number| number.to_string()));

    let subnormal = (None, WrittenValue::Number(5e-324));
    assert_eq!(read_back(&[subnormal]), ["0"], "as Excel reads it");

    let without_a_number = [f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
    let cells = without_a_number.map(|number| (None, WrittenValue::Number(number)));
    assert_eq!(read_back(&cells), ["#NUM!"; 3]);
}

/// Without the mark, other programs may leave the space out.
#[test]
fn a_result_with_space_at_an_end_is_marked() {
    let spelled = |text| {
        let mut xml = String::new();
        write_value(&mut xml, "", WrittenValue::ResultText(text));
        xml
    };

    assert_eq!(spelled("a b"), "<v>a b</v>");
    assert_eq!(spelled(" a"), "<v xml:space=\"preserve\"> a</v>");
    assert_eq!(spelled("a "), "<v xml:space=\"preserve\">a </v>");
}

#[test]
fn every_text_reads_back_the_same_typed_or_as_a_result() {
    let texts = [
        "",
        " a  b ",
        "<b>&amp;\"'",
        "tab\tline\nreturn\r end",
        "\u{0}\u{1}\u{1f}\u{fffe}\u{ffff}",
        "_x000D_",
        "_x005F_x000D_ __x0041_",
        "_x00",
        "ü 漢 😀",
    ];

    let typed = texts.map(|text| (None, WrittenValue::TypedText(text)));
    assert_eq!(read_back(&typed), texts.map(|text| format!("{text:?}")));

    let filled = texts.map(|text| (None, WrittenValue::ResultText(text)));
    assert_eq!(read_back(&filled), texts.map(|text| format!("{text:?}")));

    let formula = Some(WrittenFormula::Normal("X"));
    let results = texts.map(|text| (formula, WrittenValue::ResultText(text)));
    assert_eq!(
        read_back(&results),
        texts.map(|text| format!("=X -> {text:?}"))
    );
}

#[test]
fn other_values_read_back_as_excel_saves_them() {
    let cells = [
        WrittenValue::Blank,
        WrittenValue::Bool(true),
        WrittenValue::Bool(false),
        WrittenValue::Error(CellError::Na),
        WrittenValue::Error(CellError::GettingData),
        WrittenValue::Error(CellError::Spill),
        WrittenValue::Error(CellError::Calc),
        WrittenValue::SharedText(1),
    ];

    assert_eq!(
        read_back(&cells.map(|value| (None, value))),
        [
            "blank",
            "true",
            "false",
            "#N/A",
            "#GETTING_DATA",
            "#VALUE!",
            "#VALUE!",
            "\"one \""
        ]
    );
}

#[test]
fn every_kind_of_formula_reads_back() {
    let one = WrittenValue::Number(1.0);
    let area = |last_row| Area::new(position(0, FIRST_COLUMN), position(last_row, FIRST_COLUMN));
    let text = "IF(A2<1,\"_x0041_\",B2)";

    let first_of = |formula| read_back(&[(Some(formula), one)]).remove(0);
    assert_eq!(
        first_of(WrittenFormula::Normal(text)),
        format!("={text} -> 1")
    );
    assert_eq!(
        first_of(WrittenFormula::Array {
            area: area(0),
            text
        }),
        format!("={text} array fills 1x1 -> 1")
    );
    assert_eq!(
        first_of(WrittenFormula::Spilling {
            area: area(0),
            text
        }),
        format!("={text} array marked fills 1x1 -> 1")
    );

    let shared = read_back(&[
        (
            Some(WrittenFormula::SharedFirst {
                index: 3,
                area: area(1),
                text,
            }),
            one,
        ),
        (Some(WrittenFormula::SharedUse { index: 3 }), one),
    ]);
    assert_eq!(
        shared,
        [
            format!("={text} shared 3 -> 1"),
            "= shared 3 -> 1".to_owned()
        ]
    );
}

#[test]
fn a_blocked_spill_is_marked_so_that_excel_tries_again() {
    let mut xml = String::new();
    let at = position(0, FIRST_COLUMN);
    let cell = WrittenCell {
        formula: Some(WrittenFormula::Spilling {
            area: Area::new(at, at),
            text: "_xlfn.SEQUENCE(3)",
        }),
        ..WrittenCell::new(at, WrittenValue::Error(CellError::Spill))
    };
    write_cell(&mut xml, "", &cell);
    assert_eq!(
        xml,
        "<c r=\"A1\" cm=\"1\" t=\"e\"><f t=\"array\" aca=\"1\" ca=\"1\" ref=\"A1\">\
         _xlfn.SEQUENCE(3)</f><v>#VALUE!</v></c>"
    );
}

#[test]
fn a_cell_is_spelled_with_the_prefix_and_attributes_of_its_file() {
    let mut xml = String::new();
    let cell = WrittenCell {
        other_attributes: " ph=\"1\"",
        formula: Some(WrittenFormula::Xml("<x:f>1+1</x:f>")),
        ..WrittenCell::new(position(9, 27), WrittenValue::Number(2.0))
    };
    write_cell(&mut xml, "x:", &cell);
    assert_eq!(
        xml,
        "<x:c r=\"AB10\" ph=\"1\"><x:f>1+1</x:f><x:v>2</x:v></x:c>"
    );

    xml.clear();
    let nothing = WrittenCell {
        other_attributes: "",
        formula: None,
        value: WrittenValue::Blank,
        ..cell
    };
    write_cell(&mut xml, "", &nothing);
    assert_eq!(xml, "");
}
