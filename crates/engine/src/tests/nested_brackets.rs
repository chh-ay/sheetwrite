//! Brackets nested deeper than any formula may be. A cell keeps such a text, so
//! everything that reads or rewrites formula text meets it.

use super::*;
use crate::formula_help::check_formula_syntax;
use crate::formula_help::formula_tokens;

/// The most characters Excel allows in a formula.
const FORMULA_UNITS: usize = 8192;

fn brackets(text: &str) -> usize {
    text.matches('(').count()
}

/// Formulas as long as Excel allows, each with one opening text repeated and
/// every bracket closed, or with one call after another.
fn deepest_formulas() -> Vec<String> {
    let calls = ["()", "(A1)"].map(|call| {
        let count = (FORMULA_UNITS - 12).div_euclid(call.len());
        format!("=LAMBDA(x,x){}", call.repeat(count))
    });

    [
        "(",
        "1+(",
        "-(",
        "@(",
        "SUM(",
        "IF(TRUE,",
        "LET(x,1,",
        "INDEX(A1:A9,",
        "Data!A1:(",
        "(A1,",
        "SUM(Sales[Qty],",
    ]
    .into_iter()
    .map(|opening| {
        let levels = (FORMULA_UNITS - 3).div_euclid(opening.len() + 1);
        format!("={}A1{}", opening.repeat(levels), ")".repeat(levels))
    })
    .chain(calls)
    .collect()
}

#[test]
fn text_with_too_many_brackets_is_refused_and_rewritten_without_overflow() {
    on_a_small_stack(|| {
        for source in deepest_formulas() {
            let shown = &source[..12];
            assert!(check_formula_syntax(&source).is_some(), "{shown}");
            assert!(!formula_tokens(&source).is_empty(), "{shown}");

            let rewritten = [
                translate_formula(&source, 1, 1),
                formula_after_edit(&source, "Data", true, &[0, 0, 1]),
                rename_formula_sheet(&source, "Data", "Other"),
                remove_formula_sheet(&source, "Data"),
                rename_structured_reference(&source, "Sales", "", "Orders"),
                rename_structured_reference(&source, "Sales", "Qty", "Count"),
            ];
            for text in rewritten {
                assert_eq!(brackets(&text), brackets(&source), "{shown}");
            }
        }
    });
}

#[test]
fn files_keep_the_text_of_a_formula_with_too_many_brackets() {
    on_a_small_stack(|| {
        for source in deepest_formulas() {
            let ends = [u32::try_from(source.len()).unwrap()];
            let tables = ["Sales".to_owned()];
            let shown = &source[..12];

            for (exporting, legacy) in [(true, false), (false, false), (false, true)] {
                let converted =
                    convert_xlsx_formulas(&source, &ends, exporting, legacy, &tables, "", &mut [0]);
                assert!(converted.is_ok(), "{shown}");
            }

            let mut dynamic = [1];
            let exported =
                export_xlsx_formulas(&source, &ends, &tables, "", &mut [0], &mut dynamic).unwrap();
            assert_eq!(dynamic, [0], "{shown}");
            assert_eq!(
                xlsx_array_formulas(&source, &ends),
                Ok(Vec::new()),
                "{shown}"
            );

            for text in &exported {
                assert!(brackets(text) >= brackets(&source), "{shown}");
            }
        }
    });
}

#[test]
fn a_cell_with_too_many_brackets_survives_edits_of_its_sheet() {
    on_a_small_stack(|| {
        for source in deepest_formulas() {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(3, 4);
            store.set_formula(sheet, 1, 1, &source, 0);

            assert!(store.add_rows(sheet, 0, 1).is_some());
            assert!(store.remove_cols(sheet, 0, 1).is_some());
            store.set_sheet_name(sheet, "Data", "Data");
            store.recompute(sheet);

            assert_eq!(store.formula_source(sheet, 2, 0), Some(source));
        }
    });
}
