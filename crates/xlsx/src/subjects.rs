//! What a workbook file can hold, one entry for each subject.
//!
//! A new subject needs:
//! - a folder with its words, `read.rs` and `write.rs`, as `formats/` has;
//! - its entry here, with [`Handling::Read`], and a test that opens a file with it;
//! - a field and a step where the workbook or the sheet is read;
//! - a field in `NewWorkbook` or `NewSheet`, which doesn't compile until its step writes it.

use std::fmt::Display;

use sheetwrite_document::{Loss, ProblemCode};

use crate::drawings::read::ReadFrame;
use crate::pictures;

#[derive(Clone, Copy)]
pub(crate) enum Handling {
    Read,
    /// Excel makes it again, or it says nothing about the workbook.
    NotMissed,
    Lost(Loss<'static>),
}

#[derive(Clone, Copy)]
pub(crate) struct Subject {
    /// Names both the relationship to its part and the content type. Empty for one that this crate
    /// neither finds nor writes by it.
    pub(crate) word: &'static str,
    /// How the names of its parts start. Every program that writes these files uses Excel's
    /// folders.
    pub(crate) parts: &'static [&'static str],
    workbook_elements: &'static [&'static [u8]],
    sheet_elements: &'static [&'static [u8]],
    /// Lists in a sheet, whose entries count one by one.
    sheet_lists: &'static [&'static [u8]],
    /// The addresses of its extensions, from newer versions of Excel.
    extensions: &'static [&'static str],
    pub(crate) handling: Handling,
}

impl Subject {
    /// The name of its part with this number, which counts from 1, such as `xl/tables/table1.xml`.
    pub(crate) fn part_name(&self, number: impl Display) -> String {
        format!("{}{}{number}.xml", self.parts[0], self.word)
    }
}

const NOTHING: Subject = Subject {
    word: "",
    parts: &[],
    workbook_elements: &[],
    sheet_elements: &[],
    sheet_lists: &[],
    extensions: &[],
    handling: Handling::NotMissed,
};

/// A subject that has only parts of its own.
const fn in_parts(parts: &'static [&'static str], handling: Handling) -> Subject {
    Subject {
        parts,
        handling,
        ..NOTHING
    }
}

/// Content that no formula and no edit depends on.
const fn kept(message: &'static str) -> Handling {
    Handling::Lost((ProblemCode::ContentNotRead, message))
}

const fn checks_edits(message: &'static str) -> Handling {
    Handling::Lost((ProblemCode::EditRulesNotRead, message))
}

const SUBJECTS: [Subject; 43] = [
    WORKSHEETS,
    SHARED_STRINGS,
    FORMATS,
    TABLES,
    LINKED_WORKBOOKS,
    // Those that aren't errors are counted by the cells that use them.
    Subject {
        parts: &["xl/richData/", "xl/metadata.xml"],
        handling: Handling::Read,
        ..NOTHING
    },
    // What nobody would miss: Excel makes it again, or it says which program wrote the file. The
    // elements for drawings, pictures and pivot caches only point to parts, which are counted.
    Subject {
        parts: &["xl/calcChain.xml", "xl/volatileDependencies.xml"],
        workbook_elements: &[
            b"fileVersion",
            b"revisionPtr",
            b"AlternateContent",
            b"oleSize",
            b"smartTagPr",
            b"smartTagTypes",
            b"webPublishing",
            b"webPublishObjects",
            b"fileRecoveryPr",
            b"pivotCaches",
        ],
        sheet_elements: &[
            b"dimension",
            b"sheetCalcPr",
            b"dataConsolidate",
            b"phoneticPr",
            b"customProperties",
            b"cellWatches",
            b"smartTags",
            b"webPublishItems",
            b"drawing",
            b"legacyDrawing",
            b"legacyDrawingHF",
            b"drawingHF",
            b"picture",
        ],
        extensions: &[
            "{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}",
            "{D14903EA-33C4-47F7-8F05-3474C54BE107}",
            "{140A7094-0E35-4892-8432-C4D2E57EDEB5}",
            "{79F54976-1DA5-4618-B147-4CDE4B953A38}",
            "{7523E5D3-25F3-A5E0-1632-64F254C22452}",
            "{7626C862-2A13-11E5-B345-FEFF819CDC9F}",
            // Slicers, timelines, pivot caches and the data model in a workbook.
            "{BBE1A952-AA13-448e-AADC-164F8A28A991}",
            "{46BE6895-7355-4a93-B00E-2C351335B9C9}",
            "{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}",
            "{876F7934-8845-4945-9796-88D515C7AA90}",
            "{841E416B-1EF1-43b6-AB56-02D37102CBD5}",
            "{983426D0-5260-488c-9760-48F4B6AC55F4}",
            "{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}",
            // Slicers and timelines on a sheet.
            "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}",
            "{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}",
            "{7E03D99C-DC04-49d9-9315-930204A7B6E9}",
        ],
        ..NOTHING
    },
    Subject {
        workbook_elements: &[b"fileSharing", b"workbookProtection"],
        handling: kept("Workbook protection can't be read here."),
        ..NOTHING
    },
    Subject {
        workbook_elements: &[b"bookViews"],
        handling: kept("Window settings can't be read here."),
        ..NOTHING
    },
    Subject {
        workbook_elements: &[b"customWorkbookViews"],
        handling: kept("Custom views can't be read here."),
        ..NOTHING
    },
    in_parts(
        &["docProps/"],
        kept("Document properties can't be read here."),
    ),
    in_parts(
        &["docMetadata/"],
        kept("Sensitivity labels can't be read here."),
    ),
    in_parts(
        &["customXml/", "xl/xmlMaps.xml"],
        kept("Custom XML can't be read here."),
    ),
    in_parts(
        &["_xmlsignatures/"],
        kept("Digital signatures can't be read here."),
    ),
    in_parts(&["xl/theme/"], kept("Theme can't be read here.")),
    Subject {
        sheet_elements: &[b"sheetPr"],
        handling: kept("Sheet settings can't be read here."),
        ..NOTHING
    },
    Subject {
        sheet_elements: &[b"sheetViews", b"customSheetViews"],
        handling: kept("Sheet views can't be read here."),
        ..NOTHING
    },
    Subject {
        sheet_elements: &[b"sheetProtection"],
        handling: Handling::Lost((
            ProblemCode::SheetProtectionNotRead,
            "Sheet protection can't be read here.",
        )),
        ..NOTHING
    },
    Subject {
        sheet_lists: &[b"protectedRanges"],
        extensions: &["{FC87AEE6-9EDD-4A0A-B7FB-166176984837}"],
        handling: checks_edits("Protected ranges can't be read here."),
        ..NOTHING
    },
    Subject {
        sheet_lists: &[b"mergeCells"],
        handling: checks_edits("Merged cells can't be read here."),
        ..NOTHING
    },
    Subject {
        sheet_lists: &[b"dataValidations"],
        extensions: &["{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}"],
        handling: checks_edits("Data validation rules can't be read here."),
        ..NOTHING
    },
    Subject {
        sheet_elements: &[b"conditionalFormatting"],
        extensions: &["{78C0D931-6437-407d-A8EE-F0AAD7539E65}"],
        handling: kept("Conditional formats can't be read here."),
        ..NOTHING
    },
    FILTER_SETTINGS,
    Subject {
        sheet_lists: &[b"hyperlinks"],
        handling: kept("Links can't be read here."),
        ..NOTHING
    },
    Subject {
        sheet_lists: &[b"scenarios"],
        handling: kept("Scenarios can't be read here."),
        ..NOTHING
    },
    Subject {
        sheet_elements: &[b"ignoredErrors"],
        handling: kept("Ignored error checks can't be read here."),
        ..NOTHING
    },
    Subject {
        parts: &["xl/printerSettings/"],
        sheet_elements: &[
            b"printOptions",
            b"pageMargins",
            b"pageSetup",
            b"headerFooter",
            b"rowBreaks",
            b"colBreaks",
        ],
        handling: kept("Print settings can't be read here."),
        ..NOTHING
    },
    Subject {
        extensions: &["{05C60535-1F16-4fd2-B633-F4F36F0B64E0}"],
        handling: kept("Sparklines can't be read here."),
        ..NOTHING
    },
    in_parts(
        &["xl/charts/", "xl/chartsheets/"],
        kept("Charts can't be read here."),
    ),
    in_parts(
        &["xl/drawings/", "xl/diagrams/"],
        kept("Drawings can't be read here."),
    ),
    in_parts(&["xl/media/"], kept("Pictures can't be read here.")),
    in_parts(
        &["xl/comments", "xl/threadedComments/", "xl/persons/"],
        kept("Notes and comments can't be read here."),
    ),
    in_parts(
        &["xl/pivotTables/", "xl/pivotCache/"],
        Handling::Lost((
            ProblemCode::PivotTableNotRead,
            "Pivot tables can't be read here.",
        )),
    ),
    in_parts(
        &["xl/slicer", "xl/timeline"],
        kept("Slicers and timelines can't be read here."),
    ),
    in_parts(
        &["xl/connections.xml", "xl/queryTables/"],
        kept("Data connections can't be read here."),
    ),
    in_parts(&["xl/model/"], kept("Data model can't be read here.")),
    Subject {
        parts: &["xl/ctrlProps/", "xl/activeX/"],
        sheet_elements: &[b"AlternateContent"],
        sheet_lists: &[b"controls"],
        handling: kept("Form controls can't be read here."),
        ..NOTHING
    },
    Subject {
        parts: &["xl/embeddings/"],
        sheet_lists: &[b"oleObjects"],
        handling: kept("Embedded objects can't be read here."),
        ..NOTHING
    },
    in_parts(
        &["xl/dialogsheets/"],
        kept("Dialog sheets can't be read here."),
    ),
    in_parts(&["xl/webextensions/"], kept("Add-ins can't be read here.")),
    in_parts(
        &["xl/featurePropertyBag/"],
        kept("Checkboxes can't be read here."),
    ),
    in_parts(&["xl/vba"], kept("Macros can't be read here.")),
    in_parts(
        &["xl/macrosheets/"],
        Handling::Lost((
            ProblemCode::CalculationContentNotRead,
            "Excel 4 macros can't be read here.",
        )),
    ),
];

pub(crate) const WORKSHEETS: Subject = Subject {
    word: "worksheet",
    parts: &["xl/worksheets/"],
    handling: Handling::Read,
    ..NOTHING
};
/// Only the part that the workbook refers to is read, so its name isn't listed. The same goes for
/// the formats.
pub(crate) const SHARED_STRINGS: Subject = Subject {
    word: "sharedStrings",
    handling: Handling::Read,
    ..NOTHING
};
pub(crate) const FORMATS: Subject = Subject {
    word: "styles",
    handling: Handling::Read,
    ..NOTHING
};
pub(crate) const TABLES: Subject = Subject {
    word: "table",
    parts: &["xl/tables/"],
    sheet_elements: &[b"tableParts"],
    handling: Handling::Read,
    ..NOTHING
};
pub(crate) const LINKED_WORKBOOKS: Subject = Subject {
    word: "externalLink",
    parts: &["xl/externalLinks/"],
    handling: Handling::Read,
    ..NOTHING
};
/// The rows that a filter hides are read, but not its conditions.
pub(crate) const FILTER_SETTINGS: Subject = Subject {
    sheet_elements: &[b"autoFilter", b"sortState"],
    extensions: &["{1AD28BCE-077C-4C59-8B6E-1921CE8616D4}"],
    handling: kept("Filter and sort settings can't be read here."),
    ..NOTHING
};

/// Who reads a frame of a drawing: by the namespace of a graphic, such as a chart's, or by the
/// element of anything else.
const FRAMES: [(&str, ReadFrame); 1] = [("pic", pictures::read_frame)];

pub(crate) fn reader_of_frame(kind: &str) -> Option<ReadFrame> {
    let mut frames = FRAMES.iter();
    frames
        .find(|(known, _)| *known == kind)
        .map(|(_, read_frame)| *read_frame)
}

fn find(is_it: impl Fn(&Subject) -> bool) -> Option<&'static Subject> {
    SUBJECTS.iter().find(|subject| is_it(subject))
}

pub(crate) fn of_part(name: &str) -> Option<&'static Subject> {
    let starts_with = |start: &&str| {
        let own = name.get(..start.len());
        own.is_some_and(|known| known.eq_ignore_ascii_case(start))
    };
    find(|subject| subject.parts.iter().any(starts_with))
}

pub(crate) fn of_workbook_element(name: &[u8]) -> Option<&'static Subject> {
    find(|subject| subject.workbook_elements.contains(&name))
}

pub(crate) fn of_sheet_element(name: &[u8]) -> Option<&'static Subject> {
    find(|subject| subject.sheet_elements.contains(&name))
}

pub(crate) fn of_sheet_list(name: &[u8]) -> Option<&'static Subject> {
    find(|subject| subject.sheet_lists.contains(&name))
}

pub(crate) fn of_extension(address: &str) -> Option<&'static Subject> {
    let is_address = |known: &&str| known.eq_ignore_ascii_case(address);
    find(|subject| subject.extensions.iter().any(is_address))
}
