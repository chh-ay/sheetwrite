use crate::record::Choice;
use crate::table::TotalsFunction;

#[test]
fn a_formula_written_for_a_function_is_read_as_that_function() {
    for column in [
        "Units",
        "Net [EUR]",
        "]",
        "# sold",
        "Year's end",
        "@home",
        " both ends ",
    ] {
        for &function in TotalsFunction::ALL {
            let formula = function.formula("Sales", column);
            let read = TotalsFunction::of_formula(&formula, "Sales", column);
            assert_eq!(read, Some(function), "{formula}");
        }
    }

    // As a file writes it.
    let unescaped = "SUBTOTAL(109,Sales[@home])";
    let read = TotalsFunction::of_formula(unescaped, "Sales", "@home");
    assert_eq!(read, Some(TotalsFunction::Sum));
}

#[test]
fn a_formula_that_only_looks_similar_stays_a_formula() {
    for (formula, column) in [
        ("SUBTOTAL(9,Sales[Units])", "Units"),
        ("SUBTOTAL(108,Sales[Units])", "Units"),
        ("SUBTOTAL(109,Sales[Price])", "Units"),
        ("SUBTOTAL(109,Sales2[Units])", "Units"),
        ("SUBTOTAL(109,Sales[Units])+1", "Units"),
        ("SUBTOTAL(109,Sales[#All])", "#All"),
        ("SUBTOTAL(109,Sales[Units'])", "Units"),
        ("SUM(Sales[Units])", "Units"),
    ] {
        let read = TotalsFunction::of_formula(formula, "Sales", column);
        assert_eq!(read, None, "{formula}");
    }
}
