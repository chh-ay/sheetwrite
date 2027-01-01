use std::borrow::Cow;

use sheetwrite_document::{
    CalculatedColumn, DateTable, DaxFormula, Hierarchy, HierarchyLevels, MadeBy, Measure,
    ModelColumn, ModelName, ObjectChange, ObjectChanges, ObjectScope, OnDemandObject, PackedColumn,
    PackedValues, Relationship, StoredColumnType,
};
use sheetwrite_xlsx::{
    ColumnName, FormulaDefinition, Limits, ModelReader, NewModel, PlacedTable,
    RelationshipDefinition, TableDefinition, TableQuery,
};

use super::objects::{ExcelObject, ModelObject};
use super::save::for_excel::definitions_for_excel;
use super::save::{plan_model, ModelRows, OldModel};
use super::*;

mod probes;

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
pub(super) fn tables() -> Vec<ModelTable> {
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
        names_at_opening: Vec::new(),
    };
    vec![
        table("t1", "Sales", "Sales", &["Region", "Units"]),
        table("t2", "Loaded", "Größe", &["Region", "Day", "Area"]),
    ]
}

fn places(own_name: &str) -> OnDemandObject {
    let levels = ["c0", "double"].map(|level| ColumnId::new(level).unwrap());
    OnDemandObject::Hierarchy(Hierarchy {
        id: id("places"),
        name: name(own_name),
        table_id: id("t1"),
        levels: HierarchyLevels::new(levels.to_vec()).unwrap(),
    })
}

/// What this program saved beside Excel's model.
fn saved() -> Document {
    let mut document = Document::default();
    let total = "=VAR Loaded2 = 1 RETURN SUMX(Loaded, Loaded2) + COUNTA(Loaded[Area])";
    put(
        &mut document,
        vec![
            OnDemandObject::CalculatedColumn(CalculatedColumn {
                id: id("double"),
                name: name("Double"),
                table_id: id("t1"),
                formula: dax("=Sales[Units] * 2"),
                position: 0,
            }),
            places("Places"),
            OnDemandObject::DateTable(DateTable {
                id: id("t2"),
                column_id: ColumnId::new("c1").unwrap(),
            }),
            OnDemandObject::Relationship(Relationship {
                id: id("mine"),
                foreign_key: column("t1", "c0"),
                primary_key: column("t2", "c0"),
                is_inactive: true,
            }),
            OnDemandObject::Measure(Measure {
                id: id("measure-1"),
                name: name("Total"),
                table_id: id("t2"),
                formula: dax(total),
                position: 0,
            }),
        ],
    );
    document
}

fn put(document: &mut Document, objects: Vec<OnDemandObject>) {
    let changes = objects
        .into_iter()
        .map(|object| ObjectChange::Put {
            scope: ObjectScope::Workbook,
            object: object.into(),
        })
        .collect();
    document
        .change_tabs_and_objects(
            Vec::new(),
            ObjectChanges::new(changes).unwrap(),
            MadeBy::ThisPerson,
        )
        .unwrap();
}

fn messages(problems: &[Problem]) -> Vec<&str> {
    problems.iter().map(|one| one.message.as_str()).collect()
}

pub(super) fn sales_query() -> TableQuery {
    TableQuery {
        name: "Sales".to_owned(),
        connection: "Query - Sales".to_owned(),
        data_source: "0a000000-0000-4000-8000-000000000001".to_owned(),
    }
}

/// A model of `Sales`, which [`sales_query`] loads, and `Old`, both with the column `Region`.
pub(super) fn old_part() -> Vec<u8> {
    let named = |name: &str| TableDefinition {
        name: name.to_owned(),
        ..TableDefinition::default()
    };
    let definitions = Definitions {
        tables: vec![named("Sales"), named("Old")],
        ..Definitions::default()
    };
    let texts = PackedValues::Texts(["MARKER one".into(), "two".into()].into());
    let column = PackedColumn::new(StoredColumnType::Text, vec![3, 4], texts).unwrap();
    let typed = || [("Region", StoredColumnType::Text)].into_iter();
    let query = sales_query();
    let placed = definitions.tables.iter();
    let model = NewModel {
        id: 1 << 100,
        definitions: &definitions,
        tables: placed
            .map(|table| {
                let loaded_by = (table.name == query.name).then_some(&query);
                PlacedTable::new(table, loaded_by, typed()).unwrap()
            })
            .collect(),
        pivot_measures: &[],
    };
    let mut part = Vec::new();
    let built = model.build(&|_| Ok(Cow::Borrowed(&column))).unwrap();
    built
        .write_to(|bytes| {
            part.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap();
    part
}

#[test]
fn a_table_whose_rows_are_damaged_is_lost_by_name() {
    let mut part = old_part();
    // The page of texts begins 28 bytes before its first text.
    let marker: Vec<u8> = "MARKER".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut places = part.windows(marker.len());
    let first = places.position(|bytes| bytes == marker).unwrap();
    part[first - 28] ^= 0xFF;

    // The workbook still knows a table whose sheet was deleted.
    let mut of_deleted_sheet = tables();
    of_deleted_sheet.truncate(1);
    of_deleted_sheet[0].columns.truncate(1);
    for workbook_tables in [Vec::new(), of_deleted_sheet] {
        let reader = ModelReader::open(part.clone(), &Limits::default()).unwrap();
        let old = OldModel::read(reader).unwrap();
        let queries = [sales_query().name];
        let rows = ModelRows::default();
        let answer = plan_model(workbook_tables, "[]", rows, Some(old), &queries);
        let planned = answer.unwrap().unwrap().unwrap();
        let losses = messages(planned.losses.as_slice());
        assert_eq!(losses.len(), 1);
        assert!(losses[0].ends_with("whose rows are damaged."), "{losses:?}");
        assert_eq!(planned.tables.len(), 1);
        planned.build(&[]).unwrap();
    }
}

#[test]
fn a_model_comes_back_from_the_names_of_a_file_as_it_was() {
    let tables = tables();
    let saved = saved();
    let written = definitions_for_excel(&ModelObject::all(&saved), &tables).unwrap();
    assert_eq!(
        written.measures[0].formula,
        "VAR Loaded2 = 1 RETURN SUMX('Größe', Loaded2) + COUNTA('Größe'[Area])"
    );

    let read = read_model(&written, &tables, &saved);
    let objects = ModelObject::all(&read.document);
    assert_eq!(objects, ModelObject::all(&saved));
    assert_eq!(messages(&read.problems), [""; 0]);
}

#[test]
fn saved_objects_of_tables_that_excel_does_not_know_stay() {
    // Excel's model has only `Loaded`, whose mark as a date table somebody removed there.
    let (definitions, tables, saved) = (Definitions::default(), tables(), saved());
    let read = read_model(&definitions, &tables[1..], &saved);

    let mut expected = ModelObject::all(&saved);
    expected.retain(|object| !matches!(object, ModelObject::DateTable(_)));
    assert_eq!(ModelObject::all(&read.document), expected);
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
    let (tables, saved) = (tables(), saved());
    let read = read_model(&definitions, &tables, &saved);

    // `measure-1` was saved beside the model, which doesn't have it.
    let measures: Vec<_> = ModelObject::all(&read.document)
        .into_iter()
        .filter_map(|object| {
            let ModelObject::Measure(one) = object else {
                return None;
            };
            Some(one.id.as_str().to_owned() + one.formula.as_str())
        })
        .filter(|one| !one.starts_with("measure-1"))
        .collect();
    assert_eq!(
        measures,
        ["measure-2=SUM(Sales[Units])", "measure-4=COUNTROWS(Loaded)"]
    );
    assert_eq!(
        messages(&read.problems),
        [
            "The relationship from Sales[Gone] to Größe[Region] names a column that isn't there, so it was left out.",
            "The relationship from Sales[Units] to Größe[Area] would connect two tables a second time, so it was left out.",
            "The measure Odd uses the function NOSUCHFUNCTION, which isn't available here, so it was left out.",
        ]
    );
    let relationships = &definitions.relationships;
    assert_eq!(
        read.unread,
        [
            ExcelObject::Relationship(&relationships[0]),
            ExcelObject::Relationship(&relationships[2]),
            ExcelObject::Measure(&definitions.measures[1]),
        ]
    );
}

#[test]
fn everything_that_excel_cannot_hold_is_told() {
    let (mut tables, mut model) = (tables(), saved());
    tables[0].columns[1].name = "Units/day".to_owned();
    tables[0].excel_name = "Sales/2024".to_owned();
    let region = OnDemandObject::Measure(Measure {
        id: id("m2"),
        name: name("region"),
        table_id: id("t1"),
        formula: dax("=COUNTROWS('Gone')"),
        position: 1,
    });
    put(&mut model, vec![region, places("In $")]);

    let refused = definitions_for_excel(&ModelObject::all(&model), &tables).unwrap_err();
    assert_eq!(
        messages(&refused),
        [
            "Sales/2024 has a character that Excel doesn't take there, so Excel's data model can't hold it.",
            "In $ has a dollar sign in its name or in a level's, so Excel's data model can't hold it.",
            "region is also the name of a column, so Excel's data model can't hold it.",
            "region names Gone, which isn't a table, so Excel's data model can't hold it.",
        ]
    );
    assert_eq!(refused[2].object.as_ref().unwrap().id, id("m2"));
}
