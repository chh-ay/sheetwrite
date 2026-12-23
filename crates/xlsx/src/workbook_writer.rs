//! Writes a new workbook from front to back. The cells of a sheet go to the output as they come, so
//! a sheet of any length takes little memory.

mod check;
mod formats;
mod linked_workbooks;
mod pieces;
mod shared_strings;
mod sheet;
mod tables;
mod written_metadata;

use std::fmt;
use std::io::Write;

use sheetwrite_document::Style;

use self::check::check_workbook;
use self::formats::formats_xml;
use self::linked_workbooks::write_linked_workbook;
use self::pieces::Ids;
pub use self::pieces::NewRelationship;
pub use self::pieces::SheetPieces;
pub use self::pieces::WorkbookPieces;
use self::shared_strings::NewSharedStrings;
pub use self::sheet::NewSheet;
pub use self::sheet::SheetWriter;
use self::written_metadata::WrittenMetadata;
use crate::date_system::DateSystem;
use crate::defined_names::DefinedName;
use crate::error::{Error, Result, SheetFault, XmlFault};
use crate::limits::Limits;
use crate::linked_workbooks::LinkedWorkbook;
use crate::package::relationships::{Relationship, Target};
use crate::package::{NewPart, PackageWriter};
use crate::spreadsheet::MAIN_NAMESPACE;
use crate::tables::Table;
use crate::workbook::Visibility;
use crate::xml::text::push_escaped;
use crate::xml::XML_DECLARATION;
use crate::zip::writer::DeflatedBytes;

const OFFICE_RELATIONSHIPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SPREADSHEET_TYPES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

const MACRO_WORKBOOK_TYPE: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";

/// XML goes to the output once there is this much of it.
const BUFFER_BYTES: usize = 64 * 1024;

/// The formats that a cell's `style` chooses from. The first is for all cells that name none.
#[derive(Debug, Clone)]
pub enum CellFormats {
    Listed(Vec<Style>),
    /// The whole part `xl/styles.xml`, made elsewhere. It isn't checked against the cells.
    Part(String),
}

impl Default for CellFormats {
    fn default() -> Self {
        Self::Listed(Vec::new())
    }
}

/// A workbook to write, all of it but the cells.
#[derive(Debug, Clone, Default)]
pub struct NewWorkbook {
    /// In the order of the tabs.
    pub sheets: Vec<NewSheet>,
    pub cell_formats: CellFormats,
    pub date_system: DateSystem,
    pub names: Vec<DefinedName>,
    /// Their columns need the same names as the cells of the header. What a totals row shows is
    /// taken from its cells.
    pub tables: Vec<Table>,
    /// Formulas refer to them by number: `[1]` is the first. A link to a running program, `None`,
    /// can't be written.
    pub linked_workbooks: Vec<Option<LinkedWorkbook>>,
    /// Whether Excel calculates all formulas when it opens the file.
    pub recalculates_on_open: bool,
    /// Whether one of its parts has macros. Excel opens such a file only as what it is.
    pub has_macros: bool,
    pub pieces: WorkbookPieces,
    /// How large the file may be once it is unpacked.
    pub limits: Limits,
}

impl NewWorkbook {
    /// Starts the file. A workbook that this crate or Excel couldn't open is refused before
    /// anything goes to `output`.
    pub fn write_to<W: Write>(self, output: W) -> Result<WorkbookWriter<W>> {
        check_workbook(&self)?;

        Ok(WorkbookWriter {
            package: PackageWriter::with_limits(output, self.limits),
            workbook: self,
            contents: Contents::default(),
        })
    }
}

/// A part that another writer made, such as a chart.
#[derive(Debug, Clone, Default)]
pub struct ExtraPart {
    /// Such as `xl/charts/chart1.xml`.
    pub name: String,
    pub content_type: String,
    /// Their names are marks in the part's text.
    pub relationships: Vec<NewRelationship>,
    /// Those whose ids the part has already, as one kept from another file does.
    pub kept_relationships: Vec<Relationship>,
}

/// A workbook between two sheets.
pub struct WorkbookWriter<W> {
    package: PackageWriter<W>,
    workbook: NewWorkbook,
    contents: Contents,
}

/// What the sheets so far leave to write at the end.
#[derive(Default)]
struct Contents {
    sheet_count: usize,
    strings: NewSharedStrings,
    table_count: u32,
    metadata: WrittenMetadata,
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
impl<W: Write> WorkbookWriter<W> {
    /// Starts the next sheet of the workbook. Fails after the last one.
    pub fn start_sheet(mut self) -> Result<SheetWriter<W>> {
        let index = self.contents.sheet_count;
        if index >= self.workbook.sheets.len() {
            return Err(SheetFault::Listing.into());
        }

        self.contents.sheet_count += 1;
        let part_name = sheet_part_name(self.contents.sheet_count);
        let part = self
            .package
            .start_part(&part_name, &content_type("worksheet"))?;
        SheetWriter::start(part, self.workbook, self.contents, index)
    }

    /// Replaces the elements beside the sheets, which are written last. What a workbook refers to is
    /// sometimes known only once its cells are written.
    pub fn set_pieces(&mut self, pieces: WorkbookPieces) {
        self.workbook.pieces = pieces;
    }

    /// Replaces the formats, which are written last. The cells written so far must fit them.
    pub fn set_formats_part(&mut self, xml: String) {
        self.workbook.cell_formats = CellFormats::Part(xml);
    }

    /// Writes a part that isn't this crate's own. Everything that refers to it may come later.
    pub fn add_part(mut self, part: ExtraPart, bytes: &[u8]) -> Result<Self> {
        let mut new_part = self.package.start_part(&part.name, &part.content_type)?;
        for kept in part.kept_relationships {
            new_part.relate_with_id(kept)?;
        }

        let ids = relate_all(&mut new_part, part.relationships)?;
        if ids.is_empty() {
            new_part.write(bytes)?;
        } else {
            let xml = std::str::from_utf8(bytes).map_err(|_fault| XmlFault::Encoding)?;
            new_part.write(ids.put_into(xml)?.as_bytes())?;
        }

        self.package = new_part.finish()?;
        Ok(self)
    }

    /// Writes a part as another file had it, compressed. It has its relationships' ids already.
    pub fn copy_part(
        mut self,
        name: &str,
        content_type: &str,
        relationships: Vec<Relationship>,
        bytes: DeflatedBytes<'_>,
    ) -> Result<Self> {
        let mut new_part = self.package.start_part(name, content_type)?;
        for kept in relationships {
            new_part.relate_with_id(kept)?;
        }

        new_part.write_deflated(bytes)?;
        self.package = new_part.finish()?;
        Ok(self)
    }

    /// Fails while a sheet or a part that something refers to is missing.
    pub fn finish(self) -> Result<W> {
        let Self {
            mut package,
            mut workbook,
            contents,
        } = self;
        if let Some(missing) = workbook.sheets.get(contents.sheet_count) {
            let subject = format!("the sheet {} wasn't written", missing.name);
            return Err(Error::from(SheetFault::Listing).about(subject));
        }

        let formats = match std::mem::take(&mut workbook.cell_formats) {
            CellFormats::Listed(formats) => formats_xml(&formats),
            CellFormats::Part(xml) => xml,
        };
        package = write_part(package, FORMATS.name, FORMATS.content_type, &formats)?;
        let mut side_parts = vec![FORMATS];
        if !contents.strings.is_empty() {
            let kind = content_type(SHARED_STRINGS.content_type);
            let mut part = package.start_part(SHARED_STRINGS.name, &kind)?;
            contents.strings.write(&mut part)?;
            package = part.finish()?;
            side_parts.push(SHARED_STRINGS);
        }
        let metadata_parts = contents.metadata.parts();
        for metadata in &metadata_parts {
            let mut part = package.start_part(metadata.name, metadata.content_type)?;
            part.write(metadata.xml.as_bytes())?;
            package = part.finish()?;
        }

        let mut link_names = Vec::with_capacity(workbook.linked_workbooks.len());
        for (index, linked) in workbook.linked_workbooks.iter().flatten().enumerate() {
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
        for relationship in std::mem::take(&mut workbook.pieces.of_package) {
            package.relate(&relationship.kind, relationship.target)?;
        }

        let main_type = if workbook.has_macros {
            MACRO_WORKBOOK_TYPE.to_owned()
        } else {
            content_type("sheet.main")
        };
        let mut part = package.start_part(main_part, &main_type)?;
        for side_part in side_parts {
            let target = Target::Part(side_part.name.to_owned());
            part.relate(&relationship(side_part.relationship), target)?;
        }
        for metadata in metadata_parts {
            let target = Target::Part(metadata.name.to_owned());
            part.relate(&metadata.relationship, target)?;
        }

        let ids = relate_all(
            &mut part,
            std::mem::take(&mut workbook.pieces.relationships),
        )?;
        let marked = workbook_xml(&mut part, &link_names, &workbook)?;
        part.write(ids.put_into(&marked)?.as_bytes())?;
        part.finish()?.finish()
    }
}

fn workbook_xml<W: Write>(
    part: &mut NewPart<W>,
    link_names: &[String],
    workbook: &NewWorkbook,
) -> Result<String> {
    let pieces = &workbook.pieces;
    let mut xml = root("workbook");
    if workbook.date_system == DateSystem::From1904 {
        xml.push_str("<workbookPr date1904=\"1\"/>");
    }

    xml.push_str(&pieces.views);
    xml.push_str("<sheets>");
    for (index, sheet) in workbook.sheets.iter().enumerate() {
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

    if !link_names.is_empty() || !pieces.external_references.is_empty() {
        xml.push_str("<externalReferences>");
        xml.push_str(&pieces.external_references);
        for name in link_names {
            let target = Target::Part(name.clone());
            let id = part.relate(&relationship("externalLink"), target)?;
            xml.push_str(&format!("<externalReference r:id=\"{id}\"/>"));
        }
        xml.push_str("</externalReferences>");
    }

    if !workbook.names.is_empty() || !pieces.names.is_empty() {
        xml.push_str("<definedNames>");
        for defined in &workbook.names {
            push_name(&mut xml, defined);
        }
        xml.push_str(&pieces.names);
        xml.push_str("</definedNames>");
    }

    if workbook.recalculates_on_open || !pieces.calculation.is_empty() {
        let on_open = if workbook.recalculates_on_open {
            " fullCalcOnLoad=\"1\""
        } else {
            ""
        };
        xml.push_str(&format!("<calcPr{on_open}{}/>", pieces.calculation));
    }
    xml.push_str(&pieces.after_calculation);

    xml.push_str("</workbook>");
    Ok(xml)
}

/// Adds the relationships to the part and gives their ids by name.
fn relate_all<W: Write>(part: &mut NewPart<W>, listed: Vec<NewRelationship>) -> Result<Ids> {
    let mut ids = Ids::default();
    for NewRelationship { name, kind, target } in listed {
        let id = part.relate(&kind, target)?;
        ids.insert(&name, id)?;
    }

    Ok(ids)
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
            .field("sheet_count", &self.contents.sheet_count)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
