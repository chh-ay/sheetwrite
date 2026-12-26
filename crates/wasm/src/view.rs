//! What somebody sees in the panes of a grid, packed for drawing.

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Col, Row};
use sheetwrite_document::{SheetId, StyleId, ThemePalette};
use sheetwrite_engine::{View, ViewedCell, ViewedPart, ViewedValue};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::javascript_error;

const WAITING: u8 = 5;

#[wasm_bindgen]
impl CellStore {
    /// Number locales beside Excel's own, packed as `NumberFormatter.setLocales` takes them.
    /// @internal
    #[wasm_bindgen(js_name = setNumberLocales)]
    pub fn set_number_locales(&mut self, packed: Vec<String>) -> Result<(), JsError> {
        self.0
            .set_number_locales(&packed)
            .then_some(())
            .ok_or_else(|| javascript_error("malformed table of number locales"))
    }

    /// What the panes of a grid show. `parts` holds for each pane its number of rows, its
    /// number of columns, the rows and the columns. `columnStyles` and `columnLocales` belong
    /// to all columns of the sheet.
    ///
    /// Each pane begins at a multiple of eight bytes with eight numbers: its bytes, cells,
    /// merges, looks, locales, the UTF-16 length of the cells' texts, the bytes of all texts,
    /// and 0. Then come, each for every cell, the values (8 bytes), the ends of the texts in
    /// UTF-16 and the places of the looks (4 bytes each); five numbers for each merge (first
    /// row and column, last row and column, first cell); the UTF-16 length of each look and
    /// locale; for every cell the place of its General locale plus one (2 bytes), its kind and
    /// the color of its section (1 byte each); and the texts in UTF-8: those of the cells, the
    /// looks as `paintedStylesAsJson` says them, and the locales.
    /// @internal
    #[wasm_bindgen(js_name = slopView)]
    pub fn slop_view(
        &mut self,
        sheet_id: &str,
        parts: &[u32],
        column_styles: &[u32],
        column_locales: Vec<String>,
        theme: &[u32],
    ) -> Result<Vec<u8>, JsError> {
        let asked = parts_of(sheet_id, parts)
            .ok_or_else(|| javascript_error("malformed parts of a view"))?;
        let styles = column_styles
            .iter()
            .map(|&number| StyleId::from_number(number));
        let columns: Vec<_> = styles.zip(column_locales).collect();
        let views = self
            .0
            .workbook()
            .slop_view_beneath(&asked, &columns, &mut self.2)
            .map_err(|problem| javascript_error(problem.message))?;

        let colors = ThemePalette::new(theme).unwrap_or_default();
        let mut packed = Vec::new();
        for view in &views {
            pack(view, &colors, &mut packed);
        }
        Ok(packed)
    }
}

/// `None` when the numbers don't fit together.
fn parts_of(sheet_id: &str, numbers: &[u32]) -> Option<Vec<ViewedPart>> {
    let sheet_id = SheetId::new(sheet_id)?;
    let mut parts = Vec::new();
    let mut rest = numbers;
    while let [row_count, column_count, lines @ ..] = rest {
        let (rows, after) = lines.split_at_checked(usize_from_u32(*row_count))?;
        let (columns, next) = after.split_at_checked(usize_from_u32(*column_count))?;
        parts.push(ViewedPart {
            sheet_id: sheet_id.clone(),
            rows: rows
                .iter()
                .map(|&row| Row::new(row))
                .collect::<Option<_>>()?,
            columns: columns
                .iter()
                .map(|&column| Col::new(column))
                .collect::<Option<_>>()?,
        });
        rest = next;
    }
    rest.is_empty().then_some(parts)
}

fn pack(view: &View<'_>, colors: &ThemePalette, out: &mut Vec<u8>) {
    let start = out.len();
    let looks: Vec<String> = view
        .looks
        .iter()
        .map(|look| look.painted_as_json(colors))
        .collect();
    let named: Vec<&str> = looks
        .iter()
        .map(String::as_str)
        .chain(view.locales.iter().copied())
        .collect();
    let ends = utf16_ends(&view.texts, &view.cells);
    let named_bytes: usize = named.iter().map(|text| text.len()).sum();

    add_numbers(
        out,
        [
            0,
            view.cells.len(),
            view.merges.len(),
            looks.len(),
            view.locales.len(),
            ends.last().map_or(0, |&end| usize_from_u32(end)),
            view.texts.len() + named_bytes,
            0,
        ]
        .map(u32_from_usize),
    );
    for cell in &view.cells {
        out.extend(number_of(cell.value).to_le_bytes());
    }
    add_numbers(out, ends);
    add_numbers(out, view.cells.iter().map(|cell| cell.look));
    for merge in &view.merges {
        let area = merge.area.area();
        let [first, last] = [area.first(), area.last()];
        let corners = [
            first.row.index(),
            first.col.index(),
            last.row.index(),
            last.col.index(),
        ];
        add_numbers(out, corners.into_iter().chain([merge.first_cell]));
    }
    add_numbers(out, named.iter().map(|text| utf16_length(text)));
    for cell in &view.cells {
        out.extend(
            cell.general_locale
                .map_or(0, |place| place + 1)
                .to_le_bytes(),
        );
    }
    out.extend(view.cells.iter().map(|cell| kind_of(cell.value)));
    out.extend(view.cells.iter().map(|cell| cell.section_color));
    out.extend(view.texts.as_bytes());
    for text in named {
        out.extend(text.as_bytes());
    }
    out.resize(out.len().next_multiple_of(8), 0);

    let byte_count = u32_from_usize(out.len() - start);
    out[start..start + 4].copy_from_slice(&byte_count.to_le_bytes());
}

fn add_numbers(out: &mut Vec<u8>, numbers: impl IntoIterator<Item = u32>) {
    out.extend(numbers.into_iter().flat_map(u32::to_le_bytes));
}

const fn number_of(value: ViewedValue) -> f64 {
    match value {
        ViewedValue::Number(number) => number,
        ViewedValue::Boolean(true) => 1.0,
        _ => 0.0,
    }
}

/// The kinds that a grid knows, and one for a cell that waits.
const fn kind_of(value: ViewedValue) -> u8 {
    match value {
        ViewedValue::Blank => 0,
        ViewedValue::Number(_) => 1,
        ViewedValue::Text => 2,
        ViewedValue::Boolean(_) => 3,
        ViewedValue::Error => 4,
        ViewedValue::Waiting => WAITING,
    }
}

/// JavaScript counts its texts in UTF-16.
fn utf16_ends(texts: &str, cells: &[ViewedCell]) -> Vec<u32> {
    if texts.is_ascii() {
        return cells.iter().map(|cell| cell.text_end).collect();
    }

    let mut start = 0;
    let mut length = 0;
    cells
        .iter()
        .map(|cell| {
            let end = usize_from_u32(cell.text_end);
            length += utf16_length(&texts[start..end]);
            start = end;
            length
        })
        .collect()
}

fn utf16_length(text: &str) -> u32 {
    u32_from_usize(text.encode_utf16().count())
}
