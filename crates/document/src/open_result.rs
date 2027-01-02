use crate::ids::SheetId;
use crate::problem::Problem;
use crate::record::{choice, record, ObjectWriter};
use crate::sheet_name::SheetName;
use crate::version::Version;

choice! {
    OpenStatus {
        /// The next step can come.
        Unfinished = "unfinished",
        Opened = "opened",
        /// There is no workbook, and no step changes that.
        Refused = "refused",
    }
}

record! {
    OpenedSheet {
        sheet_id: SheetId = "sheetId",
        name: SheetName = "name",
        /// The engine's own number, for questions that don't take the id yet.
        sheet: u32 = "sheet",
        /// Up to the last one with content, with a format of a cell's own, or that a formula
        /// fills. 0 for a sheet without any.
        used_rows: u32 = "usedRows",
        used_columns: u32 = "usedColumns",
    }
}

choice! {
    FileKind {
        /// A file of our own.
        Document = "sheetwrite",
        Xlsx = "xlsx",
        /// CSV, for example: its bytes don't say what it is.
        Unknown = "unknown",
    }
}

/// The answer as JSON: `{"kind":"xlsx"}`, or `{"problem":{…}}` for a file that is damaged.
#[must_use]
pub fn file_kind_to_json(answer: &Result<FileKind, Box<Problem>>) -> String {
    let mut out = String::new();
    let mut object = ObjectWriter::open(&mut out);
    match answer {
        Ok(kind) => object.field("kind", kind),
        Err(problem) => object.field("problem", &**problem),
    }
    object.close();
    out
}

/// How far the formulas of an opened workbook are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormulasRead {
    /// Others still wait, and nothing is calculated yet.
    Some,
    /// All of them, and calculated. Those that can't be read here have a problem each.
    All(Vec<Problem>),
}

impl FormulasRead {
    /// Such as `{"isFinished":true,"problems":[]}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        let (is_finished, problems): (bool, &[Problem]) = match self {
            Self::Some => (false, &[]),
            Self::All(problems) => (true, problems),
        };
        let mut out = String::new();
        let mut object = ObjectWriter::open(&mut out);
        object.field_always("isFinished", &is_finished);
        object.list("problems", problems);
        object.close();
        out
    }
}

/// What one step of opening a workbook came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenResult {
    pub status: OpenStatus,
    /// Of the opened workbook.
    pub version: Option<Version>,
    /// Whether the cells of the opened workbook show what a calculation would give now.
    pub saved_results_hold: bool,
    /// Of the opened workbook, in the order of their tabs.
    pub sheets: Vec<OpenedSheet>,
    /// Why it was refused, or what it had and the workbook hasn't.
    pub problems: Vec<Problem>,
}

impl OpenResult {
    #[must_use]
    pub const fn unfinished() -> Self {
        Self::without_workbook(OpenStatus::Unfinished, Vec::new())
    }

    #[must_use]
    pub const fn refused(problems: Vec<Problem>) -> Self {
        Self::without_workbook(OpenStatus::Refused, problems)
    }

    const fn without_workbook(status: OpenStatus, problems: Vec<Problem>) -> Self {
        Self {
            status,
            version: None,
            saved_results_hold: false,
            sheets: Vec::new(),
            problems,
        }
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        let mut object = ObjectWriter::open(&mut out);
        object.field("status", &self.status);
        object.field("version", &self.version);
        object.field_always("savedResultsHold", &self.saved_results_hold);
        object.list("sheets", &self.sheets);
        object.list("problems", &self.problems);
        object.close();
        out
    }
}
