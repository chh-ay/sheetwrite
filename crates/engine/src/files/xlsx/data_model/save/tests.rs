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
    let mut planned_tables = keys.map(|(table, column_type)| PlannedTable {
        id: None,
        name: table.to_owned(),
        query: None,
        columns: vec![PlannedColumn {
            id: None,
            name: "Key".to_owned(),
            column_type,
            rows: Rows::Old(0, 0),
        }],
    });
    let key = |table: &str| ColumnName {
        table: table.to_owned(),
        column: "Key".to_owned(),
    };
    let joins = [
        ("Lines", "Sales"),
        ("Sales", "Products"),
        ("Orders", "Products"),
    ];
    let definitions = Definitions {
        relationships: joins
            .map(|(from, to)| RelationshipDefinition {
                foreign_key: key(from),
                primary_key: key(to),
                is_inactive: false,
            })
            .into(),
        ..Definitions::default()
    };

    check_keys(&mut planned_tables, &definitions).unwrap();
    let decimal = StoredColumnType::Decimal;
    let types = planned_tables.map(|table| table.columns[0].column_type);
    assert_eq!(types, [decimal, decimal, decimal, decimal, whole]);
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
