use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use serde_json::Value;
use sheetwrite_xlsx::error::Input;
use sheetwrite_xlsx::error::Limits;
use sheetwrite_xlsx::PackageReader;

fn scratch(file_name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(file_name);
    path.to_str().unwrap().to_owned()
}

/// A path where no file is yet.
pub(crate) fn new_path(file_name: &str) -> String {
    let path = scratch(file_name);
    _ = fs::remove_file(&path);
    path
}

pub(crate) fn write_edits(file_name: &str, edits: &Value) -> String {
    let path = scratch(file_name);
    fs::write(&path, edits.to_string()).unwrap();
    path
}

/// The XML of the first sheet.
pub(crate) fn sheet_xml(path: &str) -> String {
    let file = fs::read(path).unwrap();
    let mut package = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut part = package.part("xl/worksheets/sheet1.xml").unwrap();
    let mut xml = Vec::new();
    let mut chunk = [0; 1000];
    loop {
        match part.read(&mut chunk).unwrap() {
            0 => return String::from_utf8(xml).unwrap(),
            count => xml.extend_from_slice(&chunk[..count]),
        }
    }
}
