use std::borrow::Cow;
use std::collections::BTreeSet;
use std::rc::Rc;

use sheetwrite_document::{PackedColumn, PackedValues, StoredColumnType};

use super::*;
use crate::data_model::column_files::hierarchy_members::Members;
use crate::data_model::column_files::packing::NewColumn;
use crate::data_model::definitions::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
    TableDefinition,
};
use crate::data_model::known_tables::TableSource;
use crate::data_model::new_model::{ColumnPlace, NewTable, PivotMeasure, Summary};
use crate::{Limits, ModelReader};

/// `ids` are the places of the values, and 2 is a blank.
fn texts(ids: &[i32], values: &[&str]) -> PackedColumn {
    let texts = values.iter().map(|text| Rc::from(*text)).collect();
    PackedColumn::new(
        StoredColumnType::Text,
        ids.to_vec(),
        PackedValues::Texts(texts),
    )
    .unwrap()
}

fn numbers(column_type: StoredColumnType, values: &[f64]) -> PackedColumn {
    let ids = (3..).take(values.len()).collect();
    PackedColumn::new(column_type, ids, PackedValues::Numbers(values.into())).unwrap()
}

fn column_name(table: &str, column: &str) -> ColumnName {
    ColumnName {
        table: table.to_owned(),
        column: column.to_owned(),
    }
}

fn formula(table: &str, name: &str, formula: &str) -> FormulaDefinition {
    FormulaDefinition {
        table: table.to_owned(),
        name: name.to_owned(),
        formula: formula.to_owned(),
    }
}

fn relationship(foreign: &str, primary: &str, is_inactive: bool) -> RelationshipDefinition {
    RelationshipDefinition {
        foreign_key: column_name("Sales", foreign),
        primary_key: column_name("Größe's [1]", primary),
        is_inactive,
    }
}

fn definitions() -> Definitions {
    Definitions {
        tables: vec![
            TableDefinition {
                name: "Sales".to_owned(),
                calculated_columns: vec![formula("Sales", "Double", "[Units] * 2 <> 4 && TRUE()")],
                ..TableDefinition::default()
            },
            TableDefinition {
                name: "Größe's [1]".to_owned(),
                hierarchies: vec![HierarchyDefinition {
                    name: "By area".to_owned(),
                    levels: vec!["Area".to_owned(), "ID".to_owned()],
                }],
                date_column: Some("Opened".to_owned()),
                ..TableDefinition::default()
            },
        ],
        relationships: vec![
            relationship("Region", "ID", false),
            relationship("Second", "ID", true),
        ],
        measures: vec![formula(
            "Sales",
            "Sum ] of; units",
            "SUM(Sales[Units]) & \"a;\nb\"",
        )],
    }
}

fn heads(names: &[&str], columns: &[PackedColumn]) -> Vec<(String, StoredColumnType)> {
    let named = names.iter().zip(columns);
    named
        .map(|(name, column)| ((*name).to_owned(), column.column_type()))
        .collect()
}

fn written(model: &NewModel<'_>, rows: &[&[PackedColumn]]) -> ModelReader<Vec<u8>> {
    let rows_of = |place: ColumnPlace| Ok(Cow::Borrowed(&rows[place.table][place.column]));
    let mut part = Vec::new();
    let built = model.build(&rows_of).unwrap();
    built
        .write_to(|bytes| {
            part.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap();
    ModelReader::open(part, &Limits::default()).unwrap()
}

#[test]
fn a_written_model_reads_back_as_it_was() {
    let known = definitions();
    let sales = [
        texts(&[3, 4, 2, 3], &["east", "NORTH"]),
        texts(&[2, 2, 2, 2], &[]),
        numbers(StoredColumnType::WholeNumber, &[1.0, 5e12, -3.0, 4.0]),
        numbers(
            StoredColumnType::Currency,
            &[1.2345, -2.5, 0.0001, 900_000_000_000.123_4],
        ),
        numbers(StoredColumnType::Decimal, &[2.0, 1e13, -6.5, 8.0]),
    ];
    let regions = [
        texts(&[3, 4], &["North", "East"]),
        texts(&[3, 3], &["Here"]),
        numbers(StoredColumnType::Date, &[45_000.0, 45_001.5]),
    ];
    let query = TableQuery {
        name: r#"Regions; "all""#.to_owned(),
        connection: r#"Query - Regions; "all""#.to_owned(),
        data_source: "0a000000-0000-4000-8000-000000000001".to_owned(),
    };
    let tables = [
        NewTable {
            columns: heads(&["Region", "Second", "Units", "Price", "Double"], &sales),
            query: None,
        },
        NewTable {
            columns: heads(&["ID", "Area", "Opened"], &regions),
            query: Some(query.clone()),
        },
    ];
    let model = NewModel {
        id: 0x0a00_0000_0000_4000_8000_0000_0000_0000,
        definitions: &known,
        tables: &tables,
        pivot_measures: &[PivotMeasure {
            name: "Sum of Units".to_owned(),
            column: column_name("Sales", "Units"),
            summary: Summary::Sum,
        }],
    };
    let stored = [sales.as_slice(), &regions];
    let mut reader = written(&model, &stored);
    let (read, left_out) = reader.definitions().unwrap();
    assert_eq!(read, known);
    assert!(left_out.is_empty(), "{left_out:?}");
    assert!(reader.is_from_sheetwrite());

    let known_tables = reader.known_tables().unwrap();
    let sources: Vec<_> = known_tables.iter().map(|table| &table.source).collect();
    assert_eq!(sources, [&TableSource::Sheet, &TableSource::Query(query)]);

    for (table, columns) in tables.iter().zip(stored) {
        let name = &known.tables[usize::from(table.query.is_some())].name;
        let layout = reader.table(name).unwrap();
        for (index, (column, _)) in layout.columns().enumerate() {
            let place = table.columns.iter().position(|(known, _)| known == column);
            let expected = &columns[place.unwrap()];
            let found = reader.column(&layout, index).unwrap();
            assert_eq!(found.column_type(), expected.column_type(), "{column}");
            for row in 0..layout.row_count() {
                assert_eq!(found.value(row), expected.value(row), "{column} {row}");
            }
        }
    }

    let other_id = NewModel {
        id: 0x0b00_0000_0000_4000_8000_0000_0000_0000,
        ..model
    };
    let other = written(&other_id, &stored);
    let mut shared = ids_of(&reader);
    shared.retain(|id| ids_of(&other).contains(id));
    let query_id = "0A000000-0000-4000-8000-000000000001".to_owned();
    assert_eq!(shared, BTreeSet::from([query_id]));
}

fn ids_of(model: &ModelReader<Vec<u8>>) -> BTreeSet<String> {
    let xml = (0..model.paths().count()).map(|index| model.file(index).unwrap());
    let texts: Vec<String> = xml
        .filter_map(|file| String::from_utf8(file).ok())
        .collect();
    let words = texts
        .iter()
        .flat_map(|text| text.split(['<', '>', '"', '$']));
    let is_guid = |word: &&str| word.len() == 36 && word.matches('-').count() == 4;
    words.filter(is_guid).map(str::to_uppercase).collect()
}

/// Rows: Asia/Hue, Europe/Bonn, Asia/Bonn, Asia/Hue, and one without a city.
#[test]
fn the_members_of_a_hierarchy_stand_in_the_order_of_their_values() {
    let areas = texts(&[3, 4, 3, 3, 4], &["Asia", "Europe"]);
    let cities = texts(&[3, 4, 4, 3, 2], &["Hue", "Bonn"]);
    let members = Members::of(&[NewColumn::new(&areas), NewColumn::new(&cities)]);

    assert_eq!(members.level_starts, [0, 2]);
    // Asia, Europe; Bonn and Hue in Asia; a blank and Bonn in Europe.
    assert_eq!(members.ids, [3, 4, 4, 3, 2, 4]);
    assert_eq!(members.parents, [-1, -1, 0, 0, 1, 1]);
    assert_eq!(members.first_children, [2, 4, -1, -1, -1, -1]);
    assert_eq!(members.child_counts, [2, 2, -1, -1, -1, -1]);
}
