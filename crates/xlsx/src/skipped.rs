//! What a file holds that nothing here reads yet. The lists name what is known. Anything else counts
//! as able to change results, so a new kind of content can't make a recalculation wrong unnoticed.
//! Whoever starts to read something takes it out of its list.

use std::borrow::Cow;

use crate::date_system::DateSystem;
use crate::error::Result;
use crate::input::Input;
use crate::number::parse_flag;
use crate::package::CONTENT_TYPES_ENTRY;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// In words a person knows, such as `defined names`.
    pub name: Cow<'static, str>,
    pub count: u32,
    /// Whether a formula can give another result without it.
    pub can_change_results: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Content {
    /// Read elsewhere, or nothing a person would miss.
    Ignored,
    Kept(&'static str),
    ChangesResults(&'static str),
}

/// What is left to pass over after an element's start tag.
#[must_use]
pub(crate) enum Rest {
    Whole,
    /// A list, whose entries count one by one.
    Entries(fn(StartTag<'_>) -> Content),
}

#[derive(Debug, Default)]
pub(crate) struct SkippedList(Vec<Skipped>);

impl SkippedList {
    pub(crate) fn as_slice(&self) -> &[Skipped] {
        &self.0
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
        if has_flag(tag, b"hidden") {
            self.add(Content::ChangesResults("hidden rows"));
        }
    }

    pub(crate) fn add_workbook_element(&mut self, tag: StartTag<'_>) -> Rest {
        match tag.local_name() {
            b"definedNames" => return Rest::Entries(name_content),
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
            b"sheetFormatPr" => {
                if has_flag(tag, b"zeroHeight") {
                    self.add(Content::ChangesResults("hidden rows"));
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
        let content_of = match rest {
            Rest::Whole => return xml.skip_element(),
            Rest::Entries(content_of) => content_of,
        };

        loop {
            match xml.next_token()? {
                Token::Start(tag) => {
                    self.add(content_of(tag));
                    xml.skip_element()?;
                }
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }

    fn add(&mut self, content: Content) {
        match content {
            Content::Ignored => {}
            Content::Kept(name) => self.count(Cow::Borrowed(name), false),
            Content::ChangesResults(name) => self.count(Cow::Borrowed(name), true),
        }
    }

    fn add_unknown_element(&mut self, place: &str, name: &[u8]) {
        let shown = String::from_utf8_lossy(name);
        self.add_unknown(format!("the unknown {place} element <{shown}>"));
    }

    #[cold]
    fn add_unknown(&mut self, name: String) {
        self.count(Cow::Owned(name), true);
    }

    fn count(&mut self, name: Cow<'static, str>, can_change_results: bool) {
        match self.0.iter_mut().find(|skipped| skipped.name == name) {
            Some(skipped) => skipped.count = skipped.count.saturating_add(1),
            None => self.0.push(Skipped {
                name,
                count: 1,
                can_change_results,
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
        b"extLst" => Content::Kept("newer settings of the workbook"),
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
        b"extLst" => Content::Kept("newer features of a sheet"),
        _ => return None,
    })
}

/// Every program that writes these files uses Excel's folders, so a part's name tells its kind.
/// A name here is the start of a part's name.
const PARTS: [(&str, Content); 38] = [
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
    ("xl/styles.xml", Content::Kept("cell styles")),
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
    ("xl/pivotTables/", Content::Kept("pivot tables")),
    ("xl/pivotCache/", Content::Kept("pivot tables")),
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
