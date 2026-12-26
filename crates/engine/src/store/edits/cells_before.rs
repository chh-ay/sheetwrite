use std::collections::hash_map::Entry;

use rustc_hash::FxHashMap;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::value::CellError;
use sheetwrite_document::cells::BlockError;
use sheetwrite_document::cells::BlockParts;
use sheetwrite_document::cells::BlockSize;
use sheetwrite_document::cells::CellBlock;
use sheetwrite_document::cells::CellBlockBuilder;
use sheetwrite_document::cells::CellOffset;
use sheetwrite_document::cells::CellSource;
use sheetwrite_document::cells::NewFormula;
use sheetwrite_document::cells::TextId;
use sheetwrite_document::edit::ScatteredCells;
use sheetwrite_document::style::StyleRuns;

use super::held_cells::{cells_of, Place};
use crate::convert::usize_from_u32;
use crate::formula::WrittenNames;
use crate::sheet::cells::payload_num;
use crate::sheet::cells::payload_str_id;
use crate::sheet::sheet_handle::SheetHandle;
use crate::sheet::{formula_error_at, SheetData};
use crate::store::CellStore;
use crate::value::types::string_from_pool_ref;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_EMPTY;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_FORMULA;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;

struct BlockBefore<'n> {
    block: CellBlockBuilder,
    known_texts: FxHashMap<u32, TextId>,
    names: &'n WrittenNames<'n>,
}

/// An undo touches only the parts that a change writes: someone may have changed the others since.
pub(super) fn parts_of(block: &CellBlock) -> BlockParts {
    match (block.content().is_some(), block.styles().is_some()) {
        (_, false) => BlockParts::Content,
        (false, true) => BlockParts::Styles,
        (true, true) => BlockParts::ContentAndStyles,
    }
}

impl CellStore {
    pub(in crate::store) fn block_before(
        &self,
        sheet: SheetHandle,
        area: Area,
        parts: BlockParts,
    ) -> Result<CellBlock, BlockError> {
        let (first, last) = (area.first(), area.last());
        let (first_row, first_column) = (first.row.index(), first.col.index());
        let size = BlockSize::new(
            last.row.index() - first_row + 1,
            last.col.index() - first_column + 1,
        );
        let places = cells_of(area).map(|(row, column)| {
            let offset = CellOffset {
                row: row - first_row,
                column: column - first_column,
            };
            (offset, (row, column))
        });

        self.read_cells(sheet, size.ok_or(BlockError::TooLarge)?, parts, places)
    }

    pub(super) fn style_runs(&self, sheet: SheetHandle, area: Area) -> Option<StyleRuns> {
        let storage = &self.sheets[sheet].cells;
        let styles = cells_of(area).map(|at| {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            storage
                .is_loaded(row, column)
                .then(|| storage.style_at(storage.index(row, column)))
        });

        StyleRuns::new(area, styles)
    }

    /// What the cells hold for a copy: the results, which are there, or what was typed.
    pub(super) fn copied_content(
        &self,
        sheet: SheetHandle,
        area: Area,
        is_values: bool,
    ) -> Result<CellBlock, BlockError> {
        let size = BlockSize::new(
            area.lines(Axis::Row).count(),
            area.lines(Axis::Column).count(),
        );
        let mut copied = BlockBefore {
            block: CellBlockBuilder::new(size.ok_or(BlockError::TooLarge)?, BlockParts::Content)?,
            known_texts: FxHashMap::default(),
            names: &self.written_names(),
        };
        let data = &self.sheets[sheet];

        for place in cells_of(area) {
            let offset = CellOffset {
                row: place.0 - area.first().row.index(),
                column: place.1 - area.first().col.index(),
            };
            let source = if is_values {
                self.value_before(data, place, &mut copied)?
            } else {
                self.source_before(data, place, &mut copied)?
            };
            copied.block.set_content(offset, source)?;
        }

        Ok(copied.block.finish())
    }

    /// A formula without a result counts as not loaded.
    fn value_before(
        &self,
        data: &SheetData,
        place: Place,
        before: &mut BlockBefore<'_>,
    ) -> Result<CellSource, BlockError> {
        let (row, column) = (usize_from_u32(place.0), usize_from_u32(place.1));
        let is_calculated = data
            .cells
            .loaded_source_at(row, column)
            .is_some_and(|(kind, _)| kind == KIND_FORMULA || kind == KIND_EMPTY);
        let result = data
            .cells
            .contains_cell(row, column)
            .then(|| data.cells.index(row, column))
            .and_then(|index| data.cells.calculated_cell_at(index));
        let Some((kind, payload)) = result.filter(|_| is_calculated) else {
            let own = self.source_before(data, place, before)?;
            let is_formula = matches!(own, CellSource::Formula(_));
            return Ok(if is_formula {
                CellSource::NotLoaded
            } else {
                own
            });
        };

        let error = if kind == KIND_ERROR {
            CellError::from_calculated(payload)
        } else {
            formula_error_at(data, place, &self.formula_slots)
        };
        if let Some(shown) = error {
            return Ok(CellSource::Error(shown));
        }
        Ok(match kind {
            KIND_NUMBER => CellSource::Number(payload_num(payload)),
            KIND_BOOL => CellSource::Bool(payload_num(payload) != 0.0),
            KIND_EMPTY => CellSource::Blank,
            KIND_STRING => CellSource::Text(self.text_before(payload, before)?),
            _ => return Err(BlockError::InvalidContent),
        })
    }

    fn text_before(
        &self,
        payload: u64,
        before: &mut BlockBefore<'_>,
    ) -> Result<TextId, BlockError> {
        let id = payload_str_id(payload);
        Ok(match before.known_texts.entry(id) {
            Entry::Occupied(known) => *known.get(),
            Entry::Vacant(new) => {
                let text = string_from_pool_ref(&self.strings, id);
                *new.insert(before.block.add_text(text.unwrap_or_default())?)
            }
        })
    }

    pub(super) fn scattered_before(
        &self,
        sheet: SheetHandle,
        places: Vec<CellPos>,
        parts: BlockParts,
    ) -> Result<ScatteredCells, BlockError> {
        let row_count = u32::try_from(places.len()).ok();
        let size = row_count.and_then(|count| BlockSize::new(count, 1));
        let numbered = (0..).zip(&places).map(|(row, at)| {
            let offset = CellOffset { row, column: 0 };
            (offset, (at.row.index(), at.col.index()))
        });

        let block = self.read_cells(sheet, size.ok_or(BlockError::TooLarge)?, parts, numbered)?;
        ScatteredCells::new(places, block).ok_or(BlockError::TooLarge)
    }

    fn read_cells(
        &self,
        sheet: SheetHandle,
        size: BlockSize,
        parts: BlockParts,
        places: impl Iterator<Item = (CellOffset, Place)>,
    ) -> Result<CellBlock, BlockError> {
        let mut before = BlockBefore {
            block: CellBlockBuilder::new(size, parts)?,
            known_texts: FxHashMap::default(),
            names: &self.written_names(),
        };
        let data = &self.sheets[sheet];

        for (offset, place) in places {
            if parts != BlockParts::Content {
                let index = data
                    .cells
                    .index(usize_from_u32(place.0), usize_from_u32(place.1));
                before.block.set_style(offset, data.cells.style_at(index))?;
            }
            if parts != BlockParts::Styles {
                let source = self.source_before(data, place, &mut before)?;
                before.block.set_content(offset, source)?;
            }
        }

        Ok(before.block.finish())
    }

    /// The size of a spill goes with its formula.
    fn source_before(
        &self,
        data: &SheetData,
        place: Place,
        before: &mut BlockBefore<'_>,
    ) -> Result<CellSource, BlockError> {
        let held = data
            .cells
            .loaded_source_at(usize_from_u32(place.0), usize_from_u32(place.1));
        let Some((kind, payload)) = held else {
            return Ok(CellSource::NotLoaded);
        };

        Ok(match kind {
            KIND_NUMBER => CellSource::Number(payload_num(payload)),
            KIND_BOOL => CellSource::Bool(payload_num(payload) != 0.0),
            KIND_EMPTY => CellSource::Blank,
            KIND_ERROR => CellSource::Error(
                CellError::from_stored(payload).ok_or(BlockError::InvalidContent)?,
            ),
            KIND_STRING => CellSource::Text(self.text_before(payload, before)?),
            KIND_FORMULA => {
                let entry = data.formulas.get(place, &self.formula_slots);
                let text = entry
                    .map(|own| own.source(before.names))
                    .unwrap_or_default();
                let held_spill = data.spill.installed(place).and_then(|spill| {
                    BlockSize::new(spill.row_end - place.0 + 1, spill.col_end - place.1 + 1)
                });

                let text_id = before.block.add_text(&text)?;
                CellSource::Formula(before.block.add_formula(NewFormula {
                    text: text_id,
                    held_spill,
                    saved: None,
                })?)
            }
            // An undo must not turn what it can't read into a blank.
            _ => return Err(BlockError::InvalidContent),
        })
    }
}
