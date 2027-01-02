//! The one way in for a workbook, from whatever source: pieces that an app gives, a file of our
//! own, or a store that somebody has filled.

use std::fmt;
use std::io::Cursor;

use sheetwrite_document::{
    change_problem, ArrivingCells, ChangeRefusal, DocumentChanges, DocumentHead, MadeBy,
    OpenResult, OpenStatus, Opening, Problem, ProblemCode, Problems,
};

use crate::families::{request, Module};
use crate::files::document::{DocumentReader, Limits, ReadOptions};
use crate::opening_document::{OpenedDocument, OpeningDocument};
use crate::store::objects::on_demand_code;
use crate::store::tables::WithoutTable;
use crate::store::CellStore;
use crate::workbook::Workbook;

/// Blank cells of a block count as well. As many as a file of Excel may have filled.
const CELLS_MAX: u32 = 25_000_000;

/// A workbook on its way in, before anybody can edit it. What it takes in is no step that
/// somebody could undo.
///
/// Each call of [`Self::advance`] does a small part, so that a page can show something between
/// them. The first thing that is wrong is kept and told there, and nobody gets half a workbook.
pub struct OpeningWorkbook {
    opening: Opening,
    state: State,
}

enum State {
    /// An app still gives them.
    Pieces(Box<Pieces>),
    File(Box<FileToRead>),
    Store(Box<FilledStore>),
    /// Everything was checked, and the cells go into the store.
    Storing(Box<OpeningDocument>),
    /// `None` once somebody has taken it.
    Opened(Option<Box<Workbook>>, OpenResult),
    Refused(Problems),
}

struct Pieces {
    store: CellStore,
    head: DocumentHead,
    cells: ArrivingCells,
    /// How many lists of objects have come.
    object_pieces: u32,
}

struct FileToRead {
    store: CellStore,
    reader: DocumentReader<Cursor<Vec<u8>>>,
}

struct FilledStore {
    store: CellStore,
    document: DocumentChanges,
}

impl OpeningWorkbook {
    /// For the cells and objects that [`Self::add_cells`] and [`Self::add_objects`] bring.
    /// `head` is a [`DocumentHead`] as JSON, and `store` holds nothing but the functions of the
    /// app.
    #[must_use]
    pub fn of_pieces(store: CellStore, head: &str, opening: Opening) -> Self {
        let read = DocumentHead::from_json(head, on_demand_code());
        let state = read.map(|document| {
            let cells = ArrivingCells::of(&document, CELLS_MAX);
            State::Pieces(Box::new(Pieces {
                store,
                head: document,
                cells,
                object_pieces: 0,
            }))
        });
        Self::from_first_step(state, opening)
    }

    /// For the bytes of a file of our own. `store` is as for [`Self::of_pieces`].
    #[must_use]
    pub fn of_file(store: CellStore, file: Vec<u8>, opening: Opening) -> Self {
        let options = ReadOptions {
            limits: Limits::default(),
            cells_max: CELLS_MAX,
            on_demand_code: on_demand_code(),
        };
        let read = DocumentReader::open(Cursor::new(file), options);
        let state = read.map(|reader| State::File(Box::new(FileToRead { store, reader })));
        Self::from_first_step(state, opening)
    }

    /// `store` holds the cells of all sheets already, with the numbers of their styles.
    /// `document` is what the file has besides them, such as the protection of a sheet.
    #[must_use]
    pub fn of_store(store: CellStore, document: DocumentChanges, opening: Opening) -> Self {
        Self {
            opening,
            state: State::Store(Box::new(FilledStore { store, document })),
        }
    }

    fn from_first_step(state: Result<State, Box<Problem>>, opening: Opening) -> Self {
        Self {
            opening,
            state: state.unwrap_or_else(|problem| State::refused(*problem)),
        }
    }

    /// Takes the cells of one block that the head lists, in any order. `first` is its first cell,
    /// such as `A2`, and `bytes` is a block as `packCellBlock` makes it.
    pub fn add_cells(&mut self, sheet_id: &str, first: &str, bytes: &[u8]) {
        self.add(|pieces| pieces.cells.add_written(sheet_id, first, bytes));
    }

    /// Takes one of the lists that the head counts as `objectPieces`, as JSON.
    pub fn add_objects(&mut self, objects: &str) {
        self.add(|pieces| {
            let place = pieces.object_pieces;
            pieces.object_pieces += 1;
            pieces.head.add_objects(objects, place, on_demand_code())
        });
    }

    /// After a fault, more pieces change nothing.
    fn add(&mut self, piece: impl FnOnce(&mut Pieces) -> Result<(), Box<Problem>>) {
        let added = match &mut self.state {
            State::Refused(_) => return,
            State::Pieces(pieces) => piece(pieces),
            State::File(_) | State::Store(_) | State::Storing(_) | State::Opened(..) => {
                let message = "No more cells or objects can come after the first step.";
                Err(invalid(message))
            }
        };
        if let Err(problem) = added {
            self.state = State::refused(*problem);
        }
    }

    /// Does the next part of the work. Once nothing is left, each call gives the same answer.
    pub fn advance(&mut self) -> OpenResult {
        let state = std::mem::replace(&mut self.state, State::Refused(Problems::new()));
        let next = self.step(state);
        self.state = next.unwrap_or_else(|problem| State::refused(*problem));

        match &self.state {
            State::Opened(_, answer) => answer.clone(),
            State::Refused(problems) => OpenResult::refused(problems.clone()),
            State::Pieces(_) | State::File(_) | State::Store(_) | State::Storing(_) => {
                OpenResult::unfinished()
            }
        }
    }

    fn step(&self, state: State) -> Result<State, Box<Problem>> {
        match state {
            State::Pieces(pieces) => pieces.check().map(State::storing),
            State::File(mut file) => {
                if file.reader.read_next()? {
                    return Ok(State::File(file));
                }
                let read = file.reader.finish()?;
                OpeningDocument::new(file.store, read.head, read.cells).map(State::storing)
            }
            State::Store(filled) => self.take_store(*filled),
            State::Storing(mut document) => {
                if document.store_next()? {
                    return Ok(State::Storing(document));
                }
                document.finish(self.opening).map(State::opened)
            }
            done @ (State::Opened(..) | State::Refused(_)) => Ok(done),
        }
    }

    fn take_store(&self, filled: FilledStore) -> Result<State, Box<Problem>> {
        let FilledStore {
            mut store,
            document,
        } = filled;
        store
            .change_document(document, MadeBy::ThisPerson, WithoutTable::ItsCells)
            .map_err(|refusal| Box::new(change_problem(ChangeRefusal::Document(refusal))))?;

        let saved_results_hold = store.saved_results_hold();
        let sheets = store.opened_sheets();
        Ok(State::opened(OpenedDocument {
            workbook: Workbook::new(store, self.opening),
            problems: Problems::new(),
            saved_results_hold,
            sheets,
        }))
    }

    /// The workbook, once: `None` before it is opened, after a refusal and the second time.
    pub fn take(&mut self) -> Option<Workbook> {
        let State::Opened(workbook, _) = &mut self.state else {
            return None;
        };
        workbook.take().map(|boxed| *boxed)
    }
}

impl State {
    fn refused(problem: Problem) -> Self {
        if problem.code == ProblemCode::CodeNotLoaded {
            // The loader fetches the code after this call, and the same bytes can come again.
            request(Module::Objects);
        }
        Self::Refused(vec![problem])
    }

    fn storing(document: OpeningDocument) -> Self {
        Self::Storing(Box::new(document))
    }

    fn opened(document: OpenedDocument) -> Self {
        let answer = OpenResult {
            status: OpenStatus::Opened,
            version: Some(document.workbook.version()),
            saved_results_hold: document.saved_results_hold,
            sheets: document.sheets,
            problems: document.problems,
        };
        Self::Opened(Some(Box::new(document.workbook)), answer)
    }

    const fn name(&self) -> &'static str {
        match self {
            Self::Pieces(_) => "pieces",
            Self::File(_) => "file",
            Self::Store(_) => "store",
            Self::Storing(_) => "storing",
            Self::Opened(..) => "opened",
            Self::Refused(_) => "refused",
        }
    }
}

impl Pieces {
    /// Nothing is stored before all of them are there and fit together.
    fn check(self) -> Result<OpeningDocument, Box<Problem>> {
        let expected = self.head.object_pieces.unwrap_or(0);
        if self.object_pieces != expected {
            let came = self.object_pieces;
            return Err(invalid(format!(
                "The head counts {expected} lists of objects, and {came} came."
            )));
        }
        self.head.check_objects()?;
        OpeningDocument::new(self.store, self.head, self.cells.finish()?)
    }
}

/// A summary: it holds whole workbooks.
impl fmt::Debug for OpeningWorkbook {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpeningWorkbook")
            .field("state", &self.state.name())
            .finish_non_exhaustive()
    }
}

fn invalid(message: impl Into<String>) -> Box<Problem> {
    Box::new(Problem::new(ProblemCode::InvalidDocument, message.into()))
}
