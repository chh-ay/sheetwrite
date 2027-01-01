//! Changes each text in Excel's own definitions once, and lists the changes that nobody hears of.

use std::io::Cursor;
use std::time::Instant;

use super::*;
use crate::data_model::ModelReader;
use crate::limits::Limits;
use crate::zip::reader::Archive;
use crate::Input;

fn model_part(path: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    let mut archive = Archive::open(Cursor::new(bytes), &Limits::default()).ok()?;
    let mut part = archive.part("xl/model/item.data").ok()??;
    let mut content = Vec::new();
    let mut piece = vec![0; 1 << 16];
    loop {
        match part.read(&mut piece).ok()? {
            0 => return Some(content),
            count => content.extend_from_slice(&piece[..count]),
        }
    }
}

fn files_of(part: Vec<u8>) -> Option<DefinitionFiles> {
    let model = ModelReader::open(part, &Limits::default()).ok()?;
    let mut files = DefinitionFiles::default();
    let paths: Vec<String> = model.paths().map(str::to_owned).collect();
    for (index, path) in paths.iter().enumerate() {
        let list = if path.ends_with(".dim.xml") {
            &mut files.tables
        } else if path.ends_with(".det.xml") {
            &mut files.measure_groups
        } else if path.ends_with(".cub.xml") {
            &mut files.cubes
        } else if path.ends_with(".scr.xml") {
            &mut files.scripts
        } else {
            continue;
        };
        list.push(model.file(index).ok()?);
    }
    Some(files)
}

/// Each text with its path and its place in the file. An empty element counts as one.
fn texts(xml: &str) -> Vec<(String, usize, usize, bool)> {
    let mut found = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(start) = xml[at..].find('<').map(|place| at + place) {
        let Some(end) = xml[start..].find('>').map(|place| start + place) else { break };
        let tag = &xml[start + 1..end];
        at = end + 1;
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if tag.starts_with('/') {
            path.pop();
            continue;
        }
        let whole = tag.trim_end_matches('/').split_whitespace().next().unwrap_or("");
        let name = whole.rsplit(':').next().unwrap_or(whole);
        if tag.ends_with('/') {
            found.push((format!("{}/{name}", path.join("/")), start, end + 1, true));
            continue;
        }
        path.push(name);
        let next = xml[at..].find('<').map_or(xml.len(), |place| at + place);
        if xml[next..].starts_with("</") && next > at {
            found.push((path.join("/"), at, next, false));
        }
    }
    found
}

fn changed(text: &str) -> String {
    match text {
        "true" => "false".into(),
        "false" => "true".into(),
        "True" => "False".into(),
        "False" => "True".into(),
        _ => text.parse::<u64>().map_or_else(|_| format!("{text}Changed"), |number| (number + 1).to_string()),
    }
}

#[test]
fn challenge_every_text_of_excel() {
    let Ok(list) = std::env::var("CH_FILES") else { return };
    let mut known: BTreeMap<String, String> = BTreeMap::new();
    let mut noticed = 0;
    let mut opened = 0;
    for path in std::fs::read_to_string(list).unwrap().lines() {
        let Some(files) = model_part(path).and_then(files_of) else { println!("## not opened: {path}"); continue };
        opened += 1;
        let Ok(before) = read_definitions(&files) else { println!("## not read: {path}"); continue };
        let groups = ["dim", "det", "cub", "scr"];
        for (place, kind) in groups.iter().enumerate() {
            let count = [files.tables.len(), files.measure_groups.len(), files.cubes.len(), files.scripts.len()][place];
            for file in 0..count {
                let original = [&files.tables, &files.measure_groups, &files.cubes, &files.scripts][place][file].clone();
                let xml = String::from_utf8(original.clone()).unwrap();
                for (path, start, end, is_empty) in texts(&xml) {
                    let key = format!("{kind} {path}{}", if is_empty { " (empty)" } else { "" });
                    if known.contains_key(&key) {
                        continue;
                    }
                    let other = if is_empty {
                        let name: String = xml[start + 1..end].trim_end_matches("/>").split_whitespace().next().unwrap().into();
                        format!("{}>Changed</{name}>", xml[start..end].trim_end_matches("/>"))
                    } else {
                        changed(&xml[start..end])
                    };
                    let now = format!("{}{other}{}", &xml[..start], &xml[end..]);
                    let mut copy = DefinitionFiles { tables: files.tables.clone(), measure_groups: files.measure_groups.clone(), cubes: files.cubes.clone(), scripts: files.scripts.clone() };
                    [&mut copy.tables, &mut copy.measure_groups, &mut copy.cubes, &mut copy.scripts][place][file] = now.into_bytes();
                    let is_silent = read_definitions(&copy).is_ok_and(|after| {
                        after.definitions == before.definitions && after.left_outs == before.left_outs && after.table_ids == before.table_ids
                    });
                    noticed += u32::from(!is_silent);
                    let text = xml[start..end].chars().take(40).collect::<String>();
                    known.insert(key, if is_silent { format!("SILENT {text} -> {}", other.chars().take(40).collect::<String>()) } else { String::new() });
                }
            }
        }
    }
    println!("## {opened} models, {} kinds of text, {noticed} noticed", known.len());
    for (key, text) in known.iter().filter(|(_, text)| !text.is_empty()) {
        println!("== {key}: {text}");
    }
}

#[test]
fn challenge_growth_of_names() {
    for count in [2_000, 4_000, 8_000] {
        let columns: String = (0..count).map(|at| format!("<Attribute><ID>c{at}</ID><Name>Column {at}</Name></Attribute>")).collect();
        let levels: String = (0..count).map(|at| format!("<Level><SourceAttributeID>c{at}</SourceAttributeID></Level>")).collect();
        let table = format!("<Load><ObjectDefinition><Dimension><ID>T</ID><Name>T</Name><Attributes>{columns}</Attributes><Hierarchies><Hierarchy><Name>h</Name><Levels>{levels}</Levels></Hierarchy></Hierarchies></Dimension></ObjectDefinition></Load>");
        let start = Instant::now();
        let read = read_definitions(&DefinitionFiles { tables: vec![table.into_bytes()], ..DefinitionFiles::default() }).unwrap();
        println!("## {count} columns as levels of one hierarchy: {:?} ({})", start.elapsed(), read.definitions.tables[0].hierarchies[0].levels.len());

        let script: String = (0..count).map(|at| format!("CREATE MEASURE T[m{at}]=SUM(T[c{at}]);\nCREATE KPI CURRENTCUBE.[m{at}] AS Measures.[m{at}], GOAL = Measures.[_m{at} Goal];")).collect();
        let script = format!("<Load><ObjectDefinition><MdxScript><Commands><Command><Text>{script}</Text></Command></Commands></MdxScript></ObjectDefinition></Load>");
        let start = Instant::now();
        let read = read_definitions(&DefinitionFiles { scripts: vec![script.into_bytes()], ..DefinitionFiles::default() }).unwrap();
        println!("## {count} measures, each with a KPI: {:?} ({})", start.elapsed(), read.definitions.measures.len());
    }
}
