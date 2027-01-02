//! Texts that begin with `+`, `-` or `@`, typed and from another program.

use std::rc::Rc;

use sheetwrite_document::{
    CellInput, EditResult, EditStatus, MadeBy, ProblemCode, ProblemSeverity,
};

use super::pasted_texts::{content, format_code, give_format, paste, type_text, with_format};
use super::{apply, put, store};
use crate::eval::custom::CustomFunction;
use crate::store::CellStore;
use crate::types::Value;

const TEXT: &str = r#"{"numberFormat":{"code":"@"}}"#;
const MAY_RUN: &str = r#"{"runFormulas":true}"#;

/// With the name `Total`, the function `Twice`, the app's function `TaxRate`, the table `Sales`
/// with a column `Price`, a name of a linked workbook, and the name `Local` of the sheet `Other`.
fn store_with_words() -> CellStore {
    let mut store = store();
    assert!(store.set_named_range("Total", -1, 0, 1, 1, 1, 1));
    assert!(store.set_named_formula("Twice", -1, "=LAMBDA(x,x*2)"));
    let tax_rate = CustomFunction {
        implementation: Rc::new(|_, _| Value::Number(0.2)),
        volatile: false,
    };
    assert!(store.install_custom_function("TaxRate", tax_rate));
    // As an opened XLSX file spells it.
    assert!(store.set_named_range("'[Budget.xlsx]'!Rate", -1, 0, 1, 1, 1, 1));
    let other = store.add_sheet(2, 2);
    store.set_sheet_name(other, "s2", "Other");
    let of_other = i32::try_from(other).expect("a store of two sheets");
    assert!(store.set_named_formula("Local", of_other, "=2"));
    let (ids, names) = (vec!["c1".to_owned()], vec!["Price".to_owned()]);
    let is_set = store.set_table(
        "t1",
        "Sales",
        0,
        0,
        2,
        1,
        2,
        true,
        false,
        ids,
        names,
        MadeBy::ThisPerson,
    );
    assert!(is_set);
    store
}

fn paste_as_formulas(text: &str) -> String {
    paste(&format!(r#"[["{text}"]]"#), "").replace(
        r#""parseTexts":true"#,
        &format!(r#""parseTexts":{MAY_RUN}"#),
    )
}

fn after(edit: &str) -> (CellInput<'static>, EditResult) {
    let mut store = store_with_words();
    let (result, _) = apply(&mut store, edit);
    assert_eq!(result.status, EditStatus::Changed, "{edit}");
    (content(&store, "A1"), result)
}

fn formula(source: &str) -> CellInput<'static> {
    CellInput::Formula(source.to_owned().into())
}

fn as_written(text: &str) -> CellInput<'static> {
    CellInput::Text(text.replace(r#"\""#, "\"").into())
}

#[test]
fn numbers_and_operators_behind_a_sign_calculate() {
    for given in [
        "+12+15",
        "+9999-999",
        "-(1)",
        "--1",
        "-1/2",
        "+2^3*50%",
        "+2E3*2",
        "+49-170-1234567",
        // Three lines in one cell are one sum, in Excel too.
        r"-1\n-2\n-3",
    ] {
        let expected = formula(&format!("={}", given.replace(r"\n", "\n")));
        for edit in [
            type_text(given),
            paste(&format!(r#"[["{given}"]]"#), ""),
            paste_as_formulas(given),
        ] {
            assert_eq!(after(&edit).0, expected, "{edit}");
        }
    }
}

#[test]
fn words_behind_a_sign_calculate_when_the_workbook_knows_each() {
    for (given, source) in [
        ("+B1", "=+B1"),
        ("-B1*2", "=-B1*2"),
        // Its only letter could be an exponent's, so only the parser sees the cell.
        ("+E5", "=+E5"),
        ("+Data!B2", "=+Data!B2"),
        ("+total", "=+total"),
        ("-SUM(B1:B2)+Total", "=-SUM(B1:B2)+Total"),
        ("+Twice(3)", "=+Twice(3)"),
        ("+taxrate(1)", "=+taxrate(1)"),
        ("-SUM(Total,TaxRate(1))", "=-SUM(Total,TaxRate(1))"),
        ("@TaxRate(1)", "=TaxRate(1)"),
        ("+LAMBDA(x,x*2)(3)", "=+LAMBDA(x,x*2)(3)"),
        ("+Data!Total", "=+Data!Total"),
        ("+Other!Local", "=+Other!Local"),
        ("+[Budget.xlsx]!Rate", "=+[Budget.xlsx]!Rate"),
        ("+SUM(Sales[Price])", "=+SUM(Sales[Price])"),
        ("+SUM(Sales)", "=+SUM(Sales)"),
        ("+LET(own,2,own*B1)", "=+LET(own,2,own*B1)"),
        (r#"+B1&\" kg\""#, "=+B1&\" kg\""),
        ("@SUM(B1)", "=SUM(B1)"),
        ("@SUM(B1)+1", "=SUM(B1)+1"),
        // Recorded in Excel, typed with real keys.
        ("+TRUE", "=+TRUE"),
        ("-FALSE", "=-FALSE"),
        (r#"+\"kg\""#, "=+\"kg\""),
        ("+#N/A", "=+#N/A"),
        ("+{1,2}", "=+{1,2}"),
        ("-4:31", "=-4:31"),
        ("-4:31 ", "=-4:31"),
        ("+(4:31)", "=+(4:31)"),
        ("+$4:$31", "=+$4:$31"),
        ("+SUM(4:31)", "=+SUM(4:31)"),
    ] {
        assert_eq!(after(&type_text(given)).0, formula(source), "{given}");
        assert_eq!(
            after(&paste_as_formulas(given)).0,
            formula(source),
            "{given}"
        );

        // A text from another program starts nothing by itself.
        let pasted = paste(&format!(r#"[["{given}"]]"#), "");
        assert_eq!(after(&pasted).0, as_written(given), "{given}");
    }
}

#[test]
fn a_sign_before_anything_else_stays_and_is_never_refused() {
    for given in [
        "+",
        "-",
        "@",
        "--",
        "+abc",
        "- milk",
        "-5 apples",
        "-abc-",
        "+49 170 1234567",
        // Excel refuses these.
        "+1:30",
        "+22:07",
        "+1:30+1",
        "-10:30:15",
        "+10:30 AM",
        "+Total+abc",
        "+abc+Total",
        "+Local",
        "+Data!Local",
        "+PI(1)",
        "+SUM(",
        "+NOSUCH(1)",
        "+TaxRate",
        "+Missing!A1",
        "+Missing!Total",
        "+Table9[Price]",
        "+Sales[Nothing]",
        "+[Budget.xlsx]Annual!A1",
        "+[Budget.xlsx]!Total",
        "+Data!Nothing",
        "+Total(1)",
        "@B1",
        "@anna",
        "@Total",
        "@(1)",
        " +12+15",
    ] {
        for edit in [
            type_text(given),
            paste(&format!(r#"[["{given}"]]"#), ""),
            paste_as_formulas(given),
        ] {
            let (cell, result) = after(&edit);
            assert_eq!(cell, as_written(given), "{edit}");
            assert!(result.problems.is_empty(), "{edit}");
        }
    }
}

#[test]
fn a_number_behind_a_sign_is_still_a_number() {
    for (given, number) in [
        ("+1", 1.0),
        ("-1", -1.0),
        ("-5%", -0.05),
        ("+1.5E3", 1500.0),
    ] {
        for edit in [type_text(given), paste_as_formulas(given)] {
            assert_eq!(after(&edit).0, CellInput::Number(number), "{edit}");
        }
    }
}

#[test]
fn a_cell_with_a_format_and_a_date_behind_a_sign_act_as_behind_an_equals_sign() {
    for code in ["General", "0.00%", "$#,##0.00", "m/d/yyyy", "h:mm", "# ?/?"] {
        for given in ["+12+15", "+1/2/2027", "+15-1-2027", "-2027-01-15", "+Total"] {
            let typed = |text: &str| {
                let mut store = store_with_words();
                let style = format!(r#"{{"numberFormat":{{"code":"{code}"}}}}"#);
                give_format(&mut store, "A1", &style);
                apply(&mut store, &type_text(text));
                (content(&store, "A1"), format_code(&store))
            };
            let expected = typed(&format!("={given}"));
            assert_eq!(expected.0, formula(&format!("={given}")));
            assert_eq!(typed(given), expected, "{given} in {code}");
        }
    }
}

#[test]
fn a_text_cell_and_a_kept_text_take_no_formula_behind_a_sign() {
    for given in ["+12+15", "+B1", "@SUM(B1)"] {
        for edit in [type_text(given), paste_as_formulas(given)] {
            let mut store = store_with_words();
            give_format(&mut store, "A1", TEXT);
            apply(&mut store, &edit);
            assert_eq!(content(&store, "A1"), as_written(given), "{edit}");
        }

        // The Text format comes along with the text.
        for parse_texts in ["true", MAY_RUN] {
            let edit = paste(&format!(r#"[["{given}"]]"#), &with_format("@")).replace(
                r#""parseTexts":true"#,
                &format!(r#""parseTexts":{parse_texts}"#),
            );
            assert_eq!(after(&edit).0, as_written(given), "{edit}");
        }

        let kept = paste(&format!(r#"[[{{"text":"{given}"}}]]"#), "");
        assert_eq!(after(&kept).0, as_written(given));
        assert_eq!(after(&type_text(&format!("'{given}"))).0, as_written(given));
    }
}

/// The header of a table column keeps what the person wrote.
/// Excel stores `0` for `+12+15`, and what was typed is gone.
#[test]
fn a_header_of_a_table_keeps_its_sign() {
    for given in ["+12+15", "+49-170-1234567"] {
        for edit in [
            type_text(given),
            paste(&format!(r#"[["{given}"]]"#), ""),
            paste_as_formulas(given),
        ] {
            let mut store = store();
            let table = r#"[{"action":"createTable","target":"Data!A1:A3","hasHeaderRow":true}]"#;
            assert_eq!(apply(&mut store, table).0.status, EditStatus::Changed);

            let (result, _) = apply(&mut store, &edit);

            assert_eq!(content(&store, "A1"), as_written(given), "{edit}");
            assert!(result.problems.is_empty(), "{edit}: {result:?}");
        }
    }
}

/// A2 is covered, so nothing is written there and nothing is said about it.
#[test]
fn a_cell_under_a_merge_takes_no_text_with_a_sign() {
    let mut store = store();
    put(&mut store, &[("merge", r#"{"id":"m","area":"A1:A2"}"#)]);
    let covered = content(&store, "A2");
    let phone = "+49-170-1234567";

    let edit = type_text(phone).replace("Data!A1", "Data!A1:A3");
    let (result, _) = apply(&mut store, &edit);

    let calculated = formula(&format!("={phone}"));
    assert_eq!(content(&store, "A1"), calculated);
    assert_eq!(content(&store, "A2"), covered);
    assert_eq!(content(&store, "A3"), calculated);
    let [note] = result.problems.as_slice() else {
        panic!("one note: {result:?}");
    };
    // A1 and A3, not A1:A3.
    assert_eq!(
        (note.code, note.count),
        (ProblemCode::CalculatedLikeASum, 2)
    );
}

#[test]
fn only_what_looks_like_a_phone_number_is_named() {
    let named = |result: &EditResult| {
        let mut notes = result.problems.iter();
        notes
            .find(|problem| problem.code == ProblemCode::CalculatedLikeASum)
            .map(|note| {
                assert_eq!(note.severity, ProblemSeverity::Info);
                note.location.as_ref().unwrap().to_string()
            })
    };

    for given in ["+49-170-1234567", "+1-800-555-0100"] {
        for edit in [type_text(given), paste(&format!(r#"[["{given}"]]"#), "")] {
            assert_eq!(named(&after(&edit).1).as_deref(), Some("Data!A1"), "{edit}");
        }
    }
    for given in [
        "+12+15",
        "+9999-999",
        "-(1)",
        "-1-2-3",
        "+5*2-3-1",
        "+B1-1-2",
    ] {
        assert_eq!(named(&after(&type_text(given)).1), None, "{given}");
    }

    // B2 is in both areas.
    let crossing = type_text("+49-170-1234567").replace("Data!A1", "Data!B1:B4,A2:C2");
    let (_, result) = after(&crossing);
    assert_eq!(result.problems[0].count, 3);

    // Both notes of one paste, each with its own cells, also one below the other.
    let both = r#"[["+49-170-1234567","4111111111111111"],["4111111111111111","1"],
        ["+49-170-1234568","1"]]"#;
    let (_, result) = after(&paste(both, ""));
    let places: Vec<_> = result
        .problems
        .iter()
        .map(|note| {
            let first = note.location.as_ref().unwrap().to_string();
            (note.code, first, note.count)
        })
        .collect();
    assert_eq!(
        places,
        [
            (ProblemCode::LostDigits, "Data!A2".to_owned(), 2),
            (ProblemCode::CalculatedLikeASum, "Data!A1".to_owned(), 2),
        ]
    );
}
