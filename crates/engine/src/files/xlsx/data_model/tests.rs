use sheetwrite_document::{DaxFormula, HierarchyLevels, ModelColumn, ModelName};
use sheetwrite_xlsx::{ColumnName, FormulaDefinition, RelationshipDefinition};

use super::from_excel::read_model;
use super::save::for_excel::definitions_for_excel;
use super::*;

fn id(text: &str) -> ObjectId {
    ObjectId::new(text).unwrap()
}

fn name(text: &str) -> ModelName {
    ModelName::new(text).unwrap()
}

fn dax(text: &str) -> DaxFormula {
    DaxFormula::new(text).unwrap()
}

fn column(table: &str, column: &str) -> ModelColumn {
    ModelColumn {
        table_id: id(table),
        column_id: ColumnId::new(column).unwrap(),
    }
}

/// `Loaded` is filled by the query `Größe`, by whose name Excel's model knows it.
fn tables() -> Vec<ModelTable> {
    let table = |table: &str, own: &str, excel: &str, columns: &[&str]| ModelTable {
        id: id(table),
        name: own.to_owned(),
        excel_name: excel.to_owned(),
        columns: columns
            .iter()
            .enumerate()
            .map(|(place, column)| TableColumn {
                id: ColumnId::new(&format!("c{place}")).unwrap(),
                name: (*column).to_owned(),
            })
            .collect(),
    };
    vec![
        table("t1", "Sales", "Sales", &["Region", "Units"]),
        table("t2", "Loaded", "Größe", &["Region", "Day", "Area"]),
    ]
}

fn objects() -> ModelObjects {
    ModelObjects {
        relationships: vec![Relationship {
            id: id("mine"),
            foreign_key: column("t1", "c0"),
            primary_key: column("t2", "c0"),
            is_inactive: true,
        }],
        measures: vec![Measure {
            id: id("measure-1"),
            name: name("Total"),
            table_id: id("t2"),
            formula: dax("=VAR Loaded2 = 1 RETURN SUMX(Loaded, Loaded2) + COUNTA(Loaded[Area])"),
            position: 0,
        }],
        calculated_columns: vec![CalculatedColumn {
            id: id("double"),
            name: name("Double"),
            table_id: id("t1"),
            formula: dax("=Sales[Units] * 2"),
            position: 0,
        }],
        date_tables: vec![DateTable {
            id: id("t2"),
            column_id: ColumnId::new("c1").unwrap(),
        }],
        hierarchies: vec![Hierarchy {
            id: id("places"),
            name: name("Places"),
            table_id: id("t1"),
            levels: HierarchyLevels::new(vec![
                ColumnId::new("c0").unwrap(),
                ColumnId::new("double").unwrap(),
            ])
            .unwrap(),
        }],
    }
}

fn messages(problems: &[Problem]) -> Vec<&str> {
    problems.iter().map(|one| one.message.as_str()).collect()
}

#[test]
fn a_model_comes_back_from_the_names_of_a_file_as_it_was() {
    let tables = tables();
    let written = definitions_for_excel(&objects(), &tables).unwrap();
    assert_eq!(
        written.measures[0].formula,
        "VAR Loaded2 = 1 RETURN SUMX('Größe', Loaded2) + COUNTA('Größe'[Area])"
    );

    let read = read_model(&written, &tables, &objects());
    assert_eq!(read.objects, objects());
    assert_eq!(messages(&read.problems), [""; 0]);
}

#[test]
fn saved_objects_of_tables_that_excel_does_not_know_stay() {
    // Excel's model has only `Loaded`, whose mark as a date table somebody removed there.
    let read = opened_model(&Definitions::default(), &tables()[1..], &objects());

    let expected = ModelObjects {
        date_tables: Vec::new(),
        ..objects()
    };
    assert_eq!(read.objects, expected);
    assert_eq!(messages(&read.problems), [""; 0]);
}

#[test]
fn an_object_of_a_file_that_cannot_be_used_costs_only_itself() {
    let measure = |name: &str, formula: &str| FormulaDefinition {
        table: "Sales".to_owned(),
        name: name.to_owned(),
        formula: formula.to_owned(),
    };
    let relationship = |foreign: &str, primary: &str| RelationshipDefinition {
        foreign_key: ColumnName {
            table: "Sales".to_owned(),
            column: foreign.to_owned(),
        },
        primary_key: ColumnName {
            table: "Größe".to_owned(),
            column: primary.to_owned(),
        },
        is_inactive: false,
    };
    let definitions = Definitions {
        measures: vec![
            measure("New", "SUM(Sales[Units])"),
            measure("Odd", "NOSUCHFUNCTION(Sales[Units])"),
            measure("Newer", "COUNTROWS('Größe')"),
        ],
        relationships: vec![
            relationship("Gone", "Region"),
            relationship("Region", "Region"),
            relationship("Units", "Area"),
        ],
        ..Definitions::default()
    };
    let read = read_model(&definitions, &tables(), &objects());

    // `measure-1` belongs to a measure that was saved beside the model.
    let measures: Vec<_> = read
        .objects
        .measures
        .iter()
        .map(|one| [one.id.as_str(), one.formula.as_str()])
        .collect();
    assert_eq!(
        measures,
        [
            ["measure-2", "=SUM(Sales[Units])"],
            ["measure-3", "=COUNTROWS(Loaded)"]
        ]
    );
    assert_eq!(
        messages(&read.problems),
        [
            "The relationship from Sales[Gone] to Größe[Region] names a column that isn't there, so it was left out.",
            "The relationship from Sales[Units] to Größe[Area] would connect two tables a second time, so it was left out.",
            "The measure Odd uses the function NOSUCHFUNCTION, which isn't available here, so it was left out.",
        ]
    );
    let unread = &definitions.relationships;
    assert_eq!(
        read.unread.relationships,
        [unread[0].clone(), unread[2].clone()]
    );
    assert_eq!(read.unread.measures, [definitions.measures[1].clone()]);
}

#[test]
fn everything_that_excel_cannot_hold_is_told() {
    let mut model = objects();
    let mut tables = tables();
    tables[0].columns[1].name = "Units/day".to_owned();
    model.measures.push(Measure {
        id: id("m2"),
        name: name("region"),
        table_id: id("t1"),
        formula: dax("=COUNTROWS('Gone')"),
        position: 1,
    });
    model.hierarchies[0].name = name("In $");

    let refused = definitions_for_excel(&model, &tables).unwrap_err();
    assert_eq!(
        messages(&refused),
        [
            "Units/day has a character that Excel doesn't take there, so Excel's data model can't hold it.",
            "region is also the name of a column, so Excel's data model can't hold it.",
            "In $ has a dollar sign in its name or in a level's, so Excel's data model can't hold it.",
            "region names Gone, which isn't a table, so Excel's data model can't hold it.",
        ]
    );
    assert_eq!(refused[1].object.as_ref().unwrap().id, id("m2"));
}
