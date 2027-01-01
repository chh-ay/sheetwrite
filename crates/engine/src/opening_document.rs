//! A document on its way into a store, one block of cells after the other, so that a page can show
//! something between them.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;

use sheetwrite_base::CellPos;
use sheetwrite_document::{
    change_problem, CellBlock, ChangeRefusal, DocumentHead, MadeBy, Problem, ProblemCode, Problems,
    SheetCells, SheetHead, SheetId, SheetName, SheetVisibility, TabChange,
};

use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::sheet_size::{SheetSize, PLACES_MAX};
use crate::store::bulk_load::{LoadRefusal, PlacedCells, SheetLoad, UnreadFormulas};
use crate::store::CellStore;
use crate::workbook::Workbook;

/// Everything about the document is checked before its first cell is stored. Dropping this leaves
/// no workbook behind.
pub struct OpeningDocument {
    store: CellStore,
    /// The store's style for each style number of the blocks.
    styles: Vec<u32>,
    waiting: VecDeque<SheetToFill>,
    sheets: Vec<OpenedSheet>,
    problems: Problems,
}

#[derive(Debug)]
pub struct OpenedDocument {
    pub workbook: Workbook,
    /// What the document had and the workbook hasn't.
    pub problems: Problems,
    /// Whether the cells show what a calculation would give now.
    pub saved_results_hold: bool,
    /// In the order of their tabs.
    pub sheets: Vec<OpenedSheet>,
}

#[derive(Debug)]
pub struct OpenedSheet {
    pub sheet_id: SheetId,
    pub name: SheetName,
    /// See [`SheetCells::last_cell`].
    pub last_cell: Option<CellPos>,
}

struct SheetToFill {
    handle: SheetHandle,
    name: SheetName,
    blocks: std::vec::IntoIter<(CellPos, CellBlock)>,
    load: SheetLoad<PlacedCells>,
    formulas: UnreadFormulas,
    /// The first and the last row of each run.
    hidden_rows: Vec<[u32; 2]>,
}

impl OpeningDocument {
    /// `store` holds nothing but the functions of the app. `cells` has the cells of each sheet of
    /// `head`, in the same order.
    ///
    /// # Errors
    ///
    /// Why this document can't be a workbook here.
    pub fn new(
        mut store: CellStore,
        mut head: DocumentHead,
        cells: Vec<SheetCells>,
    ) -> Result<Self, Box<Problem>> {
        let mut with_rows_to_come = head.sheets.0.iter();
        if let Some(sheet) = with_rows_to_come.find(|sheet| !sheet.rows_to_come.0.is_empty()) {
            let name = sheet.name.as_str();
            let message = format!("The sheet {name} has rows to come, which can't be opened yet.");
            return Err(Box::new(Problem::new(
                ProblemCode::InvalidDocument,
                message,
            )));
        }

        let mut problems = head.leave_out_without_target();
        let filtered = head.sheets.0.iter().filter(|own| own.has_active_filter());
        problems.extend(filtered.map(|own| rows_hidden_by_filter(&own.name)));
        let (styles, ids) = head.take_styles();
        store.styles = styles;
        let calculation = head.settings.calculation;
        store.set_iterative_calculation(
            calculation.iterates,
            calculation.iterations_max.get(),
            calculation.change_max.get(),
        );

        let mut waiting = VecDeque::with_capacity(cells.len());
        let mut sheets = Vec::with_capacity(cells.len());
        for (sheet, own) in head.sheets.0.iter().zip(cells) {
            sheets.push(OpenedSheet {
                sheet_id: sheet.sheet_id.clone(),
                name: sheet.name.clone(),
                last_cell: own.last_cell,
            });
            waiting.push_back(SheetToFill::new(&mut store, sheet, own)?);
        }

        let mut changes = head.take_changes();
        // The store has added them already, each of them visible.
        changes.tabs = changes.tabs.into_iter().filter_map(hidden_again).collect();
        store
            .change_document(changes, MadeBy::ThisPerson)
            .map_err(|refusal| Box::new(change_problem(ChangeRefusal::Document(refusal))))?;
        store.document_names_wait();

        Ok(Self {
            store,
            styles: ids.into_iter().map(|id| id.number()).collect(),
            waiting,
            sheets,
            problems,
        })
    }

    /// Takes one more block, or ends a sheet. Returns whether others are left.
    ///
    /// # Errors
    ///
    /// When the memory isn't enough.
    pub fn store_next(&mut self) -> Result<bool, Box<Problem>> {
        let Some(mut sheet) = self.waiting.pop_front() else {
            return Ok(false);
        };
        if let Some((first, block)) = sheet.blocks.next() {
            let at = (first.row.index(), first.col.index());
            let placed = sheet.load.place_block(at, &block, &mut sheet.formulas);
            placed.map_err(|refusal| refused(&sheet.name, refusal))?;
            self.waiting.push_front(sheet);
            return Ok(true);
        }

        let store = &mut self.store;
        store
            .store_sheet(sheet.handle, sheet.load, sheet.formulas, &self.styles)
            .map_err(|refusal| refused(&sheet.name, refusal))?;
        let hidden_rows = sheet.hidden_rows.as_flattened();
        store.set_row_visibility(sheet.handle.raw(), hidden_rows, None);
        Ok(!self.waiting.is_empty())
    }

    /// Stores what is left. No formula is read for it.
    ///
    /// # Errors
    ///
    /// As [`Self::store_next`].
    pub fn finish(mut self) -> Result<OpenedDocument, Box<Problem>> {
        while self.store_next()? {}
        Ok(OpenedDocument {
            saved_results_hold: self.store.saved_results_hold(),
            workbook: Workbook::new(self.store),
            problems: self.problems,
            sheets: self.sheets,
        })
    }
}

impl std::fmt::Debug for OpeningDocument {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OpeningDocument")
            .field("sheets", &self.sheets)
            .field("waiting_sheets", &self.waiting.len())
            .finish_non_exhaustive()
    }
}

impl SheetToFill {
    /// Adds the sheet to the store, without its cells.
    fn new(
        store: &mut CellStore,
        sheet: &SheetHead,
        cells: SheetCells,
    ) -> Result<Self, Box<Problem>> {
        let size = size_of(sheet, cells.last_cell)?;
        let counts = cells.blocks.iter().map(|(_, block)| block.size());
        let in_blocks = counts.map(|own| usize_from_u32(own.rows.get() * own.columns.get()));
        let filled = match sheet.filled_cells {
            Some(count) => usize_from_u32(count),
            None => in_blocks.sum(),
        };
        let handle = store
            .add_sheet_for(size.columns, size.rows, Some(filled))
            .map_err(|_reason| refused(&sheet.name, LoadRefusal::OutOfMemory))?;
        let is_named =
            store.set_sheet_name(handle.raw(), sheet.sheet_id.as_str(), sheet.name.as_str());
        assert!(is_named, "the head was read, so its sheets fit together");

        Ok(Self {
            handle,
            name: sheet.name.clone(),
            blocks: cells.blocks.into_iter(),
            load: SheetLoad::new(PLACES_MAX),
            formulas: UnreadFormulas::default(),
            hidden_rows: sheet.hidden_rows(),
        })
    }
}

/// Settings and objects get room too, unless they lie so far out that the sheet would be too large.
fn size_of(sheet: &SheetHead, last_cell: Option<CellPos>) -> Result<SheetSize, Box<Problem>> {
    let mut of_cells = SheetSize::ONE_CELL;
    if let Some(last) = last_cell {
        of_cells.reach(last.row.index(), last.col.index());
    }
    if of_cells.cells() > PLACES_MAX {
        let rows_that_fit = PLACES_MAX.div_euclid(of_cells.columns);
        let refusal = LoadRefusal::TooManyCells { rows_that_fit };
        return Err(refused(&sheet.name, refusal));
    }

    let mut with_settings = of_cells;
    let named = sheet.last_named_cell();
    with_settings.reach(named.row.index(), named.col.index());
    Ok(if with_settings.cells() > PLACES_MAX {
        of_cells
    } else {
        with_settings
    })
}

fn hidden_again(change: TabChange) -> Option<TabChange> {
    let TabChange::Add { tab, .. } = change else {
        return None;
    };
    (tab.visibility != SheetVisibility::Visible).then_some(TabChange::Show {
        sheet_id: tab.sheet_id,
        visibility: tab.visibility,
    })
}

/// The document doesn't say yet which of its hidden rows a filter has hidden.
fn rows_hidden_by_filter(sheet: &SheetName) -> Problem {
    let message = format!(
        "Rows that a filter hides on the sheet {} count as hidden by hand, so SUBTOTAL can show \
         another result.",
        sheet.as_str()
    );
    Problem::new(ProblemCode::HiddenRowsNotRead, message)
}

#[cold]
fn refused(sheet: &SheetName, refusal: LoadRefusal) -> Box<Problem> {
    let name = sheet.as_str();
    let reason = match refusal {
        LoadRefusal::TooManyCells { .. } => {
            "has cells so far down and so far to the right at once that it can't be opened"
                .to_owned()
        }
        LoadRefusal::OutOfMemory => "needs more memory than there is".to_owned(),
        LoadRefusal::LostCells { read, stored } => {
            format!("has {read} cells, but {stored} were stored, which is a fault of Sheetwrite")
        }
    };
    let message = format!("The sheet {name} {reason}.");
    Box::new(Problem::new(ProblemCode::FileTooLarge, message))
}
