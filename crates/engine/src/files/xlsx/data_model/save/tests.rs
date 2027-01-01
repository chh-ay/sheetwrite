use sheetwrite_xlsx::{Limits, RelationshipDefinition};

use super::*;
use crate::files::xlsx::data_model::tests::{old_part, sales_query, tables};

fn planned(table: ModelTable, rows: ModelRows) -> Result<PlannedModel, Refused> {
    let reader = ModelReader::open(old_part(), &Limits::default()).unwrap();
    let old = OldModel::read(reader).unwrap();
    let answer = plan_model(vec![table], "[]", rows, Some(old), &[sales_query().name]);
    answer.unwrap().unwrap()
}

/// The sheet's rows can have changed, so an old column beside them would belong to other rows.
#[test]
fn a_table_on_a_sheet_takes_no_column_from_the_old_model() {
    let sales = tables().remove(0);
    let units = ids(&sales, sales.columns[1].id.as_str());
    let mut rows = ModelRows::default();
    rows.columns.insert(units, RawColumn::default());

    let refused = planned(sales, rows).unwrap_err();
    assert_eq!(
        refused[0].message,
        "The rows of Sales[Region] aren't there, so Excel gets no data model."
    );
}

/// Each table has the column `Key`, with the rows of the table at the same place in an old model.
fn keyed<const COUNT: usize>(
    keys: [(&str, StoredColumnType); COUNT],
    joins: &[(&str, &str)],
) -> ([PlannedTable; COUNT], Definitions) {
    let mut places = 0..;
    let planned_tables = keys.map(|(table, column_type)| PlannedTable {
        id: None,
        name: table.to_owned(),
        query: None,
        columns: vec![PlannedColumn {
            id: None,
            name: "Key".to_owned(),
            column_type,
            rows: Rows::Old(places.next().unwrap(), 0),
        }],
    });
    let key = |table: &str| ColumnName {
        table: table.to_owned(),
        column: "Key".to_owned(),
    };
    let relationships = joins.iter().map(|(from, to)| RelationshipDefinition {
        foreign_key: key(from),
        primary_key: key(to),
        is_inactive: false,
    });
    let definitions = Definitions {
        relationships: relationships.collect(),
        ..Definitions::default()
    };
    (planned_tables, definitions)
}

/// The account numbers of `Lines` and `Sales` would lose digits if `Orders` joined them too.
#[test]
fn a_relationship_that_costs_digits_is_left_out_by_name() {
    let whole = StoredColumnType::WholeNumber;
    let decimal = StoredColumnType::Decimal;
    let longs = PackedValues::Longs {
        numbers: [9_007_199_254_740_993, 1].into(),
        units: 1,
    };
    let long_column = PackedColumn::new(whole, vec![3, 4], longs).unwrap();
    let short = PackedValues::Numbers([1.5, 1.0].into());
    let short_column = PackedColumn::new(decimal, vec![3, 4], short).unwrap();
    let keys = [("Lines", whole), ("Sales", whole), ("Orders", decimal)];
    let (mut planned_tables, mut wanted) = keyed(keys, &[("Lines", "Sales"), ("Orders", "Sales")]);

    let of_file = Definitions {
        tables: keys
            .map(|(name, _)| TableDefinition {
                name: name.to_owned(),
                ..TableDefinition::default()
            })
            .into(),
        ..Definitions::default()
    };
    let placed = of_file
        .tables
        .iter()
        .zip(keys)
        .map(|(table, (_, column_type))| {
            PlacedTable::new(table, None, [("Key", column_type)].into_iter()).unwrap()
        });
    let model = NewModel {
        id: 1 << 100,
        definitions: &of_file,
        tables: placed.collect(),
        pivot_measures: &[],
    };
    let rows_of = |place: ColumnPlace| {
        let is_long = keys[place.table].1 == whole;
        Ok(Cow::Borrowed(if is_long {
            &long_column
        } else {
            &short_column
        }))
    };
    let built = model.build(&rows_of).unwrap();
    let mut part = Vec::new();
    built
        .write_to(|bytes| {
            part.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap();
    let reader = ModelReader::open(part, &Limits::default()).unwrap();
    let mut old = OldModel::read(reader).unwrap();

    let mut losses = FileProblems::default();
    check_keys(
        &mut planned_tables,
        &mut wanted,
        Some(&mut old),
        &mut losses,
    )
    .unwrap();
    assert_eq!(
        losses.as_slice()[0].message,
        "Excel's data model loses the relationship from Orders[Key] to Sales[Key], because the numbers in Sales[Key] are too long for decimal numbers."
    );
    let types = planned_tables.map(|table| table.columns[0].column_type);
    assert_eq!(types, [whole, whole, decimal]);
    assert_eq!(wanted.relationships.len(), 1);
}

/// `Lines` and `Sales` are whole numbers and `Orders` needs decimals, all joined through `Products`.
#[test]
fn keys_that_relationships_join_get_one_type() {
    let whole = StoredColumnType::WholeNumber;
    let keys = [
        ("Lines", whole),
        ("Sales", whole),
        ("Products", whole),
        ("Orders", StoredColumnType::Decimal),
        ("Alone", whole),
    ];
    let joins = [
        ("Lines", "Sales"),
        ("Sales", "Products"),
        ("Orders", "Products"),
    ];
    let (mut planned_tables, mut definitions) = keyed(keys, &joins);

    let mut losses = FileProblems::default();
    check_keys(&mut planned_tables, &mut definitions, None, &mut losses).unwrap();
    let decimal = StoredColumnType::Decimal;
    let types = planned_tables.map(|table| table.columns[0].column_type);
    assert_eq!(types, [decimal, decimal, decimal, decimal, whole]);
}

/// `Lines` joins `Sales` in Excel's model. `Orders`, which needs decimals, is new.
#[test]
fn probe_which_relationship_is_left_out() {
    let whole = StoredColumnType::WholeNumber;
    let decimal = StoredColumnType::Decimal;
    let longs = |numbers: [i64; 2]| {
        let values = PackedValues::Longs {
            numbers: numbers.into(),
            units: 1,
        };
        PackedColumn::new(whole, vec![3, 4], values).unwrap()
    };
    let reals = PackedValues::Numbers([1.5, 1.0].into());
    let columns = [
        longs([9_007_199_254_740_993, 1]),
        longs([1, 2]),
        PackedColumn::new(decimal, vec![3, 4], reals).unwrap(),
    ];
    let keys = [("Lines", whole), ("Sales", whole), ("Orders", decimal)];
    let of_file = Definitions {
        tables: keys
            .map(|(name, _)| TableDefinition {
                name: name.to_owned(),
                ..TableDefinition::default()
            })
            .into(),
        ..Definitions::default()
    };
    for joins in [
        [("Lines", "Sales"), ("Orders", "Sales")],
        [("Orders", "Sales"), ("Lines", "Sales")],
    ] {
        let placed = of_file.tables.iter().zip(keys).map(|(table, (_, column_type))| {
            PlacedTable::new(table, None, [("Key", column_type)].into_iter()).unwrap()
        });
        let model = NewModel {
            id: 1 << 100,
            definitions: &of_file,
            tables: placed.collect(),
            pivot_measures: &[],
        };
        let mut part = Vec::new();
        model
            .build(&|place: ColumnPlace| Ok(Cow::Borrowed(&columns[place.table])))
            .unwrap()
            .write_to(|bytes| {
                part.extend_from_slice(bytes);
                Ok(())
            })
            .unwrap();
        let reader = ModelReader::open(part, &Limits::default()).unwrap();
        let mut old = OldModel::read(reader).unwrap();
        let (mut planned_tables, mut wanted) = keyed(keys, &joins);
        let mut losses = FileProblems::default();
        check_keys(&mut planned_tables, &mut wanted, Some(&mut old), &mut losses).unwrap();
        let told: Vec<_> = losses.as_slice().iter().map(|one| one.message.as_str()).collect();
        let types = planned_tables.map(|table| table.columns[0].column_type);
        println!("O1 in the order {joins:?}: {told:?}; types {types:?}");
    }
}

#[test]
fn a_table_is_spelled_as_in_the_old_model() {
    let mut sales = tables().remove(0);
    sales.excel_name = "SALES".to_owned();
    sales.columns.truncate(1);

    let model = planned(sales, ModelRows::default()).unwrap();
    let names: Vec<&str> = model.tables.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["Sales", "Old"]);
}
