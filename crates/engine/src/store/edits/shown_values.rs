//! What cells show with their number formats, where a table takes that over. Recorded in
//! Excel 16.0 (build 20625).

use std::borrow::Cow;

use sheetwrite_base::{CellPos, Col};
use sheetwrite_document::{BlockCell, BlockError, CellOffset, NumberFormat, SheetArea, StyleId};

use super::typing::columns_of;
use crate::convert::usize_from_u32;
use crate::eval::format_basic_text;
use crate::eval::number_format::shows_date;
use crate::sheet_handle::SheetHandle;
use crate::store::tables::header_text;
use crate::store::CellStore;
use crate::types::{Value, KIND_EMPTY, KIND_NUMBER};

impl CellStore {
    /// From left to right. A formula gives its value, and a blank cell an empty text.
    pub(super) fn header_texts(&mut self, cells: &SheetArea) -> Result<Vec<String>, BlockError> {
        let sheet = self
            .tabs
            .with_id(&cells.sheet_id)
            .ok_or(BlockError::InvalidContent)?;
        let values = self.copied_content(sheet, cells.area, true)?;
        let codes: Vec<_> = columns_of(cells.area)
            .map(|column| self.shown_code(cells, column))
            .collect();

        let texts = (0..).zip(codes).map(|(column, code)| {
            let cell = values.content()?.cell(CellOffset { row: 0, column })?;
            formatted_number(&cell, code.as_deref())
                .or_else(|| header_text(cell).map(Cow::into_owned))
        });
        Ok(texts.map(Option::unwrap_or_default).collect())
    }

    /// Of the first cell in a column.
    fn shown_code(&mut self, cells: &SheetArea, column: Col) -> Option<String> {
        let shown = self.looks(cells, column).first()?.look.shown;
        self.code_of(shown).map(str::to_owned)
    }

    fn code_of(&self, style: StyleId) -> Option<&str> {
        let format = self.styles.get(style)?.number_format.as_ref();
        format.and_then(NumberFormat::shown_code)
    }

    pub(super) fn shows_only_numbers(&mut self, cells: &SheetArea) -> Result<bool, BlockError> {
        let sheet = self
            .tabs
            .with_id(&cells.sheet_id)
            .ok_or(BlockError::InvalidContent)?;
        let looks = self.looks(cells, cells.area.first().col);
        let store = &*self;
        let mut filled = looks.iter().flat_map(|alike| {
            let code = store.code_of(alike.look.shown);
            let positions = alike.area.cells();
            positions.filter_map(move |at| store.is_shown_as_number(sheet, at, code))
        });
        Ok(filled.next() == Some(true) && filled.all(|is_number| is_number))
    }

    /// `None` for an empty cell. A date is no number here.
    fn is_shown_as_number(
        &self,
        sheet: SheetHandle,
        at: CellPos,
        code: Option<&str>,
    ) -> Option<bool> {
        let [row, column] = [at.row.index(), at.col.index()].map(usize_from_u32);
        let cell = self.get_cell(sheet.raw(), row, column);
        let is_date = code.is_some_and(|pattern| shows_date(cell.num, pattern));
        (cell.kind != KIND_EMPTY).then_some(cell.kind == KIND_NUMBER && !is_date)
    }
}

/// `None` for a broken code too: then the number is shown as it is.
fn formatted_number(cell: &BlockCell<'_>, code: Option<&str>) -> Option<String> {
    let BlockCell::Number(number) = cell else {
        return None;
    };
    format_basic_text(&Value::Number(*number), code?).ok()
}
