//! Formulas of a file or a cell that nobody can read must not stop the conversion of the others.

use super::support::xorshift;
use crate::calc::parse;
use crate::formula_xlsx::{
    convert_xlsx_formulas, export_xlsx_formulas, formula_from_file, renamed_workbooks,
    xlsx_array_formulas,
};

/// What formulas are made of, many of them parts that need another one beside them.
const PIECES: [&str; 57] = [
    " ",
    "  ",
    ",",
    ";",
    "(",
    ")",
    "{",
    "}",
    "A1",
    "B2",
    "C3",
    "$D$4",
    "A:A",
    "#",
    ":",
    ".:",
    ":.",
    ".:.",
    "@",
    "!",
    "Sheet1!",
    "'My Sheet'!",
    "[1]Annual!",
    "'[1]My Sheet'!",
    "[1]!",
    "Sales",
    "Sales[Price]",
    "Sales[]",
    "[#Data]",
    "[@Price]",
    "[b]",
    "ROW(",
    "INDEX(",
    "SUM(",
    "SUM",
    "IF(",
    "SEQUENCE(",
    "_xlfn.SINGLE(",
    "_xlfn.ANCHORARRAY(",
    "_xlfn._TRO_ALL(",
    "LET(",
    "LAMBDA(",
    "_xlfn.LAMBDA(",
    "_xlpm.x",
    "_xlop.b",
    "x",
    "é",
    "😀",
    "\u{a0}",
    "\"t\"",
    "\"",
    "%",
    "+",
    "<>",
    "1.",
    "#REF!",
    "$",
];

fn one_of<'a>(seed: &mut u32, texts: &[&'a str]) -> &'a str {
    texts[xorshift(seed, texts.len())]
}

fn end_of(source: &str) -> u32 {
    u32::try_from(source.encode_utf16().count()).unwrap()
}

fn exported(source: &str) -> String {
    let changed =
        convert_xlsx_formulas(source, &[end_of(source)], true, false, &[], "", &mut [0]).unwrap();
    changed
        .into_iter()
        .next()
        .unwrap_or_else(|| source.to_owned())
}

fn convert_every_way(source: &str) {
    let ends = [end_of(source)];
    let tables = ["Sales".to_owned()];
    for (exporting, legacy) in [(true, false), (false, false), (false, true)] {
        convert_xlsx_formulas(source, &ends, exporting, legacy, &tables, "Sales", &mut [0])
            .unwrap();
    }
    export_xlsx_formulas(source, &ends, &tables, "", &mut [0], &mut [0]).unwrap();
    xlsx_array_formulas(source, &ends).unwrap();
    for table in ["", "Sales"] {
        formula_from_file(source, true, table);
        formula_from_file(source, false, table);
    }
    renamed_workbooks(source, |_| Some("Budget é.xlsx".to_owned()));
}

#[test]
fn formulas_that_nobody_can_read_convert() {
    for source in ["=ROW( ,1)", "=A1.:Sheet1!B2#", "=.:B2!}.:[#Data]"] {
        convert_every_way(source);
    }

    let mut seed = 2_463_534_242;
    for _ in 0..40_000 {
        let length = 2 + xorshift(&mut seed, 8);
        let source: String = (0..length).map(|_| one_of(&mut seed, &PIECES)).collect();
        let converted = std::panic::catch_unwind(|| convert_every_way(&source));
        assert!(converted.is_ok(), "{source}");
    }
}

#[test]
fn a_formula_that_nobody_can_read_leaves_the_others_as_they_are() {
    let sources = ["=SEQUENCE(3)", "=ROW( ,1)", "=B1#"];
    let ends = [12, 21, 25];
    let mut changed = [0; 3];
    let formulas =
        convert_xlsx_formulas(&sources.concat(), &ends, true, false, &[], "", &mut changed);
    let expected = ["=_xlfn.SEQUENCE(3)", "=_xlfn.ANCHORARRAY(B1)"];
    assert_eq!(formulas.unwrap(), expected);
    assert_eq!(changed[..2], [0, 2]);
}

/// The range that each `#` of a formula follows, as the parser reads it.
fn anchors(source: &str) -> Vec<String> {
    let tree = format!("{:?}", parse(source).unwrap());
    let calls = tree.split("AnchorArray, [").skip(1);
    calls
        .map(|rest| rest.split("NodeShape").next().unwrap().to_owned())
        .collect()
}

#[test]
fn a_spill_after_a_chain_of_ranges_is_written_as_the_parser_reads_it() {
    for (source, expected) in [
        (
            "=A1:.B2:C3#",
            "=_xlfn._TRO_TRAILING(A1:B2):_xlfn.ANCHORARRAY(C3)",
        ),
        ("=A1:B2:C3:D4#", "=A1:B2:_xlfn.ANCHORARRAY(C3:D4)"),
        ("=A1:Sheet1!B2:C3#", "=A1:_xlfn.ANCHORARRAY(Sheet1!B2:C3)"),
    ] {
        assert_eq!(exported(source), expected);
    }

    let mut seed = 2_463_534_242;
    let mut checked = 0;
    for _ in 0..20_000 {
        let mut source = String::new();
        for part in 0..2 + xorshift(&mut seed, 4) {
            if part > 0 {
                source.push_str(one_of(&mut seed, &[":", ":", ":", ":.", ".:", ".:."]));
            }
            source.push_str(one_of(
                &mut seed,
                &["", "", "", "Sheet1!", "sheet1!", "'My S'!"],
            ));
            source.push_str(one_of(&mut seed, &["A1", "B2", "$C$3", "D4"]));
            source.push_str(one_of(&mut seed, &["", "", "", "#"]));
        }
        source.push('#');
        if parse(&source).is_err() {
            continue;
        }

        let written = exported(&source);
        let calls = written.split("_xlfn.ANCHORARRAY(").skip(1);
        let stored: Vec<String> = calls
            .flat_map(|rest| anchors(&format!("{}#", rest.split(')').next().unwrap())))
            .collect();
        assert_eq!(stored, anchors(&source), "{source} as {written}");
        let opened = formula_from_file(&written, true, "").unwrap_or_else(|| written.clone());
        assert_eq!(anchors(&opened), anchors(&source), "{source} as {written}");
        checked += 1;
    }
    assert!(checked > 1000, "only {checked} of the chains are formulas");
}
