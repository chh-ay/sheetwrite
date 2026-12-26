//! Formula syntax that Excel accepts: exponent numbers, whole columns and
//! rows, the sheet limits of cell references, and the range operator and
//! trim references.

use super::support::{shift_cols, shift_rows, xorshift};
use crate::formula::excel_spelling::convert_xlsx_formulas;
use crate::formula::parse;
use crate::formula::read_brackets;
use crate::formula::serialize;
use crate::formula::translate_relative_refs;
use crate::formula::write_table_ref;
use crate::formula::Ast;
use crate::formula::TableBrackets;
use crate::formula::TableColumns;
use crate::formula::TableRows;
use crate::formula::TableSpelling;
use crate::formula::WrittenTableRef;
use crate::sheet::sheet_handle::SheetHandle;
use std::borrow::Cow;

const SHEET: SheetHandle = SheetHandle::from_raw(0);

fn round_trip(source: &str) -> String {
    let ast = parse(source).unwrap_or_else(|error| panic!("{source}: {error}"));
    let written = serialize(&ast);
    assert_eq!(parse(&written).as_ref(), Ok(&ast), "{source} -> {written}");
    written
}

fn after_row_edit(source: &str, at: u32, delta: i64) -> String {
    let mut ast = parse(source).unwrap_or_else(|error| panic!("{source}: {error}"));
    shift_rows(&mut ast, at, delta, SHEET, SHEET);
    serialize(&ast)
}

fn after_col_edit(source: &str, at: u32, delta: i64) -> String {
    let mut ast = parse(source).unwrap_or_else(|error| panic!("{source}: {error}"));
    shift_cols(&mut ast, at, delta, SHEET, SHEET);
    serialize(&ast)
}

#[test]
fn numbers_accept_an_exponent() {
    for (source, expected) in [
        ("=1E3", 1000.0),
        ("=1e3", 1000.0),
        ("=1.5E-3", 0.0015),
        ("=2E+2", 200.0),
        ("=.5E1", 5.0),
        ("=12.E1", 120.0),
    ] {
        assert_eq!(parse(source), Ok(Ast::Num(expected)), "{source}");
    }

    assert_eq!(round_trip("=SUM(1.5E-3,2)"), "=SUM(0.0015,2)");
    // An `E` without digits is not part of the number.
    for source in ["=1E", "=1E+", "=1E-x"] {
        assert!(parse(source).is_err(), "{source}");
    }
}

#[test]
fn references_stay_inside_the_sheet_limits() {
    for source in ["=XYZ1", "=XFE1", "=A1048577", "=A0"] {
        assert!(
            matches!(parse(source), Ok(Ast::Name(_))),
            "{source} must be a name"
        );
    }
    assert!(matches!(parse("=XFD1048576"), Ok(Ast::Cell(..))));

    assert_eq!(after_row_edit("=A1048576", 0, 1), "=#REF!");
    assert_eq!(after_col_edit("=XFD1", 0, 1), "=#REF!");
    assert_eq!(
        after_row_edit("=SUM(A5:A1048575)", 0, 5),
        "=SUM(A10:A1048576)"
    );

    // Excel 16: a range that reaches the last row keeps reaching it.
    for (source, inserted, removed) in [
        (
            "=SUM(A5:A1048576)",
            "=SUM(A6:A1048576)",
            "=SUM(A4:A1048576)",
        ),
        (
            "=SUM(A5:A1048575)",
            "=SUM(A6:A1048576)",
            "=SUM(A4:A1048574)",
        ),
        ("=SUM(A:A)", "=SUM(A:A)", "=SUM(A:A)"),
        ("=A1048576", "=#REF!", "=A1048575"),
    ] {
        assert_eq!(after_row_edit(source, 0, 1), inserted, "{source}");
        assert_eq!(after_row_edit(source, 0, -1), removed, "{source}");
    }

    let mut ast = parse("=A1048576").unwrap();
    translate_relative_refs(&mut ast, 1, 0);
    assert_eq!(serialize(&ast), "=#REF!");
}

#[test]
fn an_at_sign_takes_the_operand_after_it() {
    for (source, written) in [
        ("=@A1:A10", "=@A1:A10"),
        ("=@INDEX(A1:B2,1,0)", "=@INDEX(A1:B2,1,0)"),
        ("=SUM(@Sheet2!B:B)*@[Col]", "=(SUM(@Sheet2!B:B)*@[Col])"),
        ("=-@A1:A3%", "=(-(@A1:A3))%"),
        ("=@(A1:C3 B2:D4)", "=@(A1:C3 B2:D4)"),
        ("=@A1:C3 B2:D4", "=@(A1:C3 B2:D4)"),
        ("=[@Col]", "=[@Col]"),
        ("=@@A1", "=@A1"),
    ] {
        assert_eq!(round_trip(source), written, "{source}");
    }
    for source in ["=@", "=@-A1", "=A1@"] {
        assert!(parse(source).is_err(), "{source}");
    }
}

/// `:` between references that are not the two ends of one written range,
/// and the trim references `:.`, `.:` and `.:.`, as Excel reads
/// and writes them. A written range's two ends are one operand, ordered
/// top-left first, so `A5:A4:A3:A2` is `A4:A5:A2:A3`.
#[test]
fn ranges_chain_and_trim_their_blank_edges() {
    for (source, written) in [
        ("=SUM(A1:A2:A3)", "=SUM(A1:A2:A3)"),
        ("=SUM(A3:A1:A2)", "=SUM(A1:A3:A2)"),
        ("=SUM(A5:A4:A3:A2)", "=SUM(A4:A5:A2:A3)"),
        ("=COLUMNS(A:A:C:C)", "=COLUMNS(A:A:C:C)"),
        ("=ROWS(1:2:5:5)", "=ROWS(1:2:5:5)"),
        ("=ROWS(A1:A2:B:B)", "=ROWS(A1:A2:B:B)"),
        ("=SUM(A1:INDEX(A1:A5,3))", "=SUM(A1:INDEX(A1:A5,3))"),
        ("=SUM(INDEX(A1:A5,2):A4)", "=SUM(INDEX(A1:A5,2):A4)"),
        ("=SUM((A1:A2):A3)", "=SUM(A1:A2:A3)"),
        ("=SUM(A1:(A2:A3))", "=SUM(A1:(A2:A3))"),
        ("=SUM(A1:(A3))", "=SUM(A1:(A3))"),
        ("=SUM(A1:pC)", "=SUM(A1:pC)"),
        ("=SUM(pC:A5)", "=SUM(pC:A5)"),
        ("=SUM((A1,B1):A4)", "=SUM((A1,B1):A4)"),
        ("=SUM(A1:A3 A2:B2:B4)", "=SUM(A1:A3 A2:B2:B4)"),
        ("=SUM((A1:A3 A2:B2):B3)", "=SUM((A1:A3 A2:B2):B3)"),
        ("=SUM(#REF!:A3)", "=SUM(#REF!:A3)"),
        ("=SUM(A1:@A3)", "=SUM(A1:@A3)"),
        ("=SUM(Data!A1:A2:A3)", "=SUM(Data!A1:A2:A3)"),
        ("=SUM(A1:Data!A3)", "=SUM(A1:Data!A3)"),
        ("=-A1:A2:A3%", "=(-(A1:A2:A3))%"),
        ("=C1:.C8", "=C1:.C8"),
        ("=C1.:C8", "=C1.:C8"),
        ("=C1.:.C8", "=C1.:.C8"),
        ("=ROWS(C:.C)", "=ROWS(C:.C)"),
        ("=ROWS(1.:.8)", "=ROWS(1.:.8)"),
        ("=ROWS($C$1:.$C$8)", "=ROWS($C$1:.$C$8)"),
        ("=ROWS(C8:.C1)", "=ROWS(C1:.C8)"),
        ("=ROWS(C1 :. C8)", "=ROWS(C1:.C8)"),
        ("=ROWS(C1 .:. C8)", "=ROWS(C1.:.C8)"),
        ("=ROWS(Data!C1.:.C8)", "=ROWS(Data!C1.:.C8)"),
        ("=ROWS(C1:.C4:C8)", "=ROWS(C1:.C4:C8)"),
        ("=ROWS(C1.:.C8 C4:D4)", "=ROWS(C1.:.C8 C4:D4)"),
        ("=SUM(C1..C8)", "=SUM(C1:C8)"),
        ("=SUM(A1..B3)", "=SUM(A1:B3)"),
        ("=SUM($A$1..A3)", "=SUM($A$1:A3)"),
        ("=ROWS(C1.. C8)", "=ROWS(C1:C8)"),
        ("=SUM(Data!A1..A3)", "=SUM(Data!A1:A3)"),
        ("=ROWS(A1:Y1#)", "=ROWS(A1:Y1#)"),
        ("=ROWS(Data!A1:Y1#)", "=ROWS(Data!A1:Y1#)"),
    ] {
        assert_eq!(round_trip(source), written, "{source}");
    }
    for source in [
        "=SUM(A1:5)",
        "=SUM(A1:(1+2))",
        "=SUM(A1:\"A3\")",
        "=SUM(A1:{1})",
        "=SUM(A1:#N/A)",
        "=SUM(A1:-A3)",
        "=SUM(A1:SUM(A2))",
        "=SUM(A1:SEQUENCE(2))",
        "=ROWS(C1:.INDEX(C:C,8))",
        "=ROWS(C1:.5)",
        "=ROWS(C1:C4:.C8)",
        "=ROWS(C1: .C8)",
        "=ROWS((C1):.C8)",
        "=ROWS(Data!C1.:.Data!C8)",
        "=ROWS(First:Last!C1:.C8)",
        "=_xlfn._TRO_ALL(C1:C8)",
        "=_TRO_LEADING(C1:C8)",
        "=ROWS(C1. :C8)",
        "=SUM(C1...C8)",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
}

/// Column names made of the characters that a reference escapes, separates
/// with or reads a section by, among ordinary ones.
fn awkward_name(seed: &mut u32) -> String {
    const CHARACTERS: [char; 16] = [
        '[', ']', '#', '\'', '@', ',', ':', ' ', '"', '!', '|', '_', 'a', 'É', '1', '\n',
    ];
    (0..=xorshift(seed, 5))
        .map(|_| CHARACTERS[xorshift(seed, CHARACTERS.len())])
        .collect()
}

/// One formula in the other spelling, in a workbook with the table `Sales`.
fn in_other_spelling(source: &str, exporting: bool) -> String {
    let end = u32::try_from(source.encode_utf16().count()).unwrap();
    let names = ["Sales".to_owned()];
    convert_xlsx_formulas(source, &[end], exporting, false, &names, "", &mut [0])
        .unwrap_or_else(|_| panic!("{source}"))
        .pop()
        .unwrap_or_else(|| source.to_owned())
}

#[test]
fn any_table_reference_reads_back_as_it_was_written() {
    const ROWS: [TableRows; 8] = [
        TableRows::Unwritten,
        TableRows::Data,
        TableRows::All,
        TableRows::Headers,
        TableRows::Totals,
        TableRows::HeadersAndData,
        TableRows::DataAndTotals,
        TableRows::ThisRow,
    ];
    let mut seed = 0x5a1e_5001;
    for _ in 0..20_000 {
        let rows = ROWS[xorshift(&mut seed, ROWS.len())];
        let (first, last) = (awkward_name(&mut seed), awkward_name(&mut seed));
        let columns = match xorshift(&mut seed, 3) {
            0 => TableColumns::Whole,
            1 => TableColumns::One(first.as_str()),
            _ => TableColumns::Span(first.as_str(), last.as_str()),
        };
        let written = TableBrackets {
            rows,
            columns: columns.try_map(|name| Some(Cow::Borrowed(name))).unwrap(),
        };
        let [typed, file] = [TableSpelling::Typed, TableSpelling::File].map(|spelling| {
            let mut text = String::from("=SUM(1,");
            write_table_ref(Some("Sales"), rows, columns, spelling, &mut text);
            let brackets = &text["=SUM(1,Sales".len()..];
            if !brackets.is_empty() {
                assert_eq!(read_brackets(brackets, spelling).as_ref(), Ok(&written));
            }
            text + ",A1)"
        });

        // A table's name alone is a name until the store binds it.
        if rows != TableRows::Unwritten || columns != TableColumns::Whole {
            let reference = WrittenTableRef {
                table: Some("Sales".into()),
                brackets: written,
            };
            let ast = parse(&typed).unwrap_or_else(|error| panic!("{typed}: {error}"));
            let Ast::Func(_, arguments, _) = &ast else {
                panic!("{typed}");
            };
            let expected = Ast::UnresolvedStructured(Box::new(reference.into_owned()));
            assert_eq!(arguments[1], expected, "{typed}");
            assert_eq!(serialize(&ast), typed);
        }
        assert_eq!(in_other_spelling(&typed, true), file);
        assert_eq!(in_other_spelling(&file, false), typed);
    }
}
