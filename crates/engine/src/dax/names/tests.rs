use super::*;

fn trade(formula: &str) -> String {
    with_names(formula, &mut |name| match name {
        DaxName::Table("Sales") | DaxName::TableOrVariable("Sales") => Some("Old sales".into()),
        DaxName::Table("Old sales") => Some("Sales".into()),
        DaxName::Column {
            table: "Sales",
            column: "Amount",
        } => Some("Net]".into()),
        DaxName::MeasureOrColumn("Total") => Some("Sum".into()),
        DaxName::Table(_)
        | DaxName::TableOrVariable(_)
        | DaxName::Column { .. }
        | DaxName::MeasureOrColumn(_) => None,
    })
    .unwrap()
}

#[test]
fn all_names_change_at_once() {
    assert_eq!(
        trade("=SUM(Sales[Amount]) - SUMX('Old sales', 'Old sales'[Amount])"),
        "=SUM('Old sales'[Net]]]) - SUMX(Sales, Sales[Amount])"
    );
    assert_eq!(trade("=COUNTROWS(Sales)"), "=COUNTROWS('Old sales')");
    assert_eq!(trade("=[Total] / [Other]"), "=[Sum] / [Other]");
}

#[test]
fn only_names_change() {
    let formula = "=VAR Amount = 1 RETURN IF(NOT TRUE, \"Sales[Amount]\", Amount) // Sales[Amount]";

    assert_eq!(trade(formula), formula);
    assert_eq!(with_names("=SUM(Sales[Amount", &mut |_| None), None);
}
