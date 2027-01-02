//! What the store knows of a file's formulas before anybody has read them.

use std::collections::VecDeque;

use rustc_hash::FxHashMap;
use sheetwrite_document::{DocumentChanges, DocumentRefusal, FileProblems, ObjectType};

use super::called_functions::called_functions;
use super::unread_formulas::{Calculation, UnreadFormula, UnreadFormulas};
use super::{Block, LoadRefusal, SheetLoad};
use crate::calc::{is_external_sheet, lookup_func};
use crate::cells::encode_str_id;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::names::NamesByValues;
use crate::store::{CellSourceWrite, CellStore, WriteMode};
use crate::types::{CellKey, CellRange, FormulaEntry, KIND_EMPTY, KIND_FORMULA, KIND_STRING};

/// The sheets with formulas that nobody has read yet, and what came of the others.
#[derive(Debug, Default)]
pub(crate) struct WaitingFormulas {
    pub(crate) sheets: VecDeque<WaitingSheet>,
    /// As they were when the first formula was read.
    pub(crate) names: Option<NamesByValues>,
    /// Whether nobody has read the names of the document yet, which formulas can use.
    pub(crate) has_unread_names: bool,
    pub(crate) problems_of_names: FileProblems,
    pub(crate) problems: Vec<(SheetHandle, FileProblems)>,
}

#[derive(Debug)]
pub(crate) struct WaitingSheet {
    pub(crate) sheet: SheetHandle,
    pub(crate) formulas: UnreadFormulas,
    pub(crate) read_count: usize,
    pub(crate) groups: FxHashMap<u32, FirstOfGroup>,
}

/// The formula that the other cells of its group copy.
#[derive(Debug)]
pub(crate) struct FirstOfGroup {
    pub(crate) at: CellKey,
    pub(crate) text: String,
    pub(crate) calculation: Calculation,
    /// `None` for one that the engine can't calculate.
    pub(crate) entry: Option<FormulaEntry>,
}

/// What a formula cell gets in place of its saved result.
pub(crate) enum ReadCell {
    Formula(FormulaEntry),
    /// Without a saved result, nothing else of the formula would be left.
    Text(String),
}

impl WaitingFormulas {
    /// Those of a sheet of which only a part was read before.
    pub(crate) fn take_problems(&mut self, sheet: SheetHandle) -> Option<FileProblems> {
        let place = self.problems.iter().position(|(own, _)| *own == sheet)?;
        Some(self.problems.swap_remove(place).1)
    }
}

impl CellStore {
    /// Puts a whole sheet into one that holds nothing yet and is at least as large. `styles` has
    /// the store's style for each number that the cells carry. The formulas wait, and their cells
    /// show the saved results.
    pub(crate) fn store_sheet(
        &mut self,
        sheet: SheetHandle,
        cells: SheetLoad<impl Block>,
        mut formulas: UnreadFormulas,
        styles: &[u32],
    ) -> Result<(), LoadRefusal> {
        cells.attach(self, sheet, styles)?;
        if !formulas.formulas().is_empty() {
            formulas.sort();
            let waiting = self.waiting_formulas.get_or_insert_default();
            waiting.sheets.push_back(WaitingSheet {
                sheet,
                formulas,
                read_count: 0,
                groups: FxHashMap::default(),
            });
        }

        Ok(())
    }

    /// Counts the names of the document, which are formulas too.
    pub(crate) fn has_unread_formulas(&self) -> bool {
        let waiting = self.waiting_formulas.as_ref();
        waiting.is_some_and(|found| !found.sheets.is_empty() || found.has_unread_names)
    }

    /// Gives the store the document of a file, once its sheets are there and before their cells.
    /// No formula is read for it, so its names wait as well.
    pub(crate) fn open_document(
        &mut self,
        changes: DocumentChanges,
    ) -> Result<(), DocumentRefusal> {
        self.take_document(changes)?;
        self.read_all_tables();
        if self.document().objects().has(ObjectType::DefinedName) {
            let waiting = self.waiting_formulas.get_or_insert_default();
            waiting.has_unread_names = true;
        }
        Ok(())
    }

    /// Those of a sheet that wait. Some of them can be read already, but not calculated.
    pub(crate) fn unread_formulas_on(&self, sheet: SheetHandle) -> Option<&UnreadFormulas> {
        let mut sheets = self.waiting_formulas.as_ref()?.sheets.iter();
        Some(&sheets.find(|own| own.sheet == sheet)?.formulas)
    }

    /// Whether everything shows what a calculation would give now: no formula that waits changes
    /// by itself, lacks its result or fills other cells. The names of a document count as well;
    /// for those of a file, see [`Self::changes_by_itself`].
    #[must_use]
    pub fn saved_results_hold(&self) -> bool {
        let Some(waiting) = &self.waiting_formulas else {
            return true;
        };
        let can_use_names = waiting.has_unread_names && !waiting.sheets.is_empty();
        if can_use_names && self.names_change_by_themselves() {
            return false;
        }

        waiting.sheets.iter().all(|own| {
            let formulas = &own.formulas;
            let lacks_result = |formula: &UnreadFormula| {
                !formula.is_removed && !self.has_saved_result(own.sheet, formula.at)
            };
            !formulas.fills_more_cells()
                && !formulas.texts().any(|text| self.changes_by_itself(text))
                && !formulas.formulas().iter().any(lacks_result)
        })
    }

    /// Whether a formula calls a function that gives another result without an edit, such as
    /// `TODAY`, or one of the app that says so.
    #[must_use]
    pub fn changes_by_itself(&self, formula: &str) -> bool {
        called_functions(formula).any(|name| {
            let own = self.custom_functions.as_ref();
            lookup_func(name).map_or_else(
                || {
                    own.and_then(|functions| functions.get(&name.to_ascii_uppercase()))
                        .is_some_and(|function| function.volatile)
                },
                |function| function.changes_by_itself(),
            )
        })
    }

    /// The formulas of one sheet that couldn't be read, for a caller that tells them itself.
    pub(crate) fn take_formula_problems(&mut self, sheet: SheetHandle) -> FileProblems {
        let waiting = self.waiting_formulas.as_mut();
        let taken = waiting.and_then(|found| found.take_problems(sheet));
        taken.unwrap_or_else(|| FileProblems::on_sheet(&self.tabs.names()[sheet]))
    }

    pub(crate) fn has_saved_result(&self, sheet: SheetHandle, at: CellKey) -> bool {
        self.saved_result(sheet, at).0 != KIND_EMPTY
    }

    fn saved_result(&self, sheet: SheetHandle, (row, column): CellKey) -> (u8, u64) {
        let cells = &self.sheets[sheet].cells;
        cells.source_at(cells.index(usize_from_u32(row), usize_from_u32(column)))
    }

    /// Puts read formulas into cells that hold their saved results. The cells keep their formats.
    pub(crate) fn fill_formula_cells(
        &mut self,
        sheet: SheetHandle,
        read: Vec<(CellKey, ReadCell)>,
    ) {
        self.make_room_for_read_cells(&read);
        for (at, found) in read {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            let cells = &self.sheets[sheet].cells;
            let style = cells.style_at(cells.index(row, column));
            match found {
                ReadCell::Formula(entry) => {
                    let saved = self.saved_result(sheet, at);
                    self.load_formula(sheet, at, entry, saved, style);
                }
                ReadCell::Text(text) => {
                    let id = self.intern(&text);
                    self.load_value(sheet, at, (KIND_STRING, encode_str_id(id)), style);
                }
            }
        }
    }

    /// Shows the saved result until the calculation, and for a circular formula after it too, as
    /// Excel does.
    fn load_formula(
        &mut self,
        sheet: SheetHandle,
        at: CellKey,
        entry: FormulaEntry,
        saved: (u8, u64),
        style: u32,
    ) {
        let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
        let is_written = self.replace_cell_source(CellSourceWrite {
            sheet,
            row,
            column,
            kind: KIND_FORMULA,
            payload: 0,
            style,
            source: Some(entry),
            mode: WriteMode::Load,
        });
        if is_written && saved.0 != KIND_EMPTY {
            self.show_saved_value(sheet, (row, column), saved);
        }
    }

    pub(crate) fn load_value(
        &mut self,
        sheet: SheetHandle,
        at: CellKey,
        (kind, payload): (u8, u64),
        style: u32,
    ) {
        self.replace_cell_source(CellSourceWrite {
            sheet,
            row: usize_from_u32(at.0),
            column: usize_from_u32(at.1),
            kind,
            payload,
            style,
            source: None,
            mode: WriteMode::Load,
        });
    }

    /// Excel saves the cells of a linked workbook that the file's formulas read, but not the blank
    /// ones. So those are known to be blank, unlike the rest of a linked sheet.
    fn make_room_for_read_cells(&mut self, read: &[(CellKey, ReadCell)]) {
        let is_linked: Vec<bool> = SheetHandle::enumerate(self.sheets.iter())
            .map(|(sheet, _)| is_external_sheet(&self.tabs.names()[sheet]))
            .collect();
        if !is_linked.contains(&true) {
            return;
        }

        for (_, found) in read {
            let ReadCell::Formula(entry) = found else {
                continue;
            };
            let cells = entry.reads.cells.iter();
            let ranges = entry.reads.ranges.iter();
            let corners = cells
                .map(|cell| (cell.sheet, (cell.row, cell.column)))
                .chain(ranges.map(|range| (range.sheet, corner_to_hold(range))));
            for (sheet, (row, column)) in corners.filter(|(sheet, _)| is_linked[sheet.index()]) {
                // A cell too far away stays unknown.
                _ = self.grow_to_hold(sheet, (usize_from_u32(row), usize_from_u32(column)));
            }
        }
    }
}

/// A larger range gets room for its first cell only, and then ends with the saved cells.
const WHOLE_RANGE_CELLS_MAX: u64 = 100_000;

fn corner_to_hold(range: &CellRange) -> (u32, u32) {
    let rows = u64::from(range.row_end - range.row_start) + 1;
    let columns = u64::from(range.col_end - range.col_start) + 1;
    if rows * columns <= WHOLE_RANGE_CELLS_MAX {
        (range.row_end, range.col_end)
    } else {
        (range.row_start, range.col_start)
    }
}
