//! Writes a workbook package front to back: each sheet is deflated while its
//! cells arrive, and the small parts that describe the package (the workbook
//! part, the relationships and the content types) come last, once every part
//! is known.

use super::external::{push_link, ExternalBook};
use super::{
    CopiedPart, DefinedName, PartReference, SheetEntry, SheetInfo, Visibility, Workbook,
    WorkbookFields, WorkbookProperties,
};
use crate::convert::u32_from_usize;
use crate::error::{Limit, Result};
use crate::io::{Input, Output};
use crate::number::{number_text, NumberText};
use crate::opc::{push_content_types, push_relationships, relationships_part};
use crate::record::Namespaces;
use crate::schema::{
    SHARED_STRINGS_CONTENT, SHARED_STRINGS_PART, STYLES_CONTENT, THEME_CONTENT, WORKBOOK_CONTENT,
    WORKBOOK_PART, WORKSHEET_CONTENT, XML_DECLARATION,
};
use crate::sheet::writer::SheetWriter;
use crate::strings::SharedStrings;
use crate::styles::StylesPart;
use crate::xml::markup::Markup;
use crate::zip::writer::ZipWriter;

/// Bytes of a copied part handed to the deflater at a time.
const COPY_BYTES: usize = 64 * 1024;

/// How a workbook is written.
#[derive(Debug, Clone, Copy)]
pub struct WriteOptions {
    /// The deflate level, 0 to 10.
    pub compression_level: u8,
    /// How numbers that are not whole are spelled.
    pub number_text: NumberText,
}

impl WriteOptions {
    /// Level 3, the size Excel writes: Excel saves a million-cell sheet
    /// 14.6 % of its XML, as zlib's level 2 does, and that level would save
    /// this writer's XML at 18.4 %; level 3 gives 16.9 %, level 2 19.8 %.
    /// On a Linux benchmark machine, level 3 writes that workbook in 1.20 s
    /// in Node, level 4 in 1.24 s for a file 6 % smaller, level 6 in 2.30 s.
    pub const DEFAULT: Self = Self {
        compression_level: 3,
        number_text,
    };
}

/// A part written beside the sheets, which the workbook part relates to.
#[derive(Clone, Copy)]
struct Related {
    /// The relationship type's last segment, such as `styles`.
    kind: &'static str,
    /// The part, relative to the workbook part's folder.
    target: &'static str,
    part: &'static str,
    content_type: &'static str,
}

const SHARED_STRINGS: Related = Related {
    kind: "sharedStrings",
    target: "sharedStrings.xml",
    part: SHARED_STRINGS_PART,
    content_type: SHARED_STRINGS_CONTENT,
};
const STYLES: Related = Related {
    kind: "styles",
    target: "styles.xml",
    part: "xl/styles.xml",
    content_type: STYLES_CONTENT,
};
const THEME: Related = Related {
    kind: "theme",
    target: "theme/theme1.xml",
    part: "xl/theme/theme1.xml",
    content_type: THEME_CONTENT,
};
const METADATA: Related = Related {
    kind: "sheetMetadata",
    target: "metadata.xml",
    part: "xl/metadata.xml",
    content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml",
};

/// The cell metadata part as Excel writes it for dynamic arrays: one block,
/// whose `fDynamic` makes a formula cell with `cm="1"` spill. Without it,
/// Excel reads the formula as a legacy one and shows `=@SEQUENCE(3)`.
const DYNAMIC_ARRAY_METADATA: &str = concat!(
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

/// The `cm` of a formula cell that is a dynamic array, with
/// [`WorkbookWriter::dynamic_array_metadata`] written.
pub const DYNAMIC_ARRAY_CELL_METADATA: u32 = 1;

const EXTERNAL_LINK_CONTENT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml";

/// A workbook package being written to an [`Output`].
pub struct WorkbookWriter<O> {
    zip: ZipWriter<O>,
    workbook: Workbook,
    related: Vec<Related>,
    /// The links written so far; formulas number them from 1.
    external_links: usize,
    number_text: NumberText,
}

impl<O> std::fmt::Debug for WorkbookWriter<O> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorkbookWriter")
            .field("workbook", &self.workbook)
            .finish_non_exhaustive()
    }
}

impl<O: Output> WorkbookWriter<O> {
    /// Starts a package on `output`.
    pub fn new(output: O, options: &WriteOptions) -> Self {
        Self {
            zip: ZipWriter::new(output, options.compression_level),
            workbook: Workbook::default(),
            related: Vec::new(),
            external_links: 0,
            number_text: options.number_text,
        }
    }

    /// Starts the next sheet, in tab order; finish its writer before the next call.
    pub fn sheet(&mut self, info: SheetInfo) -> Result<SheetWriter<'_, O>> {
        self.workbook.sheets.push(info);
        let part = sheet_part(self.workbook.sheets.len());
        self.zip.begin(&part)?;
        Ok(SheetWriter::new(&mut self.zip, self.number_text))
    }

    /// Writes the table that the cells' shared string indexes point into.
    pub fn shared_strings(&mut self, strings: &SharedStrings) -> Result<()> {
        self.zip.begin(SHARED_STRINGS.part)?;
        strings.write(&mut self.zip)?;
        self.zip.end()?;
        self.related.push(SHARED_STRINGS);
        Ok(())
    }

    /// Writes the styles that cells, rows and columns name by place.
    pub fn styles(&mut self, styles: &StylesPart) -> Result<()> {
        let mut xml = styles.write(self.number_text)?;
        self.write_part(STYLES.part, &mut xml)?;
        self.related.push(STYLES);
        Ok(())
    }

    /// Copies a part from `input` as it is.
    pub fn copy_part<I: Input>(&mut self, part: CopiedPart, input: &mut I) -> Result<()> {
        let related = match part {
            CopiedPart::Styles => STYLES,
            CopiedPart::Theme => THEME,
        };
        self.zip.begin(related.part)?;
        let mut bytes = vec![0; COPY_BYTES];
        loop {
            let count = input.read(&mut bytes)?;
            if count == 0 {
                break;
            }
            self.zip.write(&bytes[..count])?;
        }
        self.zip.end()?;
        self.related.push(related);
        Ok(())
    }

    /// Writes the cell metadata that marks a formula cell with `cm` of
    /// [`DYNAMIC_ARRAY_CELL_METADATA`] as a dynamic array.
    pub fn dynamic_array_metadata(&mut self) -> Result<()> {
        let mut xml = XML_DECLARATION.as_bytes().to_vec();
        xml.extend_from_slice(DYNAMIC_ARRAY_METADATA.as_bytes());
        self.write_part(METADATA.part, &mut xml)?;
        self.related.push(METADATA);
        Ok(())
    }

    /// Writes the next linked workbook: formulas name the first one written
    /// `[1]`, the second `[2]`, and so on.
    pub fn external_link(&mut self, book: &ExternalBook) -> Result<()> {
        self.external_links += 1;
        let part = link_part(self.external_links);
        let (mut xml, mut relationships) = (Vec::new(), Vec::new());
        push_link(&mut xml, &mut relationships, book, self.number_text)?;
        self.write_part(&part, &mut xml)?;
        self.write_part(&relationships_part(&part), &mut relationships)
    }

    /// Adds a defined name to the workbook part.
    pub fn defined_name(&mut self, name: DefinedName) {
        self.workbook.defined_names.push(name);
    }

    /// Sets the properties of the workbook as a whole, and the prefixes its part declares.
    pub fn properties(&mut self, namespaces: Namespaces, properties: Option<WorkbookProperties>) {
        self.workbook.namespaces = namespaces;
        self.workbook.properties = properties;
    }

    /// Writes the workbook part, the relationships, the content types and
    /// the archive's directory, and returns the output.
    pub fn finish(mut self) -> Result<O> {
        let sheet_count = self.workbook.sheets.len();
        if sheet_count == 0 {
            return Err(Limit::Sheets.into());
        }
        let workbook = std::mem::take(&mut self.workbook);
        let mut xml = workbook_xml(workbook, self.external_links, self.number_text)?;
        self.write_part(WORKBOOK_PART, &mut xml)?;

        // The links' relationships follow the sheets', as `workbook_xml` numbers them.
        let sheet_targets: Vec<String> = (1..=sheet_count)
            .map(|number| format!("worksheets/sheet{number}.xml"))
            .collect();
        let link_targets: Vec<String> = (1..=self.external_links)
            .map(|number| format!("externalLinks/externalLink{number}.xml"))
            .collect();
        let mut relationships: Vec<(&str, &str)> = sheet_targets
            .iter()
            .map(|target| ("worksheet", target.as_str()))
            .collect();
        relationships.extend(
            link_targets
                .iter()
                .map(|target| ("externalLink", target.as_str())),
        );
        let related_parts = self.related.iter();
        relationships.extend(related_parts.map(|related| (related.kind, related.target)));
        push_relationships(&mut xml, &relationships);
        self.write_part(&relationships_part(WORKBOOK_PART), &mut xml)?;

        push_relationships(&mut xml, &[("officeDocument", WORKBOOK_PART)]);
        self.write_part(&relationships_part(""), &mut xml)?;

        let mut parts = vec![(WORKBOOK_PART.to_owned(), WORKBOOK_CONTENT)];
        parts.extend((1..=sheet_count).map(|number| (sheet_part(number), WORKSHEET_CONTENT)));
        parts.extend(
            (1..=self.external_links).map(|number| (link_part(number), EXTERNAL_LINK_CONTENT)),
        );
        let related_parts = self.related.iter();
        parts.extend(related_parts.map(|related| (related.part.to_owned(), related.content_type)));
        push_content_types(&mut xml, &parts);
        self.write_part("[Content_Types].xml", &mut xml)?;
        self.zip.finish()
    }

    /// Writes `xml` as the entry `name` and empties it for the next part.
    fn write_part(&mut self, name: &str, xml: &mut Vec<u8>) -> Result<()> {
        self.zip.begin(name)?;
        self.zip.write(xml)?;
        xml.clear();
        self.zip.end()
    }
}

/// The part of the sheet that is `number`th in tab order, counted from 1.
fn sheet_part(number: usize) -> String {
    format!("xl/worksheets/sheet{number}.xml")
}

/// The part of the `number`th link, counted from 1.
fn link_part(number: usize) -> String {
    format!("xl/externalLinks/externalLink{number}.xml")
}

/// The workbook part; its `links` links take the relationships after the sheets'.
fn workbook_xml(workbook: Workbook, links: usize, number_text: NumberText) -> Result<Vec<u8>> {
    let sheet_count = u32_from_usize(workbook.sheets.len());
    let sheets = (1_u32..).zip(workbook.sheets).map(|(number, sheet)| {
        let state = match sheet.visibility {
            Visibility::Visible => None,
            Visibility::Hidden => Some("hidden".to_owned()),
            Visibility::VeryHidden => Some("veryHidden".to_owned()),
        };
        SheetEntry {
            name: Some(sheet.name),
            sheet_id: Some(number),
            state,
            relationship: Some(format!("rId{number}")),
        }
    });
    let references = (sheet_count + 1..).take(links).map(|number| PartReference {
        relationship: Some(format!("rId{number}")),
    });
    let fields = WorkbookFields {
        properties: workbook.properties,
        sheets: sheets.collect(),
        external_references: references.collect(),
        defined_names: workbook.defined_names,
    };
    let mut markup = Markup::new(XML_DECLARATION, number_text);
    workbook.namespaces.push_root("workbook", &mut markup)?;
    fields.push_fields(&mut markup)?;
    markup.end("workbook");
    Ok(markup.finish())
}
