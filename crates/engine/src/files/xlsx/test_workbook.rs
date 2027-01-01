//! Small workbooks for the tests, from the parts of the XML that matter to them.

use sheetwrite_xlsx::{PackageWriter, Target};

pub(super) const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

#[derive(Default)]
pub(super) struct Extras<'a> {
    pub(super) cell_formats: &'a str,
    /// What every sheet has before its cells.
    pub(super) before_cells: &'a str,
    /// What every sheet has after its cells.
    pub(super) after_cells: &'a str,
    pub(super) names: &'a str,
    /// The attributes of `workbookPr`.
    pub(super) settings: &'a str,
    /// A table of the first sheet.
    pub(super) table: Option<&'a str>,
    /// Every sheet names that table as its own, as only a damaged file does.
    pub(super) shares_table: bool,
    /// The content of a link to `Budget 2024.xlsx`.
    pub(super) link: &'a str,
    /// The content of a second link, to a file with the same name in another folder.
    pub(super) second_link: &'a str,
}

/// A workbook of sheets named `Sheet1`, `Sheet2` and so on, from the rows of each.
pub(super) fn write_workbook(sheets: &[&str]) -> Vec<u8> {
    write_workbook_with(sheets, &Extras::default())
}

pub(super) fn write_workbook_with(sheets: &[&str], extras: &Extras<'_>) -> Vec<u8> {
    let mut package = PackageWriter::new(Vec::new());
    let (kind, target) = part("officeDocument", "workbook");
    package.relate(&format!("{OFFICE}/{kind}"), target).unwrap();

    // The writer numbers the relationships of a part in their order, from `rId1`.
    let mut parts = vec![
        part("styles", "styles"),
        part("externalLink", "link"),
        part("externalLink", "second"),
    ];
    parts.extend((1..=sheets.len()).map(|index| part("worksheet", &format!("sheet{index}"))));
    let list: String = (1..=sheets.len())
        .map(|index| {
            let id = index + 3;
            format!("<sheet name=\"Sheet{index}\" sheetId=\"{index}\" r:id=\"rId{id}\"/>")
        })
        .collect();
    let workbook = format!(
        "<workbookPr {}/><sheets>{list}</sheets><externalReferences><externalReference r:id=\"rId2\"/>{}\
         </externalReferences><definedNames>{}</definedNames>",
        extras.settings,
        if extras.second_link.is_empty() {
            ""
        } else {
            "<externalReference r:id=\"rId3\"/>"
        },
        extras.names
    );
    package = add_part(package, "workbook", parts, &element("workbook", &workbook));

    for (index, rows) in (1..).zip(sheets) {
        let table = extras.table.filter(|_| index == 1 || extras.shares_table);
        let parts = table.map(|_| part("table", "table"));
        let list = table.map_or("", |_| {
            "<tableParts><tablePart r:id=\"rId1\"/></tableParts>"
        });
        let (before, after) = (extras.before_cells, extras.after_cells);
        let sheet = format!("{before}<sheetData>{rows}</sheetData>{after}{list}");
        let xml = element("worksheet", &sheet);
        package = add_part(package, &format!("sheet{index}"), parts, &xml);
    }

    if let Some(table) = extras.table {
        package = add_part(package, "table", None, table);
    }

    let styles = element("styleSheet", extras.cell_formats);
    package = add_part(package, "styles", None, &styles);

    for (name, folder, content) in [
        ("link", "Files", extras.link),
        ("second", "Old", extras.second_link),
    ] {
        let address = Target::External(format!("file:///C:\\{folder}\\Budget%202024.xlsx"));
        let link = format!("<externalBook r:id=\"rId1\">{content}</externalBook>");
        let link_parts = [("externalLinkPath", address)];
        package = add_part(package, name, link_parts, &element("externalLink", &link));
    }

    package.finish().unwrap()
}

fn part(kind: &'static str, name: &str) -> (&'static str, Target) {
    (kind, Target::Part(format!("xl/{name}.xml")))
}

fn element(name: &str, content: &str) -> String {
    format!("<{name} xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\">{content}</{name}>")
}

fn add_part(
    package: PackageWriter<Vec<u8>>,
    name: &str,
    relationships: impl IntoIterator<Item = (&'static str, Target)>,
    xml: &str,
) -> PackageWriter<Vec<u8>> {
    let mut part = package.start_part(&format!("xl/{name}.xml"), "").unwrap();
    for (kind, target) in relationships {
        part.relate(&format!("{OFFICE}/{kind}"), target).unwrap();
    }

    part.write(xml.as_bytes()).unwrap();
    part.finish().unwrap()
}
