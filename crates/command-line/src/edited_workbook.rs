//! What planning edits asks of a workbook file, and how the file takes the edits in.

use std::borrow::Cow;

use sheetwrite_base::{Area, Axis, CellPos};
use sheetwrite_document::{
    BlockCell, BlockSize, CalculatedCells, CellBlock, CellStep, EditableWorkbook, EditedSheet,
    EditedWorkbook, NoRoom, ProtectedRange, SheetArea, SheetId,
};
use sheetwrite_engine::check_formula_syntax;

use crate::formula_text::moved_formula;
use crate::workbook_file::{moved, offsets_of, FileSheet, WorkbookFile};

/// The file has no ids that last, so a sheet's place in the list serves as one.
const ID_START: &str = "sheet-";

fn index_of_id(id: &SheetId) -> Option<usize> {
    id.as_str().strip_prefix(ID_START)?.parse().ok()
}

impl WorkbookFile {
    fn sheet_with_id(&self, id: &SheetId) -> Option<&FileSheet> {
        self.sheets.get(index_of_id(id)?)
    }

    fn sheet_with_id_mut(&mut self, id: &SheetId) -> Option<&mut FileSheet> {
        self.sheets.get_mut(index_of_id(id)?)
    }
}

/// Whether the areas together hold every cell of `whole`.
fn is_covered(whole: Area, areas: &[Area]) -> bool {
    let mut left = vec![whole];
    for area in areas {
        left = left
            .into_iter()
            .flat_map(|part| part.without(*area))
            .collect();
    }

    left.is_empty()
}

impl EditedWorkbook for WorkbookFile {
    fn local_revision(&self) -> u32 {
        0
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        let index = self.sheet_indexes().index_of_name(typed_name)?;
        Some(EditedSheet {
            sheet_id: SheetId::new(&format!("{ID_START}{index}"))?,
            name: self.sheets.get(index)?.name.clone(),
            size: BlockSize::new(Axis::Row.length(), Axis::Column.length())?,
        })
    }

    /// The reader doesn't give them yet; `edit` refuses a protected sheet as a whole.
    fn protected_ranges(&self, _sheet_id: &SheetId) -> Vec<&ProtectedRange> {
        Vec::new()
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        let filled_areas = &self.sheet_with_id(sheet_id)?.filled_areas;
        let fixed = filled_areas.iter().find(|filled| {
            let may_change = if filled.is_old_array {
                is_covered(filled.area, areas)
            } else {
                let first = filled.area.first();
                !is_clear || areas.iter().any(|area| area.contains(first))
            };
            let is_hit = areas.iter().any(|area| area.intersects(filled.area));
            is_hit && !may_change
        })?;

        Some(CalculatedCells::Spill { area: fixed.area })
    }

    fn cells_not_loaded(&self, _area: &SheetArea) -> Option<Area> {
        None
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        let (Some(sheet), Some(content)) = (self.sheet_with_id(&area.sheet_id), block.content())
        else {
            return false;
        };

        offsets_of(block).all(|offset| {
            let at = moved(area.area.first(), offset.row, offset.column);
            let written = content.cell(offset).unwrap_or(BlockCell::Blank);
            at.is_some_and(|place| sheet.cell(place).same_source(&written))
        })
    }

    fn is_blank(&self, area: &SheetArea) -> bool {
        self.sheet_with_id(&area.sheet_id)
            .is_none_or(|sheet| !sheet.cells().any(|(at, _)| area.area.contains(at)))
    }

    fn formula_at<'t>(
        &self,
        _sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Result<Cow<'t, str>, String> {
        if let Some(fault) = check_formula_syntax(text) {
            return Err(fault.message());
        }

        if written_at == at {
            Ok(Cow::Borrowed(text))
        } else {
            Ok(Cow::Owned(moved_formula(text, written_at, at)))
        }
    }

    fn check_room(&self, _steps: &[CellStep]) -> Result<(), NoRoom> {
        Ok(())
    }
}

impl EditableWorkbook for WorkbookFile {
    fn apply(&mut self, steps: Vec<CellStep>) -> Result<(), NoRoom> {
        for step in steps {
            let id = step.area().sheet_id.clone();
            if let Some(sheet) = self.sheet_with_id_mut(&id) {
                sheet.change(step);
            }
        }

        Ok(())
    }
}
