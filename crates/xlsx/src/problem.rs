use sheetwrite_base::CellPos;

/// Something that was read but could not be kept as the file has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Problem {
    pub kind: ProblemKind,
    /// The first cell it was found in; `None` outside the cells of a sheet.
    pub cell: Option<CellPos>,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// Text with formatting of its own inside the cell; only the text is kept.
    RichText,
    /// A reading aid over the text, as Japanese workbooks have.
    PhoneticText,
    /// A date as text (`t="d"`) that is no date, kept as that text.
    DateText,
    /// An error this program doesn't know, kept as `#VALUE!`.
    UnknownError,
    /// The results of a what-if data table; they are kept as values.
    DataTable,
    /// A value in a format that this program doesn't know or Excel can't have; it is left unset.
    UnknownFormat,
    /// Cells that follow a named style such as Good. They keep its look, but no longer follow it.
    NamedStyle,
    /// Cells whose text was typed after an apostrophe; the text is kept.
    Apostrophe,
    /// A name that stands for a macro. Its formula, mostly `#REF!`, says nothing.
    MacroName,
    /// A link to a running program (DDE or OLE). Formulas that use it have only their saved result.
    ProgramLink,
    /// A formula whose area has cells of another one's area. Those cells keep their saved values.
    OverlappingArray,
    /// A total of a table column that this program doesn't know. The cell below keeps its formula.
    UnknownTotal,
}

#[derive(Debug, Default)]
pub(crate) struct Problems(Vec<Problem>);

impl Problems {
    #[cold]
    pub(crate) fn report(&mut self, kind: ProblemKind, cell: Option<CellPos>) {
        match self.0.iter_mut().find(|problem| problem.kind == kind) {
            Some(problem) => problem.count = problem.count.saturating_add(1),
            None => self.0.push(Problem {
                kind,
                cell,
                count: 1,
            }),
        }
    }

    /// Reports a value of a format that could not be read.
    pub(crate) fn known<T>(&mut self, value: Option<T>) -> Option<T> {
        if value.is_none() {
            self.report(ProblemKind::UnknownFormat, None);
        }

        value
    }

    pub(crate) fn as_slice(&self) -> &[Problem] {
        &self.0
    }
}
