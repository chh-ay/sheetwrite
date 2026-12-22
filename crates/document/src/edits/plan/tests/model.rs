//! A small workbook that answers the planner's questions.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::{Area, CellError, CellPos, Col, Row};

use super::super::{cells_of, offset_in};
use crate::cell_block::{BlockCell, BlockSize, CellBlock};
use crate::edits::apply::{apply_edits, EditOptions, OnRefusedCell, Permissions};
use crate::edits::edit::edits_from_json;
use crate::edits::result::EditResult;
use crate::edits::workbook::{
    CalculatedCells, CellStep, EditableWorkbook, EditedSheet, EditedWorkbook, LockState, NoRoom,
    UndoList,
};
use crate::formula::a1_text::A1Text;
use crate::formula::{EndFromCell, Formula, FormulaReferences};
use crate::ids::{ObjectId, SheetId};
use crate::protected_range::ProtectedRange;
use crate::record::from_json;
use crate::sheet_area::SheetArea;

/// A lock that names a range and still depends on the row it is in.
pub(in crate::edits) const READS_BY_ROW: &str = "=INDEX($A:$A,ROW())=1";

/// A lock for ranges that start in the first row.
pub(in crate::edits) const READS_THE_NEXT_ROW: &str = "=$A2=1";

pub(in crate::edits) const ROW_COUNT: u32 = 8;
pub(in crate::edits) const COLUMN_COUNT: u32 = 6;

/// Sheet, row and column.
pub(in crate::edits) type Place = (String, u32, u32);

/// What a cell holds, as text. A blank cell isn't in the list.
pub(in crate::edits) type Cells = BTreeMap<Place, String>;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::edits) struct Model {
    pub(in crate::edits) cells: Cells,
    pub(in crate::edits) not_loaded: BTreeSet<Place>,
    pub(in crate::edits) undo: Vec<Cells>,
    pub(in crate::edits) revision: u32,
    pub(in crate::edits) protected: Vec<ProtectedRange>,
    pub(in crate::edits) pivot: Option<Area>,
    pub(in crate::edits) spill: Option<Area>,
    pub(in crate::edits) unsaved_cells_max: usize,
    pub(in crate::edits) has_memory: bool,
    pub(in crate::edits) permissions: Permissions,
    /// Whether locks are asked once for each row.
    pub(in crate::edits) knows_same_rows: bool,
    /// Only so many cells get an answer about their lock.
    pub(in crate::edits) lock_answer_count_max: usize,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            cells: Cells::new(),
            not_loaded: BTreeSet::new(),
            undo: Vec::new(),
            revision: 7,
            protected: Vec::new(),
            pivot: None,
            spill: None,
            unsaved_cells_max: 1_000,
            has_memory: true,
            permissions: Permissions::new(Vec::new()).unwrap(),
            knows_same_rows: true,
            lock_answer_count_max: usize::MAX,
        }
    }
}

pub(in crate::edits) fn position(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

pub(in crate::edits) fn place(sheet_id: &SheetId, at: CellPos) -> Place {
    (sheet_id.as_str().to_owned(), at.row.index(), at.col.index())
}

pub(in crate::edits) fn text_of(cell: BlockCell<'_>) -> Option<String> {
    match cell {
        BlockCell::Blank => None,
        BlockCell::Formula(formula) => Some(formula.text().to_owned()),
        BlockCell::Number(_)
        | BlockCell::Text(_)
        | BlockCell::Bool(_)
        | BlockCell::Error(_)
        | BlockCell::NotLoaded => Some(format!("{cell:?}")),
    }
}

/// `None` for a blank cell.
pub(in crate::edits) type Content = (Place, Option<String>);

pub(in crate::edits) fn block_cells(area: &SheetArea, block: &CellBlock) -> Vec<Content> {
    let content = block.content().unwrap();

    Model::places(area)
        .map(|(place, at)| {
            let cell = content.cell(offset_in(area.area, at)).unwrap();
            (place, text_of(cell))
        })
        .collect()
}

impl Model {
    /// Understands one comparison with what a cell holds, such as `=$F2=1`.
    pub(in crate::edits) fn lock_state(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        at: CellPos,
    ) -> LockState {
        let references = self.formula_references().references_from(lock, written_at);
        let read = references[0].seen_from(at).area().unwrap().first();
        let read_place = place(sheet_id, read);
        if self.not_loaded.contains(&read_place) {
            return LockState::NotLoaded;
        }

        let wanted = lock.as_str().rsplit('=').next().unwrap();
        let held = self.cells.get(&read_place).map(String::as_str);
        match held {
            Some("Error(Na)") => LockState::Error(CellError::Na),
            Some(text) if text.starts_with("Text(") => LockState::Text,
            Some(number) if number == format!("Number({wanted}.0)") => LockState::Locked,
            _ => LockState::Open,
        }
    }

    pub(in crate::edits) fn places(
        area: &SheetArea,
    ) -> impl Iterator<Item = (Place, CellPos)> + '_ {
        cells_of(area.area).map(|at| (place(&area.sheet_id, at), at))
    }

    pub(in crate::edits) fn with(mut self, sheet: &str, at: (u32, u32), content: &str) -> Self {
        let held = (sheet.to_owned(), at.0, at.1);
        self.cells.insert(held, content.to_owned());
        self
    }

    pub(in crate::edits) fn protect(mut self, json: &str) -> Self {
        self.protected.push(from_json(json).unwrap());
        self
    }

    pub(in crate::edits) fn make(&mut self, step: CellStep) {
        let contents = match step {
            CellStep::Write { area, block } => block_cells(&area, &block),
            CellStep::Clear(area) => Self::places(&area)
                .map(|(place, _)| (place, None))
                .collect(),
        };

        for (place, content) in contents {
            self.not_loaded.remove(&place);
            match content {
                Some(held) => self.cells.insert(place, held),
                None => self.cells.remove(&place),
            };
        }
    }

    /// Whether a protected range closes the cell of the sheet `s1`, with the cells
    /// as they are.
    pub(in crate::edits) fn is_closed(&self, at: CellPos) -> bool {
        let sheet_id = SheetId::new("s1").unwrap();
        let mut own = self.protected.iter().filter(|range| {
            let areas = range.areas.as_slice().iter();
            areas.copied().any(|area| area.contains(at))
        });

        own.any(|range| match &range.locked_when {
            None => true,
            Some(lock) if lock.as_str() == READS_BY_ROW => true,
            Some(lock)
                if lock.as_str() == READS_THE_NEXT_ROW
                    && range.areas.first_cell().row.index() == 0 =>
            {
                true
            }
            Some(lock) => {
                let written_at = range.areas.first_cell();
                self.lock_state(&sheet_id, lock, written_at, at) != LockState::Open
            }
        })
    }

    pub(in crate::edits) fn apply_json(
        &mut self,
        edits: &str,
        options: &EditOptions,
    ) -> EditResult {
        apply_edits(edits_from_json(edits).unwrap(), self, options)
    }
}

impl EditedWorkbook for Model {
    fn local_revision(&self) -> u32 {
        self.revision
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        let (id, name) = match typed_name.to_lowercase().as_str() {
            "data" => ("s1", "Data"),
            "other" => ("s2", "Other"),
            _ => return None,
        };

        Some(EditedSheet {
            sheet_id: SheetId::new(id).unwrap(),
            name: name.to_owned(),
            size: BlockSize::new(ROW_COUNT, COLUMN_COUNT).unwrap(),
        })
    }

    fn protected_ranges(&self, sheet_id: &SheetId) -> Vec<&ProtectedRange> {
        let is_here = sheet_id.as_str() == "s1";
        self.protected.iter().filter(|_| is_here).collect()
    }

    fn permissions(&self) -> &Permissions {
        &self.permissions
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        &A1Text
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        let text = formula.as_str();
        let reads_nothing = self
            .formula_references()
            .references_from(formula, CellPos::A1)
            .is_empty();

        !reads_nothing
            && !["[", "ROW(", "INDIRECT("]
                .iter()
                .any(|part| text.contains(part))
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        let references = self
            .formula_references()
            .references_from(formula, CellPos::A1);
        let is_fixed = |end: EndFromCell| end.distance().is_none();

        self.knows_same_rows
            && references
                .iter()
                .all(|one| one.columns.into_iter().all(is_fixed))
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState> {
        cells_of(area)
            .map(|at| self.lock_state(sheet_id, lock, written_at, at))
            .take(self.lock_answer_count_max)
            .collect()
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        if sheet_id.as_str() != "s1" {
            return None;
        }

        let is_hit = |cells: &Area| areas.iter().any(|area| cells.intersects(*area));
        if let Some(pivot) = self.pivot.filter(is_hit) {
            let id = ObjectId::new("p1").unwrap();
            return Some(CalculatedCells::Pivot { id, area: pivot });
        }

        let has_formula = |spill: &Area| areas.iter().any(|area| area.contains(spill.first()));
        let spill = self.spill.filter(is_hit).filter(|_| is_clear)?;
        (!has_formula(&spill)).then_some(CalculatedCells::Spill { area: spill })
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        Self::places(area)
            .find(|(place, _)| self.not_loaded.contains(place))
            .map(|(_, at)| Area::new(at, at))
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        block_cells(area, block)
            .into_iter()
            .all(|(place, content)| {
                !self.not_loaded.contains(&place) && self.cells.get(&place) == content.as_ref()
            })
    }

    fn is_blank(&self, area: &SheetArea) -> bool {
        Self::places(area)
            .all(|(place, _)| !self.not_loaded.contains(&place) && !self.cells.contains_key(&place))
    }

    /// `=@` stands for a formula with references: it says how far it moved.
    fn formula_at<'t>(
        &self,
        _sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Result<Cow<'t, str>, String> {
        if text == "=(" {
            return Err("The formula ends too early.".to_owned());
        }
        if text != "=@" || written_at == at {
            return Ok(Cow::Borrowed(text));
        }

        let rows = at.row.index() - written_at.row.index();
        let columns = at.col.index() - written_at.col.index();
        Ok(Cow::Owned(format!("=@+{rows},{columns}")))
    }

    fn check_room(&self, steps: &[CellStep]) -> Result<(), NoRoom> {
        let changed: BTreeSet<Place> = steps
            .iter()
            .map(CellStep::area)
            .flat_map(Self::places)
            .map(|(place, _)| place)
            .collect();
        let count_max = self.unsaved_cells_max;

        if changed.len() > count_max {
            Err(NoRoom::UnsavedCells { count_max })
        } else {
            Ok(())
        }
    }
}

impl EditableWorkbook for Model {
    fn apply(&mut self, steps: Vec<CellStep>, undo_list: UndoList) -> Result<(), NoRoom> {
        if !self.has_memory {
            return Err(NoRoom::Memory);
        }

        if undo_list == UndoList::Added {
            self.undo.push(self.cells.clone());
        }
        self.revision += 1;
        for step in steps {
            self.make(step);
        }

        Ok(())
    }
}

pub(in crate::edits) fn skipping() -> EditOptions {
    EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    }
}

pub(in crate::edits) const TOTALS: &str =
    r#"{"id":"r1","areas":["B2:C2","B4"],"label":"Totals","permission":"finance"}"#;

pub(in crate::edits) fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(position(first.0, first.1), position(last.0, last.1))
}

pub(in crate::edits) fn write(target: &str, values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"{target}","values":{values}}}"#)
}

pub(in crate::edits) fn clear(target: &str) -> String {
    format!(r#"{{"action":"clearCells","target":"{target}"}}"#)
}
