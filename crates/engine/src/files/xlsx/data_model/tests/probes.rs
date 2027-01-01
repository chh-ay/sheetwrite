//! Probes of a reviewer. They print what happens.
use std::collections::BTreeMap;

use sheetwrite_document::PackedValue;
use sheetwrite_xlsx::TableQuery;

use super::*;

const GUID: &str = "0a000000-0000-4000-8000-000000000001";

fn named(name: &str) -> TableDefinition {
    TableDefinition {
        name: name.to_owned(),
        ..TableDefinition::default()
    }
}

fn part_of(
    definitions: &Definitions,
    columns: &[(&str, &PackedColumn)],
    query: Option<&TableQuery>,
) -> Vec<u8> {
    let tables = definitions.tables.iter().map(|table| {
        let typed = columns.iter().map(|(name, column)| (*name, column.column_type()));
        PlacedTable::new(table, query, typed).unwrap()
    });
    let model = NewModel {
        id: 1 << 100,
        definitions,
        tables: tables.collect(),
        pivot_measures: &[],
    };
    bytes_of(&model.build(&|place| Ok(Cow::Borrowed(columns[place.column].1))).unwrap())
}

fn bytes_of(built: &sheetwrite_xlsx::BuiltModel) -> Vec<u8> {
    let mut part = Vec::new();
    built
        .write_to(|bytes| {
            part.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap();
    part
}

fn texts() -> PackedColumn {
    let texts = PackedValues::Texts(["MARKER one".into(), "two".into()].into());
    PackedColumn::new(StoredColumnType::Text, vec![3, 4], texts).unwrap()
}

fn known(name: &str, column: &str) -> ModelTable {
    ModelTable {
        id: id("t1"),
        name: name.to_owned(),
        excel_name: name.to_owned(),
        columns: vec![TableColumn {
            id: ColumnId::new("c0").unwrap(),
            name: column.to_owned(),
        }],
        names_at_opening: Vec::new(),
    }
}

fn old(part: Vec<u8>) -> OldModel {
    OldModel::read(ModelReader::open(part, &Limits::default()).unwrap()).unwrap()
}

#[test]
fn e2_damaged_rows_of_a_query_table_whose_sheet_is_deleted() {
    let definitions = Definitions {
        tables: vec![named("Sales")],
        ..Definitions::default()
    };
    let query = TableQuery {
        name: "Sales".to_owned(),
        connection: "Query - Sales".to_owned(),
        data_source: GUID.to_owned(),
    };
    let rows = texts();
    let mut part = part_of(&definitions, &[("Region", &rows)], Some(&query));
    let marker: Vec<u8> = "MARKER".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let first = part.windows(marker.len()).position(|bytes| bytes == marker).unwrap();
    part[first - 28] ^= 0xFF;
    for tables in [Vec::new(), vec![known("Sales", "Region")]] {
        let what = tables.len();
        let answer = plan_model(tables, "[]", ModelRows::default(), Some(old(part.clone())), &["Sales".to_owned()]);
        match answer.unwrap().unwrap() {
            Ok(planned) => println!(
                "E2 tables known to the workbook {what}: losses {:?}, build {:?}",
                messages(planned.losses.as_slice()),
                planned.build(&[]).map(|_| ()).map_err(|error| error.to_string())
            ),
            Err(problems) => println!("E2 tables known {what}: refused {:?}", messages(&problems)),
        }
    }
}

#[test]
fn n1_odd_names_of_tables_and_columns() {
    let rows = texts();
    for (table, column) in [
        ("Sales", "RowNumber"),
        ("Sales", "rownumber"),
        ("Sales", "Price$"),
        ("Sa$les", "Region"),
        ("Sales 2024", "Region"),
        ("Sales", "..."),
        ("Sales", "ß/İ"),
    ] {
        let definitions = Definitions {
            tables: vec![named(table)],
            ..Definitions::default()
        };
        let part = part_of(&definitions, &[(column, &rows)], None);
        let reader = ModelReader::open(part, &Limits::default()).unwrap();
        let ids = reader.definitions().unwrap().table_ids;
        let found = reader.table(&ids[0]).map(|layout| {
            let names: Vec<_> = layout.columns().map(|(name, _)| name.to_owned()).collect();
            (names, layout.row_count())
        });
        let files: Vec<_> = reader.paths().filter(|path| path.contains(".idf")).map(|path| path.rsplit('\\').next().unwrap().to_owned()).collect();
        println!("N1 {table:?}[{column:?}] reads back as {:?}; files {files:?}", found.map_err(|error| error.to_string()));
    }
}

#[test]
fn k1_a_long_key_beside_a_decimal_one() {
    let longs = [9_007_199_254_740_992_i64, 9_007_199_254_740_993];
    let values = PackedValues::Longs {
        numbers: longs.into(),
        units: 1,
    };
    let column = PackedColumn::new(StoredColumnType::WholeNumber, vec![3, 4], values).unwrap();
    let decimal = column.with_number_type(StoredColumnType::Decimal);
    println!("K1 as decimals: {:?} and {:?}", decimal.value(0), decimal.value(1));
}

/// Every value, exactly.
fn content(reader: &mut ModelReader<Vec<u8>>, table_id: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let layout = reader.table(table_id).map_err(|error| error.to_string())?;
    let names: Vec<(String, String)> = layout.columns().map(|(name, kind)| (name.to_owned(), format!("{kind:?}"))).collect();
    let mut all = BTreeMap::new();
    for (index, (name, kind)) in names.into_iter().enumerate() {
        reader.forget_used_bytes();
        let column = reader.column(&layout, index).map_err(|error| error.to_string())?;
        let exact = |row: u32| {
            let id = column.ids()[usize::try_from(row).unwrap()];
            if let (PackedValues::Longs { numbers, units }, true) = (column.values(), id >= 3) {
                return format!("{}/{units}", numbers[usize::try_from(id - 3).unwrap()]);
            }
            match column.value(row) {
                PackedValue::Number(number) => match kind.as_str() {
                    "WholeNumber" => format!("{number:.0}/1"),
                    "Currency" => format!("{:.0}/10000", number * 10_000.0),
                    _ => format!("{number:?}"),
                },
                PackedValue::Logical(is_true) => format!("{}/1", u8::from(is_true)),
                other => format!("{other:?}"),
            }
        };
        all.insert(format!("{name}: {kind}"), (0..layout.row_count()).map(exact).collect());
    }
    Ok(all)
}

/// Each real model goes through a new one, with nothing changed and all queries there.
#[test]
fn r1_real_models_written_anew() {
    let Ok(folder) = std::env::var("PROBE_MODELS") else {
        return;
    };
    let mut counts = BTreeMap::<&str, u32>::new();
    let mut paths: Vec<_> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(&path).unwrap();
        let Ok(mut before) = ModelReader::open(bytes.clone(), &Limits::default()) else {
            *counts.entry("not opened").or_default() += 1;
            println!("R1 {name}: not opened");
            continue;
        };
        let read = match before.definitions() {
            Ok(read) => read,
            Err(error) => {
                println!("R1 {name}: definitions {error}");
                continue;
            }
        };
        let old_model = match OldModel::read(ModelReader::open(bytes, &Limits::default()).unwrap()) {
            Ok(old_model) => old_model,
            Err(error) => {
                println!("R1 {name}: not read as an old model, {error}");
                continue;
            }
        };
        let queries: Vec<String> = old_model.queries().map(str::to_owned).collect();
        let planned = match plan_model(Vec::new(), "[]", ModelRows::default(), Some(old_model), &queries).unwrap().unwrap() {
            Ok(planned) => planned,
            Err(problems) => {
                *counts.entry("refused").or_default() += 1;
                println!("R1 {name}: refused {:?}", messages(&problems));
                continue;
            }
        };
        let losses = messages(planned.losses.as_slice()).join(" | ");
        let built = match planned.build(&[]) {
            Ok(built) => built,
            Err(error) => {
                *counts.entry("BUILD FAILED").or_default() += 1;
                println!("R1 {name}: BUILD FAILED {error}; losses {losses}");
                continue;
            }
        };
        let mut after = ModelReader::open(bytes_of(&built), &Limits::default()).unwrap();
        let again = after.definitions().unwrap();
        let mut same = true;
        for (table, table_id) in read.definitions.tables.iter().zip(&read.table_ids) {
            let place = again.definitions.tables.iter().position(|one| one.name == table.name);
            let was = content(&mut before, table_id);
            let is = place.map(|place| content(&mut after, &again.table_ids[place]));
            if is.as_ref() != Some(&was) {
                same = false;
                let differs = match (&was, &is) {
                    (Ok(was), Some(Ok(is))) => was.iter().filter(|(column, values)| is.get(*column) != Some(values)).map(|(column, _)| column.clone()).collect::<Vec<_>>().join(", "),
                    _ => format!("{:?} / {:?}", was.as_ref().err(), is.as_ref().map(|one| one.as_ref().err())),
                };
                println!("R1 {name}: table {} differs: {differs}", table.name);
            }
        }
        *counts.entry(if same { "rows the same" } else { "ROWS DIFFER" }).or_default() += 1;
        let sorted = |list: &[RelationshipDefinition]| {
            let mut texts: Vec<_> = list.iter().map(|one| format!("{one:?}")).collect();
            texts.sort();
            texts
        };
        if sorted(&read.definitions.relationships) != sorted(&again.definitions.relationships) {
            *counts.entry("relationships differ").or_default() += 1;
            println!("R1 {name}: relationships {} -> {}", read.definitions.relationships.len(), again.definitions.relationships.len());
        }
        if read.definitions.measures != again.definitions.measures {
            *counts.entry("measures differ").or_default() += 1;
            println!("R1 {name}: measures {} -> {}", read.definitions.measures.len(), again.definitions.measures.len());
        }
        if !losses.is_empty() {
            *counts.entry("with losses told").or_default() += 1;
            println!("R1 {name}: told {losses}");
        }
    }
    println!("R1 {counts:?}");
}

#[test]
fn d7_many_measures() {
    let (tables, saved) = (tables(), Document::default());
    for count in [500, 1_000, 2_000, 20_000] {
        let measures = (0..count).map(|number| FormulaDefinition {
            table: "Sales".to_owned(),
            name: format!("M{number}"),
            formula: "SUM(Sales[Units])".to_owned(),
        });
        let definitions = Definitions {
            measures: measures.collect(),
            ..Definitions::default()
        };
        let start = std::time::Instant::now();
        let read = read_model(&definitions, &tables, &saved);
        println!("D7 {count} measures, {} problems: {:?}", read.problems.len(), start.elapsed());
    }
}
