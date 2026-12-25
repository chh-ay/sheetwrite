//! What a file holds that nothing here reads yet. Anything unknown counts as able to change
//! results, so a new kind of content can't make a recalculation wrong unnoticed. Whoever starts to
//! read something takes it out of its list.

use sheetwrite_document::{FileProblems, Loss, ProblemCode};

use crate::date_system::DateSystem;
use crate::error::Result;
use crate::input::Input;
use crate::number::parse_flag;
use crate::package::CONTENT_TYPES_ENTRY;
use crate::spreadsheet::has_flag;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

const MORE_UNKNOWN: &str = "more unknown content";

/// `None` for what is read elsewhere, or what nobody would miss.
type Content = Option<Loss<'static>>;

const fn kept(name: &'static str) -> Content {
    Some((ProblemCode::ContentNotRead, name))
}

const fn changes_results(name: &'static str) -> Content {
    Some((ProblemCode::CalculationContentNotRead, name))
}

const fn checks_edits(name: &'static str) -> Content {
    Some((ProblemCode::EditRulesNotRead, name))
}

const HIDDEN_ROWS: Content = Some((ProblemCode::HiddenRowsNotRead, "hidden rows"));
/// The rows that a filter hides are read, but not its conditions.
const FILTER_SETTINGS: Content = kept("filter and sort settings");
const PIVOT_TABLES: Content = Some((ProblemCode::PivotTableNotRead, "pivot tables"));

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

fn add(problems: &mut FileProblems, content: Content) {
    if let Some(loss) = content {
        problems.report(loss, None);
    }
}

fn add_unknown(problems: &mut FileProblems, name: &str) {
    let loss = (ProblemCode::CalculationContentNotRead, name);
    problems.report_own(loss, MORE_UNKNOWN, None);
}

pub(crate) fn add_unknown_element(problems: &mut FileProblems, place: &str, name: &[u8]) {
    let shown = String::from_utf8_lossy(name);
    add_unknown(problems, &format!("the unknown {place} element <{shown}>"));
}

pub(crate) fn add_part(problems: &mut FileProblems, name: &str) {
    match part_content(name) {
        Some(content) => add(problems, content),
        None => add_unknown(problems, &format!("the unknown part {name}")),
    }
}

pub(crate) fn add_date_system(problems: &mut FileProblems, date_system: DateSystem) {
    match date_system {
        DateSystem::From1900 => {}
        DateSystem::From1904 => add(problems, changes_results("the 1904 date system")),
    }
}

/// A picture or a data type such as Stocks. The file has `#VALUE!` in such a cell.
pub(crate) fn add_rich_value(problems: &mut FileProblems) {
    add(
        problems,
        changes_results("pictures and data types in cells"),
    );
}

pub(crate) fn add_filter_settings(problems: &mut FileProblems) {
    add(problems, FILTER_SETTINGS);
}

pub(crate) fn add_workbook_element(problems: &mut FileProblems, tag: StartTag<'_>) -> Rest {
    match tag.local_name() {
        b"extLst" => return Rest::Extensions(&WORKBOOK_EXTENSIONS),
        b"calcPr" => {
            if has_flag(tag, b"iterate") {
                add(problems, changes_results("iterative calculation"));
            }

            let has_full_precision = tag
                .attribute(b"fullPrecision")
                .is_none_or(|flag| parse_flag(flag.bytes()));
            if !has_full_precision {
                add(
                    problems,
                    changes_results("calculation with displayed precision"),
                );
            }
        }
        name => match workbook_content(name) {
            Some(content) => add(problems, content),
            None => add_unknown_element(problems, "workbook", name),
        },
    }

    Rest::Whole
}

pub(crate) fn add_sheet_element(problems: &mut FileProblems, tag: StartTag<'_>) -> Rest {
    let entries: fn(StartTag<'_>) -> Content = match tag.local_name() {
        b"mergeCells" => |_| checks_edits("merged cells"),
        b"hyperlinks" => |_| kept("links"),
        b"dataValidations" => |_| checks_edits("data validation rules"),
        b"protectedRanges" => |_| checks_edits("protected ranges"),
        b"scenarios" => |_| kept("scenarios"),
        b"oleObjects" => |_| kept("embedded objects"),
        b"controls" => |_| kept("form controls"),
        b"extLst" => return Rest::Extensions(&SHEET_EXTENSIONS),
        b"sheetFormatPr" => {
            if has_flag(tag, b"zeroHeight") {
                add(problems, HIDDEN_ROWS);
            }

            return Rest::Whole;
        }
        name => {
            match sheet_content(name) {
                Some(content) => add(problems, content),
                None => add_unknown_element(problems, "sheet", name),
            }

            return Rest::Whole;
        }
    };

    Rest::Entries(entries)
}

pub(crate) fn skip(
    problems: &mut FileProblems,
    rest: Rest,
    xml: &mut XmlReader<impl Input>,
) -> Result<()> {
    if matches!(rest, Rest::Whole) {
        return xml.skip_element();
    }

    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                add_entry(problems, &rest, tag);
                xml.skip_element()?;
            }
            Token::End | Token::Finish => return Ok(()),
            Token::Text(_) => {}
        }
    }
}

fn add_entry(problems: &mut FileProblems, list: &Rest, tag: StartTag<'_>) {
    match list {
        Rest::Whole => {}
        Rest::Entries(content_of) => add(problems, content_of(tag)),
        Rest::Extensions(known) => add_extension(problems, tag, known),
    }
}

fn add_extension(problems: &mut FileProblems, tag: StartTag<'_>, known: &[KnownExtension]) {
    let written = tag.attribute(b"uri").map(|uri| uri.decode());
    let address = written.unwrap_or_default();
    let found = known
        .iter()
        .find(|(own, _)| own.eq_ignore_ascii_case(&address));

    match found {
        Some((_, content)) => add(problems, *content),
        None => add_unknown(problems, &format!("the unknown extension {address}")),
    }
}

const fn workbook_content(element: &[u8]) -> Option<Content> {
    Some(match element {
        // The parts of a pivot cache are counted.
        b"fileVersion" | b"revisionPtr" | b"AlternateContent" | b"oleSize" | b"smartTagPr"
        | b"smartTagTypes" | b"webPublishing" | b"webPublishObjects" | b"fileRecoveryPr"
        | b"pivotCaches" => None,
        b"fileSharing" | b"workbookProtection" => kept("workbook protection"),
        b"bookViews" => kept("window settings"),
        b"customWorkbookViews" => kept("custom views"),
        _ => return None,
    })
}

const fn sheet_content(element: &[u8]) -> Option<Content> {
    Some(match element {
        // Tables are read. The parts of drawings and pictures are counted.
        b"tableParts" | b"dimension" | b"sheetCalcPr" | b"dataConsolidate" | b"phoneticPr"
        | b"customProperties" | b"cellWatches" | b"smartTags" | b"webPublishItems" | b"drawing"
        | b"legacyDrawing" | b"legacyDrawingHF" | b"drawingHF" | b"picture" => None,
        b"sheetPr" => kept("sheet settings"),
        b"sheetViews" | b"customSheetViews" => kept("sheet views"),
        b"sheetProtection" => Some((ProblemCode::SheetProtectionNotRead, "sheet protection")),
        b"autoFilter" | b"sortState" => FILTER_SETTINGS,
        b"conditionalFormatting" => kept("conditional formats"),
        b"printOptions" | b"pageMargins" | b"pageSetup" | b"headerFooter" | b"rowBreaks"
        | b"colBreaks" => kept("print settings"),
        b"ignoredErrors" => kept("ignored error checks"),
        b"AlternateContent" => kept("form controls"),
        _ => return None,
    })
}

const WORKBOOK_EXTENSIONS: [KnownExtension; 13] = [
    // Versions and settings of the program that wrote the file.
    ("{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}", None),
    ("{D14903EA-33C4-47F7-8F05-3474C54BE107}", None),
    ("{140A7094-0E35-4892-8432-C4D2E57EDEB5}", None),
    ("{79F54976-1DA5-4618-B147-4CDE4B953A38}", None),
    ("{7523E5D3-25F3-A5E0-1632-64F254C22452}", None),
    ("{7626C862-2A13-11E5-B345-FEFF819CDC9F}", None),
    // Slicers, timelines, pivot caches and the data model: their parts are counted.
    ("{BBE1A952-AA13-448e-AADC-164F8A28A991}", None),
    ("{46BE6895-7355-4a93-B00E-2C351335B9C9}", None),
    ("{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}", None),
    ("{876F7934-8845-4945-9796-88D515C7AA90}", None),
    ("{841E416B-1EF1-43b6-AB56-02D37102CBD5}", None),
    ("{983426D0-5260-488c-9760-48F4B6AC55F4}", None),
    ("{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}", None),
];

const SHEET_EXTENSIONS: [KnownExtension; 8] = [
    // Slicers and timelines: their parts are counted.
    ("{A8765BA9-456A-4dab-B4F3-ACF838C121DE}", None),
    ("{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}", None),
    ("{7E03D99C-DC04-49d9-9315-930204A7B6E9}", None),
    ("{05C60535-1F16-4fd2-B633-F4F36F0B64E0}", kept("sparklines")),
    (
        "{78C0D931-6437-407d-A8EE-F0AAD7539E65}",
        kept("conditional formats"),
    ),
    (
        "{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}",
        checks_edits("data validation rules"),
    ),
    (
        "{FC87AEE6-9EDD-4A0A-B7FB-166176984837}",
        checks_edits("protected ranges"),
    ),
    (
        "{1AD28BCE-077C-4C59-8B6E-1921CE8616D4}",
        kept("filter and sort settings"),
    ),
];

/// Every program that writes these files uses Excel's folders, so a part's name tells its kind.
/// A name here is the start of a part's name.
const PARTS: [(&str, Content); 37] = [
    ("xl/worksheets/", None),
    ("xl/tables/", None),
    ("xl/externalLinks/", None),
    // Counted by the cells that use them.
    ("xl/richData/", None),
    ("xl/metadata.xml", None),
    // Excel makes these again.
    ("xl/calcChain.xml", None),
    ("xl/volatileDependencies.xml", None),
    ("docProps/", kept("document properties")),
    ("docMetadata/", kept("sensitivity labels")),
    ("customXml/", kept("custom XML")),
    ("xl/xmlMaps.xml", kept("custom XML")),
    ("_xmlsignatures/", kept("digital signatures")),
    ("xl/theme/", kept("theme")),
    ("xl/charts/", kept("charts")),
    ("xl/chartsheets/", kept("charts")),
    ("xl/dialogsheets/", kept("dialog sheets")),
    ("xl/drawings/", kept("drawings")),
    ("xl/diagrams/", kept("drawings")),
    ("xl/media/", kept("pictures")),
    ("xl/comments", kept("notes and comments")),
    ("xl/threadedComments/", kept("notes and comments")),
    ("xl/persons/", kept("notes and comments")),
    ("xl/pivotTables/", PIVOT_TABLES),
    ("xl/pivotCache/", PIVOT_TABLES),
    ("xl/slicer", kept("slicers and timelines")),
    ("xl/timeline", kept("slicers and timelines")),
    ("xl/connections.xml", kept("data connections")),
    ("xl/queryTables/", kept("data connections")),
    ("xl/model/", kept("data model")),
    ("xl/ctrlProps/", kept("form controls")),
    ("xl/activeX/", kept("form controls")),
    ("xl/embeddings/", kept("embedded objects")),
    ("xl/printerSettings/", kept("print settings")),
    ("xl/webextensions/", kept("add-ins")),
    ("xl/featurePropertyBag/", kept("checkboxes")),
    ("xl/vba", kept("macros")),
    ("xl/macrosheets/", changes_results("Excel 4 macros")),
];

fn part_content(name: &str) -> Option<Content> {
    if name == CONTENT_TYPES_ENTRY || name.ends_with(".rels") {
        return Some(None);
    }

    PARTS
        .iter()
        .find(|(start, _)| {
            name.get(..start.len())
                .is_some_and(|own| own.eq_ignore_ascii_case(start))
        })
        .map(|(_, content)| *content)
}
