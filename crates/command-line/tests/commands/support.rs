use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;
use sheetwrite_xlsx::{PackageWriter, Target};

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

pub(crate) struct Written<'a> {
    pub(crate) file_name: &'a str,
    /// What `workbook.xml` has after its sheets.
    pub(crate) after_sheets: &'a str,
    /// The name of each sheet, and what is inside its `<worksheet>`.
    pub(crate) sheets: &'a [(&'a str, &'a str)],
    /// The rest of the `<table>` tag, after its name, and what is inside. It is on the first sheet.
    pub(crate) table: Option<&'a str>,
    /// The `<location>` of a pivot on the first sheet, as its attributes.
    pub(crate) pivot: Option<&'a str>,
    /// The `<xf>` of each cell format.
    pub(crate) formats: Option<&'a str>,
}

/// Writes a workbook of its own for each test, because they run at once.
pub(crate) fn write_workbook(workbook: &Written<'_>) -> PathBuf {
    let mut package = PackageWriter::new(Vec::new());
    let main_part = Target::Part("xl/workbook.xml".to_owned());
    let relationship = format!("{OFFICE}/officeDocument");
    package.relate(&relationship, main_part).unwrap();

    let mut part = package.start_part("xl/workbook.xml", "").unwrap();
    let mut listed = String::new();
    for (index, (name, _)) in workbook.sheets.iter().enumerate() {
        let number = index + 1;
        let sheet_part = Target::Part(format!("xl/worksheets/sheet{number}.xml"));
        part.relate(&format!("{OFFICE}/worksheet"), sheet_part)
            .unwrap();
        listed.push_str(&format!(
            "<sheet name=\"{name}\" sheetId=\"{number}\" r:id=\"rId{number}\"/>"
        ));
    }

    if workbook.formats.is_some() {
        let styles_part = Target::Part("xl/styles.xml".to_owned());
        part.relate(&format!("{OFFICE}/styles"), styles_part)
            .unwrap();
    }

    let after_sheets = workbook.after_sheets;
    let workbook_xml = format!(
        "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\"><sheets>{listed}</sheets>{after_sheets}\
         </workbook>"
    );
    part.write(workbook_xml.as_bytes()).unwrap();
    package = part.finish().unwrap();

    for (index, (_, content)) in workbook.sheets.iter().enumerate() {
        let name = format!("xl/worksheets/sheet{}.xml", index + 1);
        let mut sheet = package.start_part(&name, "").unwrap();
        let sheet_xml = format!("<worksheet xmlns=\"{MAIN}\">{content}</worksheet>");
        sheet.write(sheet_xml.as_bytes()).unwrap();

        let table = workbook.table.filter(|_| index == 0);
        if table.is_some() {
            let table_part = Target::Part("xl/tables/table1.xml".to_owned());
            sheet
                .relate(&format!("{OFFICE}/table"), table_part)
                .unwrap();
        }
        if workbook.pivot.is_some_and(|_| index == 0) {
            let pivot_part = Target::Part("xl/pivotTables/pivotTable1.xml".to_owned());
            sheet
                .relate(&format!("{OFFICE}/pivotTable"), pivot_part)
                .unwrap();
        }
        package = sheet.finish().unwrap();
    }

    if let Some(formats) = workbook.formats {
        let mut styles = package.start_part("xl/styles.xml", "").unwrap();
        let xml = format!("<styleSheet xmlns=\"{MAIN}\"><cellXfs>{formats}</cellXfs></styleSheet>");
        styles.write(xml.as_bytes()).unwrap();
        package = styles.finish().unwrap();
    }

    if let Some(location) = workbook.pivot {
        let mut pivot = package
            .start_part("xl/pivotTables/pivotTable1.xml", "")
            .unwrap();
        let xml = format!(
            "<pivotTableDefinition xmlns=\"{MAIN}\"><location {location}/></pivotTableDefinition>"
        );
        pivot.write(xml.as_bytes()).unwrap();
        package = pivot.finish().unwrap();
    }

    if let Some(content) = workbook.table {
        let mut table = package.start_part("xl/tables/table1.xml", "").unwrap();
        let table_xml = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" {content}</table>"
        );
        table.write(table_xml.as_bytes()).unwrap();
        package = table.finish().unwrap();
    }

    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(workbook.file_name);
    std::fs::write(&path, package.finish().unwrap()).unwrap();
    path
}

pub(crate) fn one_sheet(file_name: &str, rows: &str) -> String {
    let content = format!("<sheetData>{rows}</sheetData>");
    let path = write_workbook(&Written {
        file_name,
        after_sheets: "",
        sheets: &[("Data", &content)],
        table: None,
        pivot: None,
        formats: None,
    });
    path.to_str().unwrap().to_owned()
}

pub(crate) struct Ran {
    pub(crate) exit_code: i32,
    pub(crate) output: String,
    pub(crate) messages: String,
}

pub(crate) fn run(arguments: &[&str]) -> Ran {
    run_command(Command::new(env!("CARGO_BIN_EXE_sheetwrite")).args(arguments))
}

pub(crate) fn run_command(command: &mut Command) -> Ran {
    let ran = command.output().unwrap();

    Ran {
        exit_code: ran.status.code().unwrap(),
        output: String::from_utf8(ran.stdout).unwrap(),
        messages: String::from_utf8(ran.stderr).unwrap(),
    }
}

/// The report without the file's path, which differs from machine to machine.
pub(crate) fn run_for_json(arguments: &[&str]) -> (i32, Value) {
    let ran = run(&[arguments, &["--json"]].concat());
    let mut report: Value = serde_json::from_str(&ran.output).unwrap();
    report.as_object_mut().unwrap().remove("file");
    (ran.exit_code, report)
}
