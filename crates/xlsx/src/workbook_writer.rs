//! Writes a new workbook from front to back. The cells of a sheet go to the output as they come, so
//! a sheet of any length takes little memory.

mod formats;
mod linked_workbooks;
mod shared_strings;
mod sheet;
mod tables;

use std::fmt;
use std::io::Write;

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_document::Style;

use self::formats::formats_xml;
use self::linked_workbooks::write_linked_workbook;
use self::shared_strings::NewSharedStrings;
pub use self::sheet::NewSheet;
pub use self::sheet::SheetWriter;
use crate::date_system::DateSystem;
use crate::defined_names::DefinedName;
use crate::error::{Result, SheetFault};
use crate::linked_workbooks::LinkedWorkbook;
use crate::package::relationships::Target;
use crate::package::{NewPart, PackageWriter};
use crate::spreadsheet::MAIN_NAMESPACE;
use crate::workbook::Visibility;
use crate::xml::text::push_escaped;
use crate::xml::XML_DECLARATION;

const OFFICE_RELATIONSHIPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SPREADSHEET_TYPES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

/// XML goes to the output once there is this much of it.
const BUFFER_BYTES: usize = 64 * 1024;

/// Excel's own text for formulas that spill. Without this part it reads them as old formulas and
/// shows `=@SEQUENCE(3)`.
const SPILL_METADATA: &str = concat!(
    "<metadata xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" ",
    "xmlns:xda=\"http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray\">",
    "<metadataTypes count=\"1\"><metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" ",
    "copy=\"1\" pasteAll=\"1\" pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" ",
    "clearFormats=\"1\" clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/></metadataTypes>",
    "<futureMetadata name=\"XLDAPR\" count=\"1\"><bk><extLst>",
    "<ext uri=\"{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}\">",
    "<xda:dynamicArrayProperties fDynamic=\"1\" fCollapsed=\"0\"/></ext></extLst></bk></futureMetadata>",
    "<cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata></metadata>",
);

/// A workbook between two sheets.
pub struct WorkbookWriter<W> {
    package: PackageWriter<W>,
    contents: Contents,
}

/// What the sheets so far leave to write at the end.
#[derive(Default)]
struct Contents {
    sheets: Vec<ListedSheet>,
    strings: NewSharedStrings,
    table_count: u32,
    has_spills: bool,
    /// The highest place of a format that a cell uses.
    last_style: u32,
}

struct ListedSheet {
    name: String,
    visibility: Visibility,
}

/// What belongs to the workbook as a whole.
#[derive(Debug, Clone, Copy, Default)]
pub struct WorkbookParts<'a> {
    /// A cell's `style` is a place in this list. The first is for all cells that name none.
    pub cell_formats: &'a [Style],
    pub date_system: DateSystem,
    pub names: &'a [DefinedName],
    /// Formulas refer to them by number: `[1]` is the first.
    pub linked_workbooks: &'a [LinkedWorkbook],
    /// Whether Excel calculates all formulas when it opens the file.
    pub recalculates_on_open: bool,
}

/// A part beside the sheets that the workbook refers to.
struct SidePart {
    name: &'static str,
    relationship: &'static str,
    content_type: &'static str,
}

const FORMATS: SidePart = SidePart {
    name: "xl/styles.xml",
    relationship: "styles",
    content_type: "styles",
};
const SHARED_STRINGS: SidePart = SidePart {
    name: "xl/sharedStrings.xml",
    relationship: "sharedStrings",
    content_type: "sharedStrings",
};
const METADATA: SidePart = SidePart {
    name: "xl/metadata.xml",
    relationship: "sheetMetadata",
    content_type: "sheetMetadata",
};

impl<W: Write> WorkbookWriter<W> {
    pub fn new(output: W) -> Self {
        Self {
            package: PackageWriter::new(output),
            contents: Contents::default(),
        }
    }

    /// Starts the next sheet, in the order of the tabs.
    pub fn start_sheet(mut self, sheet: &NewSheet<'_>) -> Result<SheetWriter<W>> {
        self.contents.sheets.push(ListedSheet {
            name: sheet.name.to_owned(),
            visibility: sheet.visibility,
        });

        let part_name = sheet_part_name(self.contents.sheets.len());
        let part = self
            .package
            .start_part(&part_name, &content_type("worksheet"))?;
        SheetWriter::start(part, self.contents, sheet)
    }

    pub fn finish(self, parts: &WorkbookParts<'_>) -> Result<W> {
        let Self {
            mut package,
            contents,
        } = self;

        // Excel opens no workbook in which a cell names a format that isn't there.
        if usize_from_u32(contents.last_style) >= parts.cell_formats.len().max(1) {
            return Err(SheetFault::Style.into());
        }

        let formats = formats_xml(parts.cell_formats)?;
        package = write_part(package, FORMATS.name, FORMATS.content_type, &formats)?;
        let mut side_parts = vec![FORMATS];
        if !contents.strings.is_empty() {
            let kind = content_type(SHARED_STRINGS.content_type);
            let mut part = package.start_part(SHARED_STRINGS.name, &kind)?;
            contents.strings.write(&mut part)?;
            package = part.finish()?;
            side_parts.push(SHARED_STRINGS);
        }
        if contents.has_spills {
            let xml = format!("{XML_DECLARATION}{SPILL_METADATA}");
            package = write_part(package, METADATA.name, METADATA.content_type, &xml)?;
            side_parts.push(METADATA);
        }

        let mut link_names = Vec::with_capacity(parts.linked_workbooks.len());
        for (index, linked) in parts.linked_workbooks.iter().enumerate() {
            let name = format!("xl/externalLinks/externalLink{}.xml", index + 1);
            let part = package.start_part(&name, &content_type("externalLink"))?;
            package = write_linked_workbook(part, linked)?;
            link_names.push(name);
        }

        let main_part = "xl/workbook.xml";
        package.relate(
            &relationship("officeDocument"),
            Target::Part(main_part.to_owned()),
        )?;
        let mut part = package.start_part(main_part, &content_type("sheet.main"))?;
        for side_part in side_parts {
            let target = Target::Part(side_part.name.to_owned());
            part.relate(&relationship(side_part.relationship), target)?;
        }

        let xml = contents.workbook_xml(&mut part, &link_names, parts)?;
        part.write(xml.as_bytes())?;
        part.finish()?.finish()
    }
}

impl Contents {
    fn workbook_xml<W: Write>(
        &self,
        part: &mut NewPart<W>,
        link_names: &[String],
        parts: &WorkbookParts<'_>,
    ) -> Result<String> {
        let mut xml = root("workbook");
        if parts.date_system == DateSystem::From1904 {
            xml.push_str("<workbookPr date1904=\"1\"/>");
        }

        xml.push_str("<sheets>");
        for (index, sheet) in self.sheets.iter().enumerate() {
            let target = Target::Part(sheet_part_name(index + 1));
            let id = part.relate(&relationship("worksheet"), target)?;
            xml.push_str("<sheet name=\"");
            push_escaped(&mut xml, &sheet.name);
            xml.push_str(&format!("\" sheetId=\"{}\"", index + 1));
            xml.push_str(match sheet.visibility {
                Visibility::Visible => "",
                Visibility::Hidden => " state=\"hidden\"",
                Visibility::VeryHidden => " state=\"veryHidden\"",
            });
            xml.push_str(&format!(" r:id=\"{id}\"/>"));
        }
        xml.push_str("</sheets>");

        if !link_names.is_empty() {
            xml.push_str("<externalReferences>");
            for name in link_names {
                let target = Target::Part(name.clone());
                let id = part.relate(&relationship("externalLink"), target)?;
                xml.push_str(&format!("<externalReference r:id=\"{id}\"/>"));
            }
            xml.push_str("</externalReferences>");
        }

        if !parts.names.is_empty() {
            xml.push_str("<definedNames>");
            for defined in parts.names {
                push_name(&mut xml, defined);
            }
            xml.push_str("</definedNames>");
        }

        if parts.recalculates_on_open {
            xml.push_str("<calcPr fullCalcOnLoad=\"1\"/>");
        }

        xml.push_str("</workbook>");
        Ok(xml)
    }
}

fn push_name(xml: &mut String, defined: &DefinedName) {
    xml.push_str("<definedName name=\"");
    push_escaped(xml, &defined.name);
    xml.push('"');
    if let Some(comment) = &defined.comment {
        xml.push_str(" comment=\"");
        push_escaped(xml, comment);
        xml.push('"');
    }
    if let Some(sheet) = defined.sheet {
        xml.push_str(&format!(" localSheetId=\"{sheet}\""));
    }
    if defined.is_hidden {
        xml.push_str(" hidden=\"1\"");
    }
    xml.push('>');
    push_escaped(xml, &defined.formula);
    xml.push_str("</definedName>");
}

/// `number` counts from 1.
fn sheet_part_name(number: usize) -> String {
    format!("xl/worksheets/sheet{number}.xml")
}

fn relationship(kind: &str) -> String {
    format!("{OFFICE_RELATIONSHIPS}/{kind}")
}

fn content_type(kind: &str) -> String {
    format!("{SPREADSHEET_TYPES}.{kind}+xml")
}

/// The start of a part, with the root element open.
fn root(name: &str) -> String {
    format!(
        "{XML_DECLARATION}<{name} xmlns=\"{MAIN_NAMESPACE}\" xmlns:r=\"{OFFICE_RELATIONSHIPS}\">"
    )
}

fn write_part<W: Write>(
    package: PackageWriter<W>,
    name: &str,
    kind: &str,
    xml: &str,
) -> Result<PackageWriter<W>> {
    let mut part = package.start_part(name, &content_type(kind))?;
    part.write(xml.as_bytes())?;
    part.finish()
}

impl<W> fmt::Debug for WorkbookWriter<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WorkbookWriter")
            .field("sheet_count", &u32_from_usize(self.contents.sheets.len()))
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
