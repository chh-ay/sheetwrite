use super::*;
use crate::data_model::definitions::ColumnName;
use crate::data_model::new_model::Summary;

const TOTAL: &str = "<Command><Text>-- PowerPivot --\nCREATE MEASURE 'Sales'[Total]=SUM(Sales[Amount]);\nCREATE MEASURE 'Sales'[_Total Goal] = 100;\nCREATE KPI CURRENTCUBE.[Total] AS Measures.[Total], GOAL = Measures.[_Total Goal];\n</Text><Annotations/></Command>";
const RATE: &str = "<Command><Text>-- PowerPivot --\nCREATE MEASURE Sales[Rate] = 1 &lt; 2 ; </Text><Annotations>x</Annotations></Command>";
const OF_PIVOT: &str =
    "<Command><Text>CREATE MEASURE [Model].'Sales'[Sum of Amount]=SUM('Sales'[Amount]);</Text></Command>";

fn property(name: &str, format: &str) -> String {
    format!("<CalculationProperty><CalculationReference>{name}</CalculationReference><FormatString>{format}</FormatString></CalculationProperty>")
}

fn script() -> String {
    let properties = [
        property("[Total]", "0.00"),
        property("[_Total Goal]", ""),
        property("[Rate]", "0%"),
    ];
    format!(
        "<Load xmlns:ddl300=\"x\"><Commands><Command><Text>CALCULATE;</Text></Command>{TOTAL}{RATE}{OF_PIVOT}</Commands><CalculationProperties>{}</CalculationProperties></Load>",
        properties.concat()
    )
}

fn measure(name: &str, formula: &str) -> FormulaDefinition {
    FormulaDefinition {
        table: "Sales".to_owned(),
        name: name.to_owned(),
        formula: formula.to_owned(),
    }
}

fn sum_of(name: &str) -> PivotMeasure {
    PivotMeasure {
        name: name.to_owned(),
        column: ColumnName {
            table: "Sales".to_owned(),
            column: "Amount".to_owned(),
        },
        summary: Summary::Sum,
    }
}

fn changed(wanted: &[FormulaDefinition], pivots: &[PivotMeasure]) -> ChangedScript {
    change_script(&script(), wanted, pivots).unwrap().unwrap()
}

#[test]
fn the_same_measures_leave_the_script_as_it_is() {
    let (total, rate) = (
        measure("Total", "SUM(Sales[Amount])"),
        measure("Rate", "1 < 2"),
    );
    for wanted in [[total.clone(), rate.clone()], [rate, total]] {
        let same = changed(&wanted, &[sum_of("Sum of Amount")]);
        assert_eq!(same.xml, script());
        assert!(same.lost_kpis.is_empty());
    }
}

#[test]
fn a_changed_measure_changes_only_its_own_statement() {
    let wanted = [
        measure("Total", "SUM(Sales[Amount])"),
        measure("Rate", "3 > 2"),
    ];
    let new = changed(&wanted, &[]);
    let expected = script().replace(
        "CREATE MEASURE Sales[Rate] = 1 &lt; 2 ;",
        "CREATE MEASURE 'Sales'[Rate]=3 &gt; 2 ;",
    );
    assert_eq!(new.xml.replace("&#10;", "\n"), expected);
    assert!(new.lost_kpis.is_empty());
}

#[test]
fn a_removed_measure_takes_its_kpi_and_its_properties_with_it() {
    let new = changed(&[measure("Rate", "1 < 2")], &[]);
    let expected = script()
        .replace(TOTAL, "")
        .replace(&property("[Total]", "0.00"), "")
        .replace(&property("[_Total Goal]", ""), "");
    assert_eq!(new.xml, expected);
    assert_eq!(new.lost_kpis, ["Total"]);
}

#[test]
fn new_measures_stand_behind_the_old_ones() {
    let wanted = [
        measure("Total", "SUM(Sales[Amount])"),
        measure("Rate", "1 < 2"),
        measure("Rows", "COUNTROWS(Sales)"),
    ];
    let new = changed(
        &wanted,
        &[sum_of("Sum of Amount"), sum_of("Sum of Amount 2")],
    );
    let old = script();
    let (start, rest) = old.split_once("</Commands>").unwrap();
    assert!(new.xml.starts_with(start));
    let added = [
        "CREATE MEASURE 'Sales'[Rows]=COUNTROWS(Sales);",
        "[Sum of Amount 2]=SUM(",
    ];
    for statement in added {
        assert_eq!(new.xml.matches(statement).count(), 1, "{statement}");
        assert!(!rest.contains(statement));
    }
    assert!(new.xml.contains("<CalculationReference>[Rows]<"));
}

/// The statement would stay and point to nothing.
#[test]
fn a_measure_that_an_unread_statement_names_isnt_removed_alone() {
    let unread = "<Command><Text>CREATE SET Model.[Top] AS {Measures.[RATE]};</Text></Command>";
    let old = script().replace(RATE, &format!("{RATE}{unread}"));
    let (total, rate) = (
        measure("Total", "SUM(Sales[Amount])"),
        measure("Rate", "1 < 2"),
    );

    let only_total = change_script(&old, &[total.clone()], &[]).unwrap();
    assert!(only_total.is_none());
    let only_rate = change_script(&old, &[rate], &[]).unwrap().unwrap();
    assert!(only_rate.xml.contains(unread));
    assert!(!only_rate.xml.contains("[Total]"));
}

/// Excel could refuse a model with two measures of one name.
#[test]
fn a_name_that_the_script_has_already_isnt_written_twice() {
    for name in ["sum of amount", "_total goal"] {
        let wanted = [measure("Total", "SUM(Sales[Amount])"), measure(name, "1")];
        assert!(
            change_script(&script(), &wanted, &[]).unwrap().is_none(),
            "{name}"
        );
    }
}
