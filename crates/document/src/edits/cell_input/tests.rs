use sheetwrite_base::CellError;

use super::{CellInput, CellInputs};
use crate::cell_block::builder::{BlockParts, CellBlockBuilder};
use crate::cell_block::BlockSize;
use crate::edits::edit::{edits_from_json, edits_with_blocks, Edit};
use crate::edits::received_block::blocks_from_bytes;

fn values(json: &str) -> Option<CellInputs> {
    let text = format!(r#"[{{"action":"writeCells","target":"Data!A1","values":{json}}}]"#);
    let Edit::WriteCells { values, .. } = edits_from_json(&text).ok()?.pop()? else {
        return None;
    };
    values
}

fn one(json: &str) -> Option<CellInput<'static>> {
    match values(json)? {
        CellInputs::One(value) => Some(value),
        CellInputs::Block(_) | CellInputs::Unread(_) | CellInputs::Nothing => None,
    }
}

#[test]
fn a_text_stays_a_text_also_with_an_equals_sign_in_front() {
    let text = |text: &'static str| Some(CellInput::Text(text.into()));

    assert_eq!(one("null"), Some(CellInput::Blank));
    assert_eq!(one("-0.5"), Some(CellInput::Number(-0.5)));
    assert_eq!(one("false"), Some(CellInput::Bool(false)));
    assert_eq!(
        one(r#"{"formula":"=A1"}"#),
        Some(CellInput::Formula("=A1".into()))
    );
    assert_eq!(
        one(r##"{"error":"#N/A"}"##),
        Some(CellInput::Error(CellError::Na))
    );

    assert_eq!(one(r#""=A1""#), text("=A1"));
    assert_eq!(one(r#"" =A1""#), text(" =A1"));
    assert_eq!(one(r#""1/2""#), text("1/2"));
    assert_eq!(one(r##""#N/A""##), text("#N/A"));
    assert_eq!(one(r#"{"text":"=A1"}"#), text("=A1"));
}

#[test]
fn texts_to_read_stand_in_rows() {
    let parsed = |cells: &str, parse: &str| values(&format!(r#"{cells},"parseTexts":{parse}"#));
    let cells = r#"[["1/2",{"text":"007"}],[7,{"text":"x"}]]"#;

    for (parse, allows) in [("true", false), (r#"{"runFormulas":true}"#, true)] {
        let Some(CellInputs::Unread(texts)) = parsed(cells, parse) else {
            panic!("{parse}");
        };
        let kept = texts.kept.iter().map(|at| (at.row, at.column));
        assert_eq!(kept.collect::<Vec<_>>(), [(0, 1), (1, 1)], "{parse}");
        assert_eq!(texts.runs_formulas, allows, "{parse}");
    }

    assert!(matches!(parsed(cells, "false"), Some(CellInputs::Block(_))));
    for alone in [r#""1/2""#, r#"{"text":"1/2"}"#, r#"{"formula":"=A1"}"#] {
        assert!(parsed(alone, "true").is_none(), "{alone} for all cells");
    }
    assert!(parsed(cells, r#"{"formulas":true}"#).is_none());
}

#[test]
fn refuses_what_no_cell_can_hold() {
    let long_text = format!("\"{}\"", "x".repeat(32_768));
    let long_formula = format!(r#"{{"formula":"={}"}}"#, "1".repeat(8_192));

    for wrong in [
        "1e999",
        "{}",
        r##"{"formula":"=A1","error":"#N/A"}"##,
        r#"{"formula":"=A1","text":"x"}"#,
        r#"{"formula":"A1"}"#,
        r#"{"formula":"="}"#,
        "[[],[1]]",
        "[1,2]",
        "[[[1]]]",
        &long_text,
        &long_formula,
    ] {
        let shown: String = wrong.chars().take(30).collect();
        assert!(values(wrong).is_none(), "{shown}");
    }

    // A long first row must not make room for a million short ones.
    let first = vec!["1"; 16_384].join(",");
    let rows = vec!["[]"; 100_000].join(",");
    assert!(values(&format!("[[{first}],{rows}]")).is_none());
}

#[test]
fn rows_without_cells_are_no_fault() {
    for empty in ["[]", "[[]]", "[[],[]]"] {
        assert!(
            matches!(values(empty), Some(CellInputs::Nothing)),
            "{empty}"
        );
    }
}

#[test]
fn a_block_beside_the_text_is_named_exactly_once() {
    let edit =
        |values: &str| format!(r#"{{"action":"writeCells","target":"S!A1:A2","values":{values}}}"#);
    let bytes = |parts| {
        let block = CellBlockBuilder::new(BlockSize::new(2, 1).unwrap(), parts).unwrap();
        block.finish().to_bytes()
    };
    let read = |edits: &[&str], count: usize| {
        let blocks = blocks_from_bytes(vec![bytes(BlockParts::Content); count])?;
        edits_with_blocks(&format!("[{}]", edits.join(",")), blocks)
    };

    let named = &edit(r#"{"block":0}"#);
    let edits = read(&[named], 1).unwrap();
    assert!(matches!(
        edits.as_slice(),
        [Edit::WriteCells { values: Some(CellInputs::Block(block)), .. }] if block.size().rows.get() == 2
    ));
    let parsed = edit(r#"{"block":0},"parseTexts":true"#);
    let edits = read(&[&parsed], 1).unwrap();
    assert!(matches!(
        edits.as_slice(),
        [Edit::WriteCells { values: Some(CellInputs::Unread(texts)), .. }] if texts.kept.is_empty()
    ));

    let refused = [
        read(&[named], 0),
        read(&[named, named], 1),
        read(&[named], 2),
        read(&[&edit(r#"{"block":0,"formula":"=A1"}"#)], 1),
    ];
    let messages = refused.map(|outcome| outcome.unwrap_err()[0].message.clone());
    assert_eq!(
        messages,
        [
            "edits[0].values names the block 0, and 0 came with the text.",
            "edits[1].values names the block 0 a second time.",
            "The block 1 belongs to no edit.",
            "edits[0].values needs one of text, formula, error and block.",
        ]
    );

    let with_styles = blocks_from_bytes([bytes(BlockParts::ContentAndStyles)]).unwrap_err();
    assert_eq!(
        with_styles[0].message,
        "The block 0 has styles, and an edit takes only content."
    );
}
