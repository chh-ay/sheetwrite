//! What somebody sees in the panes of a grid, packed for drawing.

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Col, Row};
use sheetwrite_document::{SheetId, ThemePalette};
use sheetwrite_engine::{View, ViewMemory, ViewedCell, ViewedPart, ViewedValue};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::javascript_error;

const WAITING: u8 = 5;

/// What one grid keeps from a frame to the next: the texts of its numbers.
/// @internal
/// @enginePublic The grid that will draw from it isn't published yet.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct GridReader(ViewMemory);

#[wasm_bindgen]
impl GridReader {
    /// @enginePublic The grid that will draw from it isn't published yet.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

#[wasm_bindgen]
impl CellStore {
    /// What the panes of a grid show. It answers at once, with what is there. `parts` holds for
    /// each pane its number of rows, its number of columns, the rows and the columns.
    ///
    /// Each pane begins at a multiple of eight bytes with eight numbers: its bytes, cells,
    /// merges, looks, locales, unknown locales, the UTF-16 length of the cells' texts, and the
    /// bytes of all texts. Then come, each for every cell, the values (8 bytes), the ends of the
    /// texts in UTF-16 and the places of the looks (4 bytes each); five numbers for each merge
    /// (first row and column, last row and column, first cell); the UTF-16 length of each look,
    /// locale and unknown locale; for every cell the place of its General locale plus one
    /// (2 bytes), its kind and the color of its section (1 byte each); and the texts in UTF-8:
    /// those of the cells, the looks as `paintedStylesAsJson` says them, the locales and the
    /// unknown locales.
    /// @internal
    /// @enginePublic The grid that will draw from it isn't published yet.
    #[wasm_bindgen(js_name = view)]
    pub fn view(
        &self,
        reader: &mut GridReader,
        sheet_id: &str,
        parts: &[u32],
        theme: &[u32],
    ) -> Result<Vec<u8>, JsError> {
        let asked = parts_of(sheet_id, parts)
            .ok_or_else(|| javascript_error("malformed parts of a view"))?;
        let views = self
            .0
            .workbook()
            .view(&asked, &mut reader.0)
            .map_err(|problem| javascript_error(problem.message))?;

        let colors = ThemePalette::new(theme).unwrap_or_default();
        let mut packed = Vec::new();
        for view in &views {
            pack(view, &colors, &mut packed);
        }
        Ok(packed)
    }
}

#[wasm_bindgen]
impl CellStore {
    /// As the engine's `trial_open`, for the trial with the engine in two files.
    /// @internal
    /// @enginePublic The trial's page calls it.
    #[wasm_bindgen(js_name = trialOpen)]
    pub fn trial_open(
        &mut self,
        id: &str,
        name: &str,
        columns: usize,
        numbers: &[f64],
        texts: &str,
    ) -> bool {
        self.0
            .store_for_old_calls()
            .trial_open(id, name, columns, numbers, texts)
    }
}

/// `None` when the numbers don't fit together.
fn parts_of(sheet: &str, numbers: &[u32]) -> Option<Vec<ViewedPart>> {
    let sheet_id = SheetId::new(sheet)?;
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
        .chain(view.unknown_locales.iter().copied())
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
            view.unknown_locales.len(),
            ends.last().map_or(0, |&end| usize_from_u32(end)),
            view.texts.len() + named_bytes,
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
        ViewedValue::Boolean(false)
        | ViewedValue::Blank
        | ViewedValue::Text
        | ViewedValue::Error
        | ViewedValue::Waiting => 0.0,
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
