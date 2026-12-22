//! What a file holds that nothing here reads yet. The lists name what is known. Anything else counts
//! as able to change results, so a new kind of content can't make a recalculation wrong unnoticed.
//! Whoever starts to read something takes it out of its list.
//!
//! What can change a result depends on the functions we have: `CELL` would read column widths and
//! number formats with `"width"` and `"format"`, and doesn't know them.

use std::borrow::Cow;

use crate::date_system::DateSystem;
use crate::error::Result;
use crate::input::Input;
use crate::number::{parse_flag, parse_number};
use crate::package::CONTENT_TYPES_ENTRY;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// The names of unknown content come from the file, so a file could bring any number of them.
const UNKNOWN_NAMES_MAX: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// In words a person knows, such as `defined names`.
    pub name: Cow<'static, str>,
    pub count: u32,
    pub effect: SkippedEffect,
}

/// Which formulas can give another result without the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkippedEffect {
    NoFormula,
    /// Only those with one of these functions.
    FormulasWith(&'static [&'static str]),
    AnyFormula,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Content {
    /// Read elsewhere, or nothing a person would miss.
    Ignored,
    Kept(&'static str),
    ChangesFunctions(&'static str, &'static [&'static str]),
    ChangesResults(&'static str),
}

const HIDDEN_ROWS: Content = Content::ChangesFunctions("hidden rows", &["SUBTOTAL", "AGGREGATE"]);
const PIVOT_TABLES: Content = Content::ChangesFunctions("pivot tables", &["GETPIVOTDATA"]);

/// What is left to pass over after an element's start tag.
#[must_use]
pub(crate) enum Rest {
    Whole,
    /// A list, whose entries count one by one.
    Entries(fn(StartTag<'_>) -> Content),
    /// Settings and features of newer versions of Excel, each under an address of its own.
    Extensions(&'static [KnownExtension]),
}

type KnownExtension = (&'static str, Content);

#[derive(Debug, Default)]
pub(crate) struct SkippedList {
    found: Vec<Skipped>,
    unknown_name_count: u32,
}

impl SkippedList {
    pub(crate) fn as_slice(&self) -> &[Skipped] {
        &self.found
    }

    pub(crate) fn add_part(&mut self, name: &str) {
        match part_content(name) {
            Some(content) => self.add(content),
            None => self.add_unknown(format!("the unknown part {name}")),
        }
    }

    pub(crate) fn add_date_system(&mut self, date_system: DateSystem) {
        match date_system {
            DateSystem::From1900 => {}
            DateSystem::From1904 => self.add(Content::ChangesResults("the 1904 date system")),
        }
    }

    /// A picture or a data type such as Stocks. The file has `#VALUE!` in such a cell.
    pub(crate) fn add_rich_value(&mut self) {
        self.add(Content::ChangesResults("pictures and data types in cells"));
    }

    pub(crate) fn add_row(&mut self, tag: StartTag<'_>) {
        let height = tag.attribute(b"ht");
        let has_no_height =
            height.is_some_and(|written| parse_number(written.bytes()) == Some(0.0));
        if has_flag(tag, b"hidden") || has_no_height {
            self.add(HIDDEN_ROWS);
        }
    }

    pub(crate) fn add_workbook_element(&mut self, tag: StartTag<'_>) -> Rest {
        match tag.local_name() {
            b"definedNames" => return Rest::Entries(name_content),
            b"extLst" => return Rest::Extensions(&WORKBOOK_EXTENSIONS),
            b"externalReferences" => {
                return Rest::Entries(|_| Content::ChangesResults("links to other workbooks"));
            }
            b"calcPr" => {
                if has_flag(tag, b"iterate") {
                    self.add(Content::ChangesResults("iterative calculation"));
                }

                let has_full_precision = tag
                    .attribute(b"fullPrecision")
                    .is_none_or(|flag| parse_flag(flag.bytes()));
                if !has_full_precision {
                    self.add(Content::ChangesResults(
                        "calculation with displayed precision",
                    ));
                }
            }
            name => match workbook_content(name) {
                Some(content) => self.add(content),
                None => self.add_unknown_element("workbook", name),
            },
        }

        Rest::Whole
    }

    pub(crate) fn add_sheet_element(&mut self, tag: StartTag<'_>) -> Rest {
        let entries: fn(StartTag<'_>) -> Content = match tag.local_name() {
            b"tableParts" => |_| Content::ChangesResults("tables"),
            b"mergeCells" => |_| Content::Kept("merged cells"),
            b"hyperlinks" => |_| Content::Kept("links"),
            b"dataValidations" => |_| Content::Kept("data validation rules"),
            b"protectedRanges" => |_| Content::Kept("protected ranges"),
            b"scenarios" => |_| Content::Kept("scenarios"),
            b"oleObjects" => |_| Content::Kept("embedded objects"),
            b"controls" => |_| Content::Kept("form controls"),
            b"extLst" => return Rest::Extensions(&SHEET_EXTENSIONS),
            b"sheetFormatPr" => {
                if has_flag(tag, b"zeroHeight") {
                    self.add(HIDDEN_ROWS);
                }

                return Rest::Whole;
            }
            name => {
                match sheet_content(name) {
                    Some(content) => self.add(content),
                    None => self.add_unknown_element("sheet", name),
                }

                return Rest::Whole;
            }
        };

        Rest::Entries(entries)
    }

    /// Passes over the element whose start tag was given last.
    pub(crate) fn skip(&mut self, rest: Rest, xml: &mut XmlReader<impl Input>) -> Result<()> {
        if matches!(rest, Rest::Whole) {
            return xml.skip_element();
        }

        loop {
            match xml.next_token()? {
                Token::Start(tag) => {
                    self.add_entry(&rest, tag);
                    xml.skip_element()?;
                }
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }

    fn add_entry(&mut self, list: &Rest, tag: StartTag<'_>) {
        match list {
            Rest::Whole => {}
            Rest::Entries(content_of) => self.add(content_of(tag)),
            Rest::Extensions(known) => self.add_extension(tag, known),
        }
    }

    fn add_extension(&mut self, tag: StartTag<'_>, known: &[KnownExtension]) {
        let written = tag.attribute(b"uri").map(|uri| uri.decode());
        let address = written.unwrap_or_default();
        let found = known
            .iter()
            .find(|(own, _)| own.eq_ignore_ascii_case(&address));

        match found {
            Some((_, content)) => self.add(*content),
            None => self.add_unknown(format!("the unknown extension {address}")),
        }
    }

    fn add(&mut self, content: Content) {
        let (name, effect) = match content {
            Content::Ignored => return,
            Content::Kept(name) => (name, SkippedEffect::NoFormula),
            Content::ChangesFunctions(name, functions) => {
                (name, SkippedEffect::FormulasWith(functions))
            }
            Content::ChangesResults(name) => (name, SkippedEffect::AnyFormula),
        };

        self.count(Cow::Borrowed(name), effect);
    }

    pub(crate) fn add_unknown_element(&mut self, place: &str, name: &[u8]) {
        let shown = String::from_utf8_lossy(name);
        self.add_unknown(format!("the unknown {place} element <{shown}>"));
    }

    #[cold]
    fn add_unknown(&mut self, name: String) {
        let is_listed = self.found.iter().any(|skipped| skipped.name == name);
        if !is_listed && self.unknown_name_count == UNKNOWN_NAMES_MAX {
            self.count(
                Cow::Borrowed("more unknown content"),
                SkippedEffect::AnyFormula,
            );
            return;
        }

        self.unknown_name_count += u32::from(!is_listed);
        self.count(Cow::Owned(name), SkippedEffect::AnyFormula);
    }

    fn count(&mut self, name: Cow<'static, str>, effect: SkippedEffect) {
        match self.found.iter_mut().find(|skipped| skipped.name == name) {
            Some(skipped) => skipped.count = skipped.count.saturating_add(1),
            None => self.found.push(Skipped {
                name,
                count: 1,
                effect,
            }),
        }
    }
}

fn has_flag(tag: StartTag<'_>, name: &[u8]) -> bool {
    tag.attribute(name)
        .is_some_and(|flag| parse_flag(flag.bytes()))
}

/// Excel keeps print areas, print titles and filters under names of its own.
fn name_content(tag: StartTag<'_>) -> Content {
    let is_excels_own = tag
        .attribute(b"name")
        .is_some_and(|name| name.bytes().starts_with(b"_xlnm."));
    if is_excels_own {
        Content::Kept("print areas, print titles and filter ranges")
    } else {
        Content::ChangesResults("defined names")
    }
}

const fn workbook_content(element: &[u8]) -> Option<Content> {
    Some(match element {
        // The parts of a pivot cache are counted.
        b"fileVersion" | b"revisionPtr" | b"AlternateContent" | b"oleSize" | b"smartTagPr"
        | b"smartTagTypes" | b"webPublishing" | b"webPublishObjects" | b"fileRecoveryPr"
        | b"pivotCaches" => Content::Ignored,
        b"fileSharing" | b"workbookProtection" => Content::Kept("workbook protection"),
        b"bookViews" => Content::Kept("window settings"),
        b"customWorkbookViews" => Content::Kept("custom views"),
        _ => return None,
    })
}

const fn sheet_content(element: &[u8]) -> Option<Content> {
    Some(match element {
        // The parts of drawings and pictures are counted.
        b"dimension" | b"sheetCalcPr" | b"dataConsolidate" | b"phoneticPr"
        | b"customProperties" | b"cellWatches" | b"smartTags" | b"webPublishItems" | b"drawing"
        | b"legacyDrawing" | b"legacyDrawingHF" | b"drawingHF" | b"picture" => Content::Ignored,
        b"sheetPr" => Content::Kept("sheet settings"),
        b"sheetViews" | b"customSheetViews" => Content::Kept("sheet views"),
        b"cols" => Content::Kept("column widths and styles"),
        b"sheetProtection" => Content::Kept("sheet protection"),
        // The rows it hides are counted.
        b"autoFilter" | b"sortState" => Content::Kept("filter and sort settings"),
        b"conditionalFormatting" => Content::Kept("conditional formats"),
        b"printOptions" | b"pageMargins" | b"pageSetup" | b"headerFooter" | b"rowBreaks"
        | b"colBreaks" => Content::Kept("print settings"),
        b"ignoredErrors" => Content::Kept("ignored error checks"),
        b"AlternateContent" => Content::Kept("form controls"),
        _ => return None,
    })
}

const WORKBOOK_EXTENSIONS: [KnownExtension; 13] = [
    // Versions and settings of the program that wrote the file.
    ("{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}", Content::Ignored),
    ("{D14903EA-33C4-47F7-8F05-3474C54BE107}", Content::Ignored),
    ("{140A7094-0E35-4892-8432-C4D2E57EDEB5}", Content::Ignored),
    ("{79F54976-1DA5-4618-B147-4CDE4B953A38}", Content::Ignored),
    ("{7523E5D3-25F3-A5E0-1632-64F254C22452}", Content::Ignored),
    ("{7626C862-2A13-11E5-B345-FEFF819CDC9F}", Content::Ignored),
    // Slicers, timelines, pivot caches and the data model: their parts are counted.
    ("{BBE1A952-AA13-448e-AADC-164F8A28A991}", Content::Ignored),
    ("{46BE6895-7355-4a93-B00E-2C351335B9C9}", Content::Ignored),
    ("{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}", Content::Ignored),
    ("{876F7934-8845-4945-9796-88D515C7AA90}", Content::Ignored),
    ("{841E416B-1EF1-43b6-AB56-02D37102CBD5}", Content::Ignored),
    ("{983426D0-5260-488c-9760-48F4B6AC55F4}", Content::Ignored),
    ("{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}", Content::Ignored),
];

const SHEET_EXTENSIONS: [KnownExtension; 8] = [
    // Slicers and timelines: their parts are counted.
    ("{A8765BA9-456A-4dab-B4F3-ACF838C121DE}", Content::Ignored),
    ("{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}", Content::Ignored),
    ("{7E03D99C-DC04-49d9-9315-930204A7B6E9}", Content::Ignored),
    (
        "{05C60535-1F16-4fd2-B633-F4F36F0B64E0}",
        Content::Kept("sparklines"),
    ),
    (
        "{78C0D931-6437-407d-A8EE-F0AAD7539E65}",
        Content::Kept("conditional formats"),
    ),
    (
        "{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}",
        Content::Kept("data validation rules"),
    ),
    (
        "{FC87AEE6-9EDD-4A0A-B7FB-166176984837}",
        Content::Kept("protected ranges"),
    ),
    (
        "{1AD28BCE-077C-4C59-8B6E-1921CE8616D4}",
        Content::Kept("filter and sort settings"),
    ),
];

/// Every program that writes these files uses Excel's folders, so a part's name tells its kind.
/// A name here is the start of a part's name.
const PARTS: [(&str, Content); 37] = [
    // Counted by the element that leads to them, or by the cells that use them.
    ("xl/worksheets/", Content::Ignored),
    ("xl/tables/", Content::Ignored),
    ("xl/externalLinks/", Content::Ignored),
    ("xl/richData/", Content::Ignored),
    ("xl/metadata.xml", Content::Ignored),
    // Excel makes these again.
    ("xl/calcChain.xml", Content::Ignored),
    ("xl/volatileDependencies.xml", Content::Ignored),
    ("docProps/", Content::Kept("document properties")),
    ("docMetadata/", Content::Kept("sensitivity labels")),
    ("customXml/", Content::Kept("custom XML")),
    ("xl/xmlMaps.xml", Content::Kept("custom XML")),
    ("_xmlsignatures/", Content::Kept("digital signatures")),
    ("xl/theme/", Content::Kept("theme")),
    ("xl/charts/", Content::Kept("charts")),
    ("xl/chartsheets/", Content::Kept("charts")),
    ("xl/dialogsheets/", Content::Kept("dialog sheets")),
    ("xl/drawings/", Content::Kept("drawings")),
    ("xl/diagrams/", Content::Kept("drawings")),
    ("xl/media/", Content::Kept("pictures")),
    ("xl/comments", Content::Kept("notes and comments")),
    ("xl/threadedComments/", Content::Kept("notes and comments")),
    ("xl/persons/", Content::Kept("notes and comments")),
    ("xl/pivotTables/", PIVOT_TABLES),
    ("xl/pivotCache/", PIVOT_TABLES),
    ("xl/slicer", Content::Kept("slicers and timelines")),
    ("xl/timeline", Content::Kept("slicers and timelines")),
    ("xl/connections.xml", Content::Kept("data connections")),
    ("xl/queryTables/", Content::Kept("data connections")),
    ("xl/model/", Content::Kept("data model")),
    ("xl/ctrlProps/", Content::Kept("form controls")),
    ("xl/activeX/", Content::Kept("form controls")),
    ("xl/embeddings/", Content::Kept("embedded objects")),
    ("xl/printerSettings/", Content::Kept("print settings")),
    ("xl/webextensions/", Content::Kept("add-ins")),
    ("xl/featurePropertyBag/", Content::Kept("checkboxes")),
    ("xl/vba", Content::Kept("macros")),
    ("xl/macrosheets/", Content::ChangesResults("Excel 4 macros")),
];

fn part_content(name: &str) -> Option<Content> {
    if name == CONTENT_TYPES_ENTRY || name.ends_with(".rels") {
        return Some(Content::Ignored);
    }

    PARTS
        .iter()
        .find(|(start, _)| {
            name.get(..start.len())
                .is_some_and(|own| own.eq_ignore_ascii_case(start))
        })
        .map(|(_, content)| *content)
}
