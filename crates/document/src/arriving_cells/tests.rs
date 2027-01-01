use super::*;
use crate::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource, NewFormula};
use crate::cell_block::{BlockSize, CellOffset};
use crate::record::{from_json, OnDemandCode};

/// Two sheets, and two styles in the list.
fn arriving(cells_of_orders: &str) -> ArrivingCells {
    let text = format!(
        r#"{{"version":1,"styles":[{{}},{{"font":{{"bold":true}}}}],"sheets":[{{"sheetId":"s1","name":"Orders","cells":[{cells_of_orders}]}},{{"sheetId":"s2","name":"Rates 2027","cells":["B2"]}}]}}"#
    );
    let head = DocumentHead::from_json(&text, OnDemandCode::Loaded).unwrap();
    ArrivingCells::of(&head, 100)
}

fn cell(name: &str) -> CellPos {
    from_json(&format!(r#""{name}""#)).unwrap()
}

/// A block whose last cell has this content and this style.
fn block(
    [rows, columns]: [u32; 2],
    style: u32,
    source: impl FnOnce(&mut CellBlockBuilder) -> CellSource,
) -> Vec<u8> {
    let size = BlockSize::new(rows, columns).unwrap();
    let mut builder = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();
    let last = CellOffset {
        row: rows - 1,
        column: columns - 1,
    };
    let content = source(&mut builder);
    builder.set_content(last, content).unwrap();
    builder.set_style(last, style).unwrap();
    builder.finish().to_bytes()
}

fn numbers(size: [u32; 2], number: f64) -> Vec<u8> {
    block(size, 0, |_| CellSource::Number(number))
}

/// One cell with a formula that fills this area, and these results of it. `is_array` is for
/// Ctrl+Shift+Enter.
fn filling([rows, columns]: [u32; 2], is_array: bool, results: &[&str]) -> Vec<u8> {
    let area = BlockSize::new(rows, columns).unwrap();
    block([1, 1], 0, |own| {
        let text = own.add_text("=C1:C9*2").unwrap();
        let formula = own.add_formula(NewFormula {
            text,
            held_spill: (!is_array).then_some(area),
            saved: None,
        });
        let id = formula.unwrap();
        if is_array {
            own.set_array_area(id, area).unwrap();
        }
        let saved: Vec<_> = results
            .iter()
            .map(|result| CellSource::Text(own.add_text(result).unwrap()))
            .collect();
        if !saved.is_empty() {
            own.set_filled_results(id, &saved).unwrap();
        }
        CellSource::Formula(id)
    })
}

fn add(cells: &mut ArrivingCells, at: &str, bytes: &[u8]) -> Result<(), String> {
    let orders = from_json(r#""s1""#).unwrap();
    let added = cells.add(&orders, cell(at), bytes);
    added.map_err(|problem| problem.message)
}

#[test]
fn blocks_come_in_any_order_and_each_sheet_gets_its_own() {
    let mut cells = arriving(r#""A1","A3","C1""#);
    let rates: SheetId = from_json(r#""s2""#).unwrap();

    add(&mut cells, "C1", &numbers([5, 1], 3.0)).unwrap();
    cells
        .add(&rates, cell("B2"), &numbers([1, 1], 9.0))
        .unwrap();
    add(&mut cells, "A3", &numbers([1, 2], 2.0)).unwrap();
    add(&mut cells, "A1", &numbers([2, 2], 1.0)).unwrap();

    let sheets = cells.finish().unwrap();
    let last_number = |own: &CellBlock| {
        let cells = own.content().unwrap().columns().flatten();
        match cells.last() {
            Some(BlockCell::Number(number)) => number,
            other => panic!("{other:?}"),
        }
    };
    let found: Vec<_> = sheets
        .iter()
        .flat_map(|sheet| {
            let blocks = sheet.blocks.iter();
            blocks.map(|(first, own)| (sheet.sheet_id.as_str(), *first, last_number(own)))
        })
        .collect();
    assert_eq!(
        found,
        [
            ("s1", cell("A1"), 1.0),
            ("s1", cell("C1"), 3.0),
            ("s1", cell("A3"), 2.0),
            ("s2", cell("B2"), 9.0),
        ]
    );
}

#[test]
fn a_block_that_does_not_fit_is_refused_by_name() {
    let too_long = "x".repeat(32_768);
    let cases = [
        (
            "B7",
            numbers([1, 1], 1.0),
            "The document lists no block of cells that starts at Orders!B7.",
        ),
        (
            "XFD1",
            numbers([1, 2], 1.0),
            "The cells at Orders!XFD1 go past Excel's last row or column.",
        ),
        (
            "A1048576",
            numbers([2, 1], 1.0),
            "The cells at Orders!A1048576 go past Excel's last row or column.",
        ),
        (
            "A1",
            numbers([101, 1], 1.0),
            "The document has more than 100 cells.",
        ),
        (
            "A1",
            b"no block".to_vec(),
            "The block of cells at Orders!A1 isn't a packed block of cells.",
        ),
        (
            "A3",
            block([2, 3], 3, |_| CellSource::Number(1.0)),
            "Orders!C4 has the style 3, and the document lists 2.",
        ),
        (
            "A3",
            block([2, 3], 0, |_| CellSource::NotLoaded),
            "Orders!C4 is marked as not loaded, and a document can't hold that.",
        ),
        (
            "A3",
            block([2, 3], 0, |own| {
                CellSource::Text(own.add_text(&too_long).unwrap())
            }),
            "Orders!C4 has 32768 characters, and a cell can have 32767.",
        ),
    ];

    for (at, bytes, message) in cases {
        let mut cells = arriving(r#""A1","A3","XFD1","A1048576""#);
        assert_eq!(add(&mut cells, at, &bytes).unwrap_err(), message);
    }

    let mut cells = arriving(r#""A1""#);
    let unknown = from_json(r#""s9""#).unwrap();
    let refused = cells.add(&unknown, cell("A1"), &numbers([1, 1], 1.0));
    assert_eq!(
        refused.unwrap_err().message,
        r#"The document has no sheet "s9"."#
    );
}

/// The last style of the list, and what only a calculated workbook has.
#[test]
fn a_saved_result_and_the_last_style_are_taken() {
    let mut cells = arriving(r#""A1""#);
    let saved = block([1, 1], 2, |own| {
        let text = own.add_text("=SEQUENCE(2)").unwrap();
        let formula = NewFormula {
            text,
            held_spill: BlockSize::new(2, 1),
            saved: Some(CellSource::Number(1.0)),
        };
        CellSource::Formula(own.add_formula(formula).unwrap())
    });

    assert_eq!(add(&mut cells, "A1", &saved), Ok(()));
}

#[test]
fn a_formula_fills_only_cells_that_a_sheet_has() {
    let past_the_end = "fills cells past Excel's last row or column.";
    for (at, size) in [("XFD1", [1, 2]), ("A1048576", [2, 1])] {
        for is_array in [false, true] {
            let mut cells = arriving(r#""XFD1","A1048576""#);
            let refused = add(&mut cells, at, &filling(size, is_array, &[])).unwrap_err();
            assert_eq!(refused, format!("Orders!{at} {past_the_end}"));
        }
    }

    // Past the end of its block, and up to the last row.
    let mut cells = arriving(r#""A1048575""#);
    let fits = filling([2, 1], true, &["one", "two"]);
    assert_eq!(add(&mut cells, "A1048575", &fits), Ok(()));

    let too_long = "x".repeat(32_768);
    let mut with_long_text = arriving(r#""A1""#);
    let refused = add(
        &mut with_long_text,
        "A1",
        &filling([2, 1], false, &["one", &too_long]),
    );
    assert_eq!(
        refused.unwrap_err(),
        "Orders!A1 has a saved result that has 32768 characters, and a cell can have 32767."
    );
}

#[test]
fn a_sheet_reaches_as_far_as_its_used_cells_and_what_their_formulas_fill() {
    let mut cells = arriving(r#""A1","C2""#);
    add(&mut cells, "A1", &numbers([6, 2], 1.0)).unwrap();
    add(&mut cells, "C2", &filling([3, 4], true, &[])).unwrap();
    let rates: SheetId = from_json(r#""s2""#).unwrap();
    let spill = filling([9, 1], false, &[]);
    cells.add(&rates, cell("B2"), &spill).unwrap();

    let sheets = cells.finish().unwrap();

    let last = sheets.iter().map(|sheet| sheet.last_cell);
    assert_eq!(
        last.collect::<Vec<_>>(),
        [Some(cell("F6")), Some(cell("B10"))]
    );
}

#[test]
fn blank_cells_at_the_end_of_a_block_are_not_used() {
    let size = BlockSize::new(9, 3).unwrap();
    let mut with_format = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();
    let styled = CellOffset { row: 4, column: 1 };
    with_format.set_style(styled, 1).unwrap();
    let blank = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let mut cells = arriving(r#""A1""#);
    let rates: SheetId = from_json(r#""s2""#).unwrap();
    let bytes = with_format.finish().to_bytes();
    add(&mut cells, "A1", &bytes).unwrap();
    let blanks = blank.finish().to_bytes();
    cells.add(&rates, cell("B2"), &blanks).unwrap();

    let sheets = cells.finish().unwrap();

    let last = sheets.iter().map(|sheet| sheet.last_cell);
    assert_eq!(last.collect::<Vec<_>>(), [Some(cell("B5")), None]);
}

#[test]
fn all_blocks_together_stay_within_the_limit() {
    let mut cells = arriving(r#""A1","B1""#);

    add(&mut cells, "A1", &numbers([60, 1], 1.0)).unwrap();
    let refused = add(&mut cells, "B1", &numbers([41, 1], 1.0));
    assert_eq!(
        refused.unwrap_err(),
        "The document has more than 100 cells."
    );
    add(&mut cells, "B1", &numbers([40, 1], 1.0)).unwrap();

    // One cell that fills 50, twice.
    let results = ["a"; 50];
    let filled = filling([50, 1], false, &results);
    let mut with_spills = arriving(r#""A1","B1""#);
    add(&mut with_spills, "A1", &filled).unwrap();
    assert_eq!(
        add(&mut with_spills, "B1", &filled).unwrap_err(),
        "The document has more than 100 cells."
    );
}

#[test]
fn a_document_with_lost_or_doubled_cells_does_not_open() {
    let message = |cells: ArrivingCells| cells.finish().unwrap_err().message;

    let mut cells = arriving(r#""A1","A3""#);
    add(&mut cells, "A1", &numbers([2, 2], 1.0)).unwrap();
    assert_eq!(
        add(&mut cells, "A1", &numbers([2, 2], 1.0)).unwrap_err(),
        "The cells at Orders!A1 came twice."
    );
    assert_eq!(message(cells), "The cells from Orders!A3 on are missing.");

    let mut cells = arriving(r#""A1","B2""#);
    add(&mut cells, "B2", &numbers([3, 1], 1.0)).unwrap();
    add(&mut cells, "A1", &numbers([2, 2], 1.0)).unwrap();
    assert_eq!(
        message(cells),
        "The blocks Orders!A1:B2 and Orders!B2:B4 have cells in common."
    );

    let empty = arriving("");
    assert_eq!(
        message(empty),
        "The cells from 'Rates 2027'!B2 on are missing."
    );
}
