//! What a sheet has once, besides its cells: how it is shown, printed and protected, and what its
//! rows and columns usually have.

mod page_names;
mod print;
mod protection;
mod read;
#[cfg(test)]
mod tests;
mod write;

use sheetwrite_document::{
    Loss, PageOrientation, PrintedErrors, PrintedNotes, ProblemCode, ViewLayout,
};

pub(crate) use self::page_names::page_names;
pub(crate) use self::protection::read_workbook_protection;
pub(crate) use self::protection::write_workbook_protection;
pub(crate) use self::read::FoundSettings;
pub(crate) use self::read::SettingsContent;
pub(crate) use self::write::write_after_rows;
pub(crate) use self::write::write_before_rows;
pub(crate) use self::write::write_print;
pub(crate) use self::write::write_properties;
use crate::file_words::file_words;

file_words! {
    ViewLayout {
        PageBreaks = "pageBreakPreview",
        Pages = "pageLayout",
    }

    PageOrientation {
        Portrait = "portrait",
        Landscape = "landscape",
    }

    PrintedNotes {
        AtTheEnd = "atEnd",
        AsShown = "asDisplayed",
    }

    PrintedErrors {
        Blank = "blank",
        Dashes = "dash",
        NotAvailable = "NA",
    }
}

pub(crate) const UNKNOWN_SETTING: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A setting of the sheet can't be read. It was left out.",
);
