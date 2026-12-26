//! `#SPILL!` and `#CALC!`, which Excel shows only with the reason beside them.

use sheetwrite_base::place::Area;
use sheetwrite_base::value::CellError;

use super::copies::{read_sheets, value_at, Value};
use super::{at, cell, open, part, plain_sheet, write_sheet};
use crate::sheet::ErrorReason;
use crate::sheet::SpillObstacle;
use crate::sheet::WrittenCell;
use crate::sheet::WrittenFormula;
use crate::sheet::WrittenValue;
use crate::workbook::tests::kept_differently;

const SPILL: WrittenValue<'_> = WrittenValue::Error(CellError::Spill);
const CALC: WrittenValue<'_> = WrittenValue::Error(CellError::Calc);

fn blocked(address: &str, by: SpillObstacle) -> WrittenCell<'_> {
    WrittenCell {
        formula: Some(WrittenFormula::Spilling {
            area: Area::new(at(address), at(address)),
            text: "_xlfn.SEQUENCE(3,2)",
        }),
        error_reason: Some(ErrorReason::BlockedSpill {
            by,
            rows: 3,
            columns: 2,
        }),
        ..cell(address, SPILL)
    }
}

/// The numbers are those that Excel 365 writes for the same cells.
#[test]
fn each_error_says_why_it_is_there_and_equal_ones_share_it() {
    let normal = |address, error_reason, value| WrittenCell {
        formula: Some(WrittenFormula::Normal("A1")),
        error_reason,
        ..cell(address, value)
    };
    let cells = [
        cell("A1", CALC),
        cell("B1", CALC),
        normal("C1", None, SPILL),
        normal("D1", Some(ErrorReason::Calculation(3)), CALC),
        blocked("A2", SpillObstacle::Cells),
        blocked("B3", SpillObstacle::SheetEdge),
    ];

    let file = write_sheet(&plain_sheet(), &cells).unwrap();

    let values = part(&file, "xl/richData/rdrichvalue.xml");
    assert!(
        values.ends_with(concat!(
            " count=\"5\"><rv s=\"0\"><v>13</v><v>0</v></rv><rv s=\"1\"><v>8</v><v>1</v></rv>",
            "<rv s=\"0\"><v>13</v><v>3</v></rv><rv s=\"2\"><v>1</v><v>8</v><v>2</v><v>1</v></rv>",
            "<rv s=\"2\"><v>0</v><v>8</v><v>0</v><v>3</v></rv></rvData>",
        )),
        "{values}"
    );
    let sheet = part(&file, "xl/worksheets/sheet1.xml");
    for written in [
        "<c r=\"A1\" vm=\"1\" t=\"e\"><v>#VALUE!</v></c><c r=\"B1\" vm=\"1\" t=\"e\">",
        "<c r=\"A2\" vm=\"4\" cm=\"1\" t=\"e\"><f t=\"array\" aca=\"1\" ca=\"1\" ref=\"A2\">",
    ] {
        assert!(sheet.contains(written), "{sheet}");
    }

    let sheets = read_sheets(
        &mut crate::workbook::WorkbookReader::open(
            std::io::Cursor::new(file.as_slice()),
            &crate::error::Limits::default(),
        )
        .unwrap(),
    )
    .unwrap();
    for (address, error) in [
        ("A1", CellError::Calc),
        ("C1", CellError::Spill),
        ("A2", CellError::Spill),
    ] {
        assert_eq!(
            value_at(&sheets[0], at(address)),
            Some(&Value::Error(error))
        );
    }
    assert_eq!(kept_differently(open(file).problems()), []);
}

/// Without the mark, Excel keeps the saved result of `=NOW()` until someone edits the formula.
#[test]
fn a_formula_that_is_always_calculated_is_marked() {
    let always = |address, formula| WrittenCell {
        formula: Some(formula),
        is_always_calculated: true,
        ..cell(address, WrittenValue::Number(1.0))
    };
    let area = Area::new(at("B1"), at("B1"));
    let array = WrittenFormula::Array {
        area,
        text: "NOW()",
    };
    let cells = [
        always("A1", WrittenFormula::Normal("NOW()")),
        always("B1", array),
    ];

    let file = write_sheet(&plain_sheet(), &cells).unwrap();

    let sheet = part(&file, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<f ca=\"1\">NOW()</f>"), "{sheet}");
    assert!(
        sheet.contains("<f t=\"array\" aca=\"1\" ca=\"1\" ref=\"B1\">"),
        "{sheet}"
    );
}
