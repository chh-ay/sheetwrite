//! A small workbook that answers the planner's questions.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::{partly_edited_array, Area, CellPos, Col, Row};

use super::super::{cells_of, offset_in};
use crate::cell_block::{BlockCell, BlockSize, CellBlock};
use crate::change::SheetArea;
use crate::edits::apply::{apply_edits, EditOptions, OnRefusedCell};
use crate::edits::edit::edits_from_json;
use crate::edits::result::EditResult;
use crate::edits::workbook::{
    CalculatedCells, CellStep, EditableWorkbook, EditedSheet, EditedWorkbook, NoRoom,
};
use crate::ids::{ObjectId, SheetId};
use crate::protected_range::ProtectedRange;
use crate::record::from_json;

pub(super) const ROW_COUNT: u32 = 8;
pub(super) const COLUMN_COUNT: u32 = 6;

/// Sheet, row and column.
pub(super) type Place = (String, u32, u32);

/// What a cell holds, as text. A blank cell isn't in the list.
pub(super) type Cells = BTreeMap<Place, String>;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Model {
    pub(super) cells: Cells,
    pub(super) not_loaded: BTreeSet<Place>,
    pub(super) undo: Vec<Cells>,
    pub(super) revision: u32,
    pub(super) protected: Vec<ProtectedRange>,
    pub(super) pivot: Option<Area>,
    pub(super) spill: Option<Area>,
    pub(super) array: Option<Area>,
    pub(super) unsaved_cells_max: usize,
    pub(super) has_memory: bool,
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
            array: None,
            unsaved_cells_max: 1_000,
            has_memory: true,
        }
    }
}

pub(super) fn position(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

pub(super) fn place(sheet_id: &SheetId, at: CellPos) -> Place {
    (sheet_id.as_str().to_owned(), at.row.index(), at.col.index())
}

pub(super) fn text_of(cell: BlockCell<'_>) -> Option<String> {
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
pub(super) type Content = (Place, Option<String>);

pub(super) fn block_cells(area: &SheetArea, block: &CellBlock) -> Vec<Content> {
    let content = block.content().unwrap();

    Model::places(area)
        .map(|(place, at)| {
            let cell = content.cell(offset_in(area.area, at)).unwrap();
            (place, text_of(cell))
        })
        .collect()
}

impl Model {
    pub(super) fn places(area: &SheetArea) -> impl Iterator<Item = (Place, CellPos)> + '_ {
        cells_of(area.area).map(|at| (place(&area.sheet_id, at), at))
    }

    pub(super) fn with(mut self, sheet: &str, at: (u32, u32), content: &str) -> Self {
        let held = (sheet.to_owned(), at.0, at.1);
        self.cells.insert(held, content.to_owned());
        self
    }

    pub(super) fn protect(mut self, json: &str) -> Self {
        self.protected.push(from_json(json).unwrap());
        self
    }

    pub(super) fn make(&mut self, step: CellStep) {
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

    pub(super) fn is_closed(&self, at: CellPos) -> bool {
        let areas = self
            .protected
            .iter()
            .flat_map(|range| range.areas.as_slice());
        areas.copied().any(|area| area.contains(at))
    }

    pub(super) fn apply_json(&mut self, edits: &str, options: &EditOptions) -> EditResult {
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

        if let Some(area) = partly_edited_array(self.array, areas) {
            return Some(CalculatedCells::Array { area });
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
    fn apply(&mut self, steps: Vec<CellStep>) -> Result<(), NoRoom> {
        if !self.has_memory {
            return Err(NoRoom::Memory);
        }

        self.undo.push(self.cells.clone());
        self.revision += 1;
        for step in steps {
            self.make(step);
        }

        Ok(())
    }
}

pub(super) fn skipping() -> EditOptions {
    EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    }
}

pub(super) const TOTALS: &str =
    r#"{"id":"r1","areas":["B2:C2","B4"],"label":"Totals","permission":"finance"}"#;

pub(super) fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(position(first.0, first.1), position(last.0, last.1))
}

pub(super) fn write(target: &str, values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"{target}","values":{values}}}"#)
}

pub(super) fn clear(target: &str) -> String {
    format!(r#"{{"action":"clearCells","target":"{target}"}}"#)
}
