//! Writes a new workbook from front to back. The cells of a sheet go to the output as they come, so
//! a sheet of any length takes little memory.

mod check;
mod linked_workbooks;
mod pieces;
mod shared_strings;
mod sheet;
mod written_metadata;

use std::fmt;
use std::io::Write;

use sheetwrite_document::{CalculationSettings, WorkbookSettings};

use self::check::check_workbook;
use self::linked_workbooks::write_linked_workbook;
use self::pieces::Ids;
pub use self::pieces::{NewRelationship, SheetPieces, WorkbookPieces};
use self::shared_strings::write_shared_strings;
pub use self::sheet::{NewSheet, SheetWriter};
use self::written_metadata::WrittenMetadata;
use crate::data_model::model_writer::BuiltModel;
use crate::date_system::DateSystem;
use crate::defined_names::DefinedName;
use crate::distinct_texts::DistinctTexts;
use crate::error::{Error, Result, SheetFault, XmlFault};
use crate::formats::NewFormats;
use crate::limits::Limits;
use crate::linked_workbooks::LinkedWorkbook;
use crate::package::relationships::{Relationship, Target};
use crate::package::{NewPart, PackageWriter};
use crate::sheet_settings::{page_names, write_workbook_protection};
use crate::spreadsheet::{spreadsheet_part, OFFICE_RELATIONSHIPS};
use crate::subjects::{FORMATS, LINKED_WORKBOOKS, SHARED_STRINGS, WORKSHEETS};
use crate::tables::FileTable;
use crate::workbook::Visibility;
use crate::xml::writer::Element;
use crate::zip::writer::DeflatedBytes;

const SPREADSHEET_TYPES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

const MACRO_WORKBOOK_TYPE: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";

const BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Default)]
pub struct NewWorkbook {
    pub sheets: Vec<NewSheet>,
    pub settings: WorkbookSettings,
    /// A cell's `style` is a place in them.
    pub formats: NewFormats,
    pub date_system: DateSystem,
    pub names: Vec<DefinedName>,
    /// Their columns need the same names as the cells of the header. What a totals row shows is
    /// taken from its cells. One with a filter, an order or a style is refused, because these
    /// can't be written yet.
    pub tables: Vec<FileTable>,
    /// Formulas refer to them by number: `[1]` is the first. A link to a running program, `None`,
    /// can't be written.
    pub linked_workbooks: Vec<Option<LinkedWorkbook>>,
    pub recalculates_on_open: bool,
    /// Whether one of its parts has macros. Excel opens such a file only as what it is.
    pub has_macros: bool,
    pub pieces: WorkbookPieces,
    pub limits: Limits,
}

impl NewWorkbook {
    /// Starts the file. A workbook that this crate or Excel couldn't open is refused before
    /// anything goes to `output`.
    pub fn write_to<W: Write>(mut self, output: W) -> Result<WorkbookWriter<W>> {
        for (place, sheet) in self.sheets.iter().enumerate() {
            let own = page_names(&sheet.settings.page_setup, &sheet.name, place);
            self.names.extend(own);
        }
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

pub struct WorkbookWriter<W> {
    package: PackageWriter<W>,
    workbook: NewWorkbook,
    contents: Contents,
}

/// What the sheets so far leave to write at the end.
#[derive(Default)]
struct Contents {
    sheet_count: usize,
    strings: DistinctTexts,
    table_count: u32,
    metadata: WrittenMetadata,
}

const FORMATS_NAME: &str = "xl/styles.xml";
const SHARED_STRINGS_NAME: &str = "xl/sharedStrings.xml";

impl<W: Write> WorkbookWriter<W> {
    pub fn start_sheet(mut self) -> Result<SheetWriter<W>> {
        let index = self.contents.sheet_count;
        if index >= self.workbook.sheets.len() {
            return Err(SheetFault::Listing.into());
        }

        self.contents.sheet_count += 1;
        let part_name = sheet_part_name(self.contents.sheet_count);
        let part = self
            .package
            .start_part(&part_name, &content_type(WORKSHEETS.word))?;
        SheetWriter::start(part, self.workbook, self.contents, index)
    }

    /// Replaces the elements beside the sheets, which are written last. What a workbook refers to is
    /// sometimes known only once its cells are written.
    pub fn set_pieces(&mut self, pieces: WorkbookPieces) {
        self.workbook.pieces = pieces;
    }

    pub const fn formats(&mut self) -> &mut NewFormats {
        &mut self.workbook.formats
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
            #[expect(clippy::map_err_ignore, reason = "the fault says the same")]
            let xml = std::str::from_utf8(bytes).map_err(|_| XmlFault::Encoding)?;
            new_part.write(ids.put_into(xml)?.as_bytes())?;
        }

        self.package = new_part.finish()?;
        Ok(self)
    }

    /// Writes Excel's data model. The workbook's pieces have to name its tables and connections.
    pub fn add_data_model(
        mut self,
        name: &str,
        content_type: &str,
        model: &BuiltModel,
    ) -> Result<Self> {
        let mut new_part = self.package.start_part(name, content_type)?;
        model.write_to(|bytes| new_part.write(bytes))?;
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

        // Without `..`, so that nothing new in a workbook is forgotten here.
        let NewWorkbook {
            formats,
            linked_workbooks,
            has_macros,
            pieces,
            // Written by `workbook_xml`.
            sheets: _,
            settings: _,
            date_system: _,
            names: _,
            recalculates_on_open: _,
            // Written with their sheets.
            tables: _,
            // The package keeps to them.
            limits: _,
        } = &mut workbook;

        let formats_xml = formats.xml();
        package = write_part(package, FORMATS_NAME, FORMATS.word, &formats_xml)?;
        let mut side_parts = vec![(FORMATS_NAME, FORMATS.word)];
        if !contents.strings.is_empty() {
            let kind = content_type(SHARED_STRINGS.word);
            let mut part = package.start_part(SHARED_STRINGS_NAME, &kind)?;
            write_shared_strings(&mut part, &contents.strings)?;
            package = part.finish()?;
            side_parts.push((SHARED_STRINGS_NAME, SHARED_STRINGS.word));
        }
        let metadata_parts = contents.metadata.parts();
        for metadata in &metadata_parts {
            let mut part = package.start_part(metadata.name, metadata.content_type)?;
            part.write(metadata.xml.as_bytes())?;
            package = part.finish()?;
        }

        let mut link_names = Vec::with_capacity(linked_workbooks.len());
        for (index, linked) in linked_workbooks.iter().flatten().enumerate() {
            let name = LINKED_WORKBOOKS.part_name(index + 1);
            let part = package.start_part(&name, &content_type(LINKED_WORKBOOKS.word))?;
            package = write_linked_workbook(part, linked)?;
            link_names.push(name);
        }

        let main_part = "xl/workbook.xml";
        package.relate(
            &relationship("officeDocument"),
            Target::Part(main_part.to_owned()),
        )?;
        for relationship in std::mem::take(&mut pieces.of_package) {
            package.relate(&relationship.kind, relationship.target)?;
        }

        let main_type = if *has_macros {
            MACRO_WORKBOOK_TYPE.to_owned()
        } else {
            content_type("sheet.main")
        };
        let mut part = package.start_part(main_part, &main_type)?;
        for (name, kind) in side_parts {
            let target = Target::Part(name.to_owned());
            part.relate(&relationship(kind), target)?;
        }
        for metadata in metadata_parts {
            let target = Target::Part(metadata.name.to_owned());
            part.relate(&metadata.relationship, target)?;
        }

        let ids = relate_all(&mut part, std::mem::take(&mut pieces.relationships))?;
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
    let mut xml = String::new();
    let mut root = spreadsheet_part(&mut xml, "workbook").content();
    if workbook.date_system == DateSystem::From1904 {
        root.child("workbookPr").attribute("date1904", true);
    }
    let WorkbookSettings {
        protection,
        calculation,
    } = &workbook.settings;
    if let Some(own) = protection {
        write_workbook_protection(&mut root, own);
    }
    root.piece(&pieces.views);

    let mut sheets = root.child("sheets").content();
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        let target = Target::Part(sheet_part_name(index + 1));
        let id = part.relate(&relationship(WORKSHEETS.word), target)?;
        let state = match sheet.visibility {
            Visibility::Visible => None,
            Visibility::Hidden => Some("hidden"),
            Visibility::VeryHidden => Some("veryHidden"),
        };
        sheets
            .child("sheet")
            .attribute("name", sheet.name.as_str())
            .attribute("sheetId", index + 1)
            .optional_attribute("state", state)
            .attribute("r:id", id.as_str());
    }
    sheets.end();

    if !link_names.is_empty() || !pieces.external_references.is_empty() {
        let mut references = root.child("externalReferences").content();
        references.piece(&pieces.external_references);
        for name in link_names {
            let target = Target::Part(name.clone());
            let id = part.relate(&relationship(LINKED_WORKBOOKS.word), target)?;
            references
                .child("externalReference")
                .attribute("r:id", id.as_str());
        }
    }

    if !workbook.names.is_empty() || !pieces.names.is_empty() {
        let mut names = root.child("definedNames").content();
        for defined in &workbook.names {
            write_name(&mut names, defined);
        }
        names.piece(&pieces.names);
    }

    // What a new workbook has in Excel is left out, as Excel does.
    let own = Some(calculation).filter(|own| **own != CalculationSettings::default());
    if workbook.recalculates_on_open || own.is_some() || !pieces.calculation.is_empty() {
        let on_open = workbook.recalculates_on_open.then_some(true);
        root.child("calcPr")
            .optional_attribute("fullCalcOnLoad", on_open)
            .optional_attribute("iterate", own.map(|its| its.iterates))
            .optional_attribute("iterateCount", own.map(|its| its.iterations_max.get()))
            .optional_attribute("iterateDelta", own.map(|its| its.change_max.get()))
            .attribute_piece(&pieces.calculation);
    }
    root.piece(&pieces.after_calculation);

    root.end();
    Ok(xml)
}

fn relate_all<W: Write>(part: &mut NewPart<W>, listed: Vec<NewRelationship>) -> Result<Ids> {
    let mut ids = Ids::default();
    for NewRelationship { name, kind, target } in listed {
        let id = part.relate(&kind, target)?;
        ids.insert(&name, id)?;
    }

    Ok(ids)
}

fn write_name(names: &mut Element<'_>, defined: &DefinedName) {
    names
        .child("definedName")
        .attribute("name", defined.name.as_str())
        .optional_attribute("comment", defined.comment.as_deref())
        .optional_attribute("localSheetId", defined.sheet)
        .optional_attribute("hidden", defined.is_hidden.then_some(true))
        .text(defined.formula.as_str());
}

/// `number` counts from 1.
fn sheet_part_name(number: usize) -> String {
    format!("{}sheet{number}.xml", WORKSHEETS.parts[0])
}

fn relationship(kind: &str) -> String {
    format!("{OFFICE_RELATIONSHIPS}/{kind}")
}

fn content_type(kind: &str) -> String {
    format!("{SPREADSHEET_TYPES}.{kind}+xml")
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
pub(crate) mod tests;
