use sheetwrite_base::CellPos;

/// Something that was read but could not be kept as the file has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Problem {
    pub kind: ProblemKind,
    /// The first cell it was found in; `None` in the shared strings.
    pub cell: Option<CellPos>,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// Text with formatting of its own inside the cell; only the text is kept.
    RichText,
    /// A reading aid over the text, as Japanese workbooks have.
    PhoneticText,
    /// A date written as text (`t="d"`), which is kept as that text.
    DateText,
    /// An error this program doesn't know, kept as `#VALUE!`.
    UnknownError,
    /// The results of a what-if data table; they are kept as values.
    DataTable,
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

    pub(crate) fn as_slice(&self) -> &[Problem] {
        &self.0
    }
}
