//! Probes of a reviewer. They print what happens.
use std::time::Instant;

use super::*;
use crate::data_model::column_files::packing::{dictionary_file, NewColumn};

/// kind i32, 16 bytes, i64, count i64, size i32.
const FIRST_NUMBER: usize = 4 + 16 + 8 + 8 + 4;

fn longs(bytes: &[u8]) -> Vec<i64> {
    bytes[FIRST_NUMBER..]
        .chunks_exact(8)
        .map(|eight| i64::from_le_bytes(eight.try_into().unwrap()))
        .collect()
}

fn column_named(files: &Files, wanted: &str) -> Result<PackedColumn> {
    let mut model = open(files);
    let table = model.table(TABLE)?;
    let index = table.columns().position(|(name, _)| name == wanted).unwrap();
    model.column(&table, index)
}

#[test]
fn v1_whole_numbers_over_2_to_53() {
    let mut files = stored_table();
    let dictionary = file(&mut files, ".Big.dictionary");
    println!("V1 kind and size: {:?}", &dictionary[..4]);
    let before = [
        9_007_199_254_740_992_i64,
        9_007_199_254_740_993,
        1_234_567_890_123_456_789,
        i64::MAX,
    ];
    for (place, value) in before.iter().enumerate() {
        let at = FIRST_NUMBER + place * 8;
        dictionary[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    let column = column_named(&files, "Big").unwrap();
    let written = dictionary_file(&NewColumn::new(&column).values);
    println!("V1 before {before:?}");
    println!("V1 after  {:?}", &longs(&written)[..4]);
}

#[test]
fn v2_plain_page_with_handles_in_another_order() {
    let mut files = stored_table();
    let values = |files: &Files| match column_named(files, "Region") {
        Ok(column) => format!("{:?}", column.values()),
        Err(error) => format!("error {error}"),
    };
    println!("V2 as stored       {}", values(&files));
    let dictionary = file(&mut files, ".Region.dictionary");
    let end = dictionary.len();
    println!("V2 handles {:?}", &dictionary[end - 32..]);
    let (first, second) = dictionary[end - 16..].split_at_mut(8);
    first.swap_with_slice(second);
    println!("V2 two swapped     {}", values(&files));
    let dictionary = file(&mut files, ".Region.dictionary");
    let copy: [u8; 8] = dictionary[end - 32..end - 24].try_into().unwrap();
    dictionary[end - 8..].copy_from_slice(&copy);
    println!("V2 last as first   {}", values(&files));
}

#[test]
fn h2_many_handles_to_one_coded_text() {
    let mut files = stored_table();
    for count in [1_500_usize, 3_000, 6_000] {
        let mut now = files.clone();
        let dictionary = file(&mut now, ".Note.dictionary");
        let tail = dictionary.len() - 1500 * 8 - 12;
        dictionary.truncate(tail);
        dictionary.extend((count as i64).to_le_bytes());
        dictionary.extend(8_i32.to_le_bytes());
        for _ in 0..count {
            dictionary.extend([0; 8]);
        }
        let stored = dictionary.len();
        let part = part_of(&now).len();
        let start = Instant::now();
        let column = match column_named(&now, "Note") {
            Ok(column) => column,
            Err(error) => {
                println!("H2 {count}: error {error}");
                continue;
            }
        };
        let read = start.elapsed();
        let PackedValues::Texts(texts) = column.values() else {
            panic!()
        };
        let start = Instant::now();
        let new = NewColumn::new(&column);
        let sorted = start.elapsed();
        let written = dictionary_file(&new.values).len();
        println!(
            "H2 handles {count}, one text of {} bytes, dictionary {stored} B, read {read:?}; on save: sorted {sorted:?}, dictionary {written} B, {:?}",
            texts[0].len(),
            start.elapsed(),
        );
    }
}

#[test]
fn h5_reals_that_are_no_numbers() {
    for bad in [f64::NAN, f64::INFINITY] {
        let mut files = stored_table();
        let dictionary = file(&mut files, ".Ratio.dictionary");
        dictionary[FIRST_NUMBER..FIRST_NUMBER + 8].copy_from_slice(&bad.to_le_bytes());
        match column_named(&files, "Ratio") {
            Ok(column) => println!("H5 {bad}: taken, {:?}", column.value_of(3)),
            Err(error) => println!("H5 {bad}: error {error}"),
        }
    }
}

#[test]
fn h6_a_column_with_fewer_rows_than_the_others() {
    let files = stored_table();
    let text = |files: &mut Files| String::from_utf8(file(files, ".tbl.xml").clone()).unwrap();
    let count = text(&mut files.clone()).matches(">1500</Records>").count();
    println!("H6 {count} places have the row count");
    for place in 0..count {
        let mut now = files.clone();
        let whole = text(&mut now);
        let at = whole.match_indices(">1500</Records>").nth(place).unwrap().0;
        let changed = format!("{}>1499{}", &whole[..at], &whole[at + 5..]);
        *file(&mut now, ".tbl.xml") = changed.into_bytes();
        let mut model = open(&now);
        let table = match model.table(TABLE) {
            Ok(table) => table,
            Err(error) => {
                println!("H6 {place}: table refused, {error}");
                continue;
            }
        };
        let lengths: Vec<String> = (0..table.columns().count())
            .map(|index| match model.column(&table, index) {
                Ok(column) => column.ids().len().to_string(),
                Err(error) => format!("{error}"),
            })
            .collect();
        println!("H6 {place}: table {}, columns {lengths:?}", table.row_count());
    }
}

#[test]
fn d3_a_hidden_measure_and_a_level_with_a_name() {
    use crate::data_model::definitions::{read_definitions, DefinitionFiles};
    let script = "<Load><ObjectDefinition><MdxScript><Commands><Command><Text>CREATE MEASURE 'T'[Secret]=1;</Text></Command></Commands><CalculationProperties><CalculationProperty><CalculationReference>[Secret]</CalculationReference><CalculationType>Member</CalculationType><Visible>false</Visible></CalculationProperty></CalculationProperties></MdxScript></ObjectDefinition></Load>";
    let column = |id: &str| format!("<Attribute><ID>{id}</ID><Name>{id}</Name></Attribute>");
    let table = format!("<Load><ObjectDefinition><Dimension><ID>T</ID><Name>T</Name><Attributes>{}{}</Attributes><Hierarchies><Hierarchy><ID>h</ID><Name>Places</Name><Levels><Level><ID>a</ID><Name>Country of sale</Name><SourceAttributeID>ctry</SourceAttributeID></Level></Levels></Hierarchy></Hierarchies></Dimension></ObjectDefinition></Load>", column("ctry"), column("city"));
    let read = read_definitions(&DefinitionFiles {
        tables: vec![table.into_bytes()],
        scripts: vec![script.as_bytes().to_vec()],
        ..DefinitionFiles::default()
    })
    .unwrap();
    println!("D3 hierarchies {:?}", read.definitions.tables[0].hierarchies);
    println!("D3 measures {:?}", read.definitions.measures);
    println!("D3 left out {:?}", read.left_outs);
}

/// For each real workbook's model in PROBE_MODELS: which elements say it.
#[test]
fn d3_real_models() {
    let Ok(folder) = std::env::var("PROBE_MODELS") else {
        return;
    };
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let Ok(model) = ModelReader::open(std::fs::read(&path).unwrap(), &Limits::default()) else {
            println!("D3 {path:?} can't be opened");
            continue;
        };
        let (mut hidden, mut levels, mut odd_names) = (0, 0, 0);
        let places: Vec<String> = model.paths().map(str::to_owned).collect();
        for (index, name) in places.iter().enumerate() {
            let is_script = name.ends_with(".scr.xml");
            if !is_script && !name.ends_with(".dim.xml") {
                continue;
            }
            let xml = String::from_utf8_lossy(&model.file(index).unwrap()).into_owned();
            if is_script {
                for one in xml.split("<CalculationProperty>").skip(1) {
                    let own = one.split("</CalculationProperty>").next().unwrap();
                    let is_hidden = own.contains("<Visible>false");
                    hidden += usize::from(is_hidden);
                    let after = |mark: &str| {
                        let rest = own.split(mark).nth(1).unwrap_or("-");
                        rest.chars().take(60).collect::<String>().replace('\n', " ")
                    };
                    let simple = own.contains("IsSimpleMeasure");
                    println!("D3ref hidden {is_hidden} simple {simple} private {} of {}", after("<Name>IsPrivate</Name>"), after("<CalculationReference>"));
                }
                continue;
            }
            let text = |piece: &str, tag: &str| {
                let rest = piece.split(&format!("<{tag}>")).nth(1)?;
                Some(rest.split('<').next().unwrap().to_owned())
            };
            let columns: std::collections::BTreeMap<String, String> = xml
                .split("<Attribute>")
                .skip(1)
                .filter_map(|piece| Some((text(piece, "ID")?, text(piece, "Name")?)))
                .collect();
            odd_names += columns
                .values()
                .filter(|name| name.contains(['\\', '/', ':', '*', '?', '|', '.']))
                .count();
            for level in xml.split("<Level>").skip(1) {
                let (Some(name), Some(source)) = (text(level, "Name"), text(level, "SourceAttributeID")) else {
                    continue;
                };
                levels += usize::from(columns.get(&source) != Some(&name));
            }
        }
        if hidden + levels + odd_names > 0 {
            println!("D3 {}: hidden measures {hidden}, levels with own names {levels}, columns with a character Excel's files can't have {odd_names}", path.file_name().unwrap().to_string_lossy());
        }
    }
}

/// 65,535 equal bytes in 15: a literal, then a match of all the others.
/// 65,535 equal bytes in 15: a literal, then a match of all the others.
fn packed_block(byte: u8) -> Vec<u8> {
    let mut block = 65_535_u16.to_le_bytes().to_vec();
    let stored = [0xFF, 0xFF, 0xFF, 0x7F, byte, 0x07, 0, 0x0F, 0xFF, 0xFB, 0xFF];
    block.extend((stored.len() as u16).to_le_bytes());
    block.extend(stored);
    block
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn h4_one_stored_file_that_the_log_lists_many_times() {
    let mib: usize = std::env::var("PROBE_MIB").map_or(1, |text| text.parse().unwrap());
    let times: usize = std::env::var("PROBE_TIMES").map_or(1, |text| text.parse().unwrap());
    let mut part = vec![0; 4096];
    let content = packed_block(b' ').repeat(mib * 16);
    let content_at = part.len();
    part.extend(&content);
    part.extend([0; 4]);

    let listed: String = (0..times)
        .map(|index| {
            format!("<BackupFile><Path>T{index}.0.dim.xml</Path><StoragePath>x</StoragePath></BackupFile>")
        })
        .collect();
    let log = utf16(&format!("<BackupLog><ServerRoot>C</ServerRoot>{listed}</BackupLog>"));
    let log_at = part.len();
    part.extend(&log);
    part.extend([0; 4]);

    let entry = |name: &str, at: usize, size: usize| {
        format!("<BackupFile><Path>{name}</Path><m_cbOffsetHeader>{at}</m_cbOffsetHeader><Size>{}</Size></BackupFile>", size + 4)
    };
    let directory = utf16(&format!(
        "<D>{}{}</D>",
        entry("x", content_at, content.len()),
        entry("LOG", log_at, log.len())
    ));
    let directory_at = part.len();
    part.extend(&directory);
    let header = utf16(&format!(
        "<BackupLog><m_cbOffsetHeader>{directory_at}</m_cbOffsetHeader><DataSize>{}</DataSize></BackupLog>",
        directory.len()
    ));
    part[..header.len()].copy_from_slice(&header);

    let size = part.len();
    let model = ModelReader::open(part, &Limits::default()).unwrap();
    println!("H4 one file unpacks to {:?}", model.file(0).map(|file| file.len()));
    let start = Instant::now();
    let read = model.definitions().map(|_| ());
    println!("H4 part of {size} B, {times} times {mib} MiB: {read:?} after {:?}", start.elapsed());
}
