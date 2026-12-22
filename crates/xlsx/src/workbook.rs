use std::io::{Read, Seek};

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::Style;

use crate::date_system::DateSystem;
use crate::error::{PackageFault, Result, SheetFault};
use crate::input::Input;
use crate::limits::Limits;
use crate::package::relationships::{Relationship, Target};
use crate::package::PackageReader;
use crate::problem::Problem;
use crate::shared_strings::SharedStrings;
use crate::sheet::{Shared, SheetReader};
use crate::skipped::{Skipped, SkippedList};
use crate::spreadsheet::check_root;
use crate::styles::{Palette, Styles};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::zip::reader::PartReader;

/// The second is that of files saved as "Strict Open XML".
const RELATIONSHIPS: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/",
    "http://purl.oclc.org/ooxml/officeDocument/relationships/",
];

pub type PartSheetReader<'a, F> = SheetReader<'a, PartReader<'a, F>>;

/// An open workbook. Its sheets are read one at a time, in any order.
#[derive(Debug)]
pub struct WorkbookReader<F> {
    package: PackageReader<F>,
    sheets: Vec<Sheet>,
    date_system: DateSystem,
    strings: SharedStrings,
    styles: Styles,
    skipped: SkippedList,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    pub visibility: Visibility,
    /// `None` for a sheet without cells, such as a chart sheet.
    part: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Visible,
    Hidden,
    /// Hidden from Excel's Unhide dialog too.
    VeryHidden,
}

impl<F: Read + Seek> WorkbookReader<F> {
    pub fn open(file: F, limits: &Limits) -> Result<Self> {
        let mut package = PackageReader::open(file, limits)?;
        let main_part = related_part(&package.relationships("")?, "officeDocument")
            .ok_or(PackageFault::Relationship)?
            .to_owned();
        let relationships = package.relationships(&main_part)?;

        let mut xml = package.xml(&main_part)?;
        let mut listed = Listed::read(&mut xml, &relationships)?;

        let strings_part = related_part(&relationships, "sharedStrings");
        let styles_part = related_part(&relationships, "styles");
        let sheet_parts = listed
            .sheets
            .iter()
            .filter_map(|sheet| sheet.part.as_deref());
        let read_parts: FxHashSet<String> = sheet_parts
            .chain(strings_part)
            .chain(styles_part)
            .chain([main_part.as_str()])
            .map(str::to_ascii_lowercase)
            .collect();
        for name in package.part_names() {
            if !read_parts.contains(&name.to_ascii_lowercase()) {
                listed.skipped.add_part(name);
            }
        }

        let strings = match strings_part {
            Some(part) => SharedStrings::read(package.xml(part)?)?,
            None => SharedStrings::default(),
        };

        let styles = match styles_part {
            Some(part) => {
                let palette = Palette::read(package.xml(part)?)?;
                Styles::read(package.xml(part)?, &palette)?
            }
            None => Styles::default(),
        };

        Ok(Self {
            package,
            sheets: listed.sheets,
            date_system: listed.date_system,
            strings,
            styles,
            skipped: listed.skipped,
        })
    }

    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }

    pub const fn date_system(&self) -> DateSystem {
        self.date_system
    }

    /// What was read of the shared strings and the formats but not kept as the file has it.
    pub fn problems(&self) -> impl Iterator<Item = &Problem> {
        self.strings.problems().iter().chain(self.styles.problems())
    }

    /// How many formats the cells of the workbook choose from.
    pub fn cell_format_count(&self) -> u32 {
        self.styles.cell_format_count()
    }

    /// The format of the cells with style `index`. It is complete: what is unset is off, whatever
    /// the cell's column has.
    pub fn cell_format(&self, index: u32) -> Option<Style> {
        self.styles.cell_format(index)
    }

    /// What conditional formats and table styles change of a cell's format, in the order they refer
    /// to. What is unset stays as the cell has it.
    pub fn format_changes(&self) -> &[Style] {
        self.styles.changes()
    }

    /// What the file holds besides its sheets and nothing reads. Each sheet has its own list.
    pub fn skipped(&self) -> &[Skipped] {
        self.skipped.as_slice()
    }

    /// Reads the cells of the sheet at `index` of [`Self::sheets`]. `None` if it has no cells.
    pub fn sheet(&mut self, index: usize) -> Result<Option<PartSheetReader<'_, F>>> {
        let listed = self.sheets.get(index);
        let Some(part) = listed.and_then(|sheet| sheet.part.as_deref()) else {
            return Ok(None);
        };

        let shared = Shared {
            strings: &self.strings,
            date_system: self.date_system,
            cell_format_count: self.styles.cell_format_count(),
        };

        SheetReader::new(self.package.xml(part)?, shared).map(Some)
    }
}

/// What the list of sheets can still refer to.
struct Unlisted<'a> {
    relationships: FxHashMap<&'a str, &'a Relationship>,
    /// The parts already listed, in lower case.
    listed_parts: FxHashSet<String>,
}

#[derive(Default)]
struct Listed {
    sheets: Vec<Sheet>,
    date_system: DateSystem,
    skipped: SkippedList,
}

impl Listed {
    fn read(xml: &mut XmlReader<impl Input>, relationships: &[Relationship]) -> Result<Self> {
        check_root(xml, b"workbook")?;

        let mut unlisted = Unlisted {
            relationships: relationships
                .iter()
                .map(|relationship| (relationship.id.as_str(), relationship))
                .collect(),
            listed_parts: FxHashSet::default(),
        };
        let mut listed = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"workbookPr" => {
                        listed.date_system = DateSystem::parse(tag);
                        listed.skipped.add_date_system(listed.date_system);
                    }
                    b"sheet" => {
                        let sheet = Sheet::parse(tag, &mut unlisted);
                        listed
                            .sheets
                            .push(sheet.map_err(|error| xml.locate(error))?);
                    }
                    b"sheets" => {}
                    _ => {
                        let rest = listed.skipped.add_workbook_element(tag);
                        listed.skipped.skip(rest, xml)?;
                    }
                },
                Token::Finish => return Ok(listed),
                Token::End | Token::Text(_) => {}
            }
        }
    }
}

impl Sheet {
    fn parse(tag: StartTag<'_>, unlisted: &mut Unlisted<'_>) -> Result<Self> {
        let name = tag.attribute(b"name").ok_or(SheetFault::Listing)?;
        // The prefix of `r:id` is the file's choice.
        let id = tag
            .attributes()
            .find(|attribute| attribute.name.ends_with(b":id"))
            .ok_or(SheetFault::Listing)?
            .value
            .decode();
        let relationship = unlisted
            .relationships
            .remove(&*id)
            .ok_or(PackageFault::Relationship)?;

        let visibility = match tag.attribute(b"state").map(|state| state.bytes()) {
            Some(b"hidden") => Visibility::Hidden,
            Some(b"veryHidden") => Visibility::VeryHidden,
            Some(_) | None => Visibility::Visible,
        };

        if matches!(relationship.target, Target::Unusable(_)) {
            return Err(PackageFault::Relationship.into());
        }

        // A small file could otherwise list one large sheet again and again.
        let part = part_of(relationship, "worksheet");
        if part.is_some_and(|name| !unlisted.listed_parts.insert(name.to_ascii_lowercase())) {
            return Err(SheetFault::Listing.into());
        }

        Ok(Self {
            name: name.decode().into_owned(),
            visibility,
            part: part.map(str::to_owned),
        })
    }
}

fn related_part<'a>(relationships: &'a [Relationship], kind: &str) -> Option<&'a str> {
    relationships
        .iter()
        .find_map(|relationship| part_of(relationship, kind))
}

/// The part `relationship` leads to, if it is of the office document's `kind`.
fn part_of<'a>(relationship: &'a Relationship, kind: &str) -> Option<&'a str> {
    let is_kind = RELATIONSHIPS
        .iter()
        .any(|prefix| relationship.kind.strip_prefix(prefix) == Some(kind));
    match &relationship.target {
        Target::Part(name) if is_kind => Some(name),
        Target::Part(_) | Target::Location(_) | Target::External(_) | Target::Unusable(_) => None,
    }
}
