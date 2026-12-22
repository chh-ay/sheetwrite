//! How large the engine must make each sheet. A reference past a sheet's size gives `#REF!` there,
//! although Excel reads a blank, so a sheet reaches as far as the formulas that name its cells.

use rustc_hash::FxHashMap;
use sheetwrite_base::a1_notation::AreaEnd;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Axis, CellPos};
use sheetwrite_document::BlockCell;
use sheetwrite_engine::formula_tokens;

use crate::workbook_file::WorkbookFile;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetSize {
    pub(crate) row_count: u32,
    pub(crate) column_count: u32,
}

impl SheetSize {
    /// Rows, then columns.
    pub(crate) const fn as_counts(self) -> (usize, usize) {
        (
            usize_from_u32(self.row_count),
            usize_from_u32(self.column_count),
        )
    }

    fn grow_to(&mut self, last: CellPos) {
        self.row_count = self.row_count.max(last.row.index() + 1);
        self.column_count = self.column_count.max(last.col.index() + 1);
    }
}

pub(crate) fn sizes_of_sheets(workbook: &WorkbookFile) -> Vec<SheetSize> {
    let mut sizes: Vec<SheetSize> = workbook
        .sheets
        .iter()
        .map(|sheet| {
            let end_of = |axis: Axis| {
                let used = sheet.used_area;
                used.map_or(1, |area| area.lines(axis).last() + 1)
            };
            SheetSize {
                row_count: end_of(Axis::Row),
                column_count: end_of(Axis::Column),
            }
        })
        .collect();

    let names = workbook.sheets.iter().enumerate();
    let sheet_indexes: FxHashMap<String, usize> = names
        .map(|(index, sheet)| (sheet.name.to_lowercase(), index))
        .collect();
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        for (_, cell) in sheet.cells() {
            if let BlockCell::Formula(formula) = cell {
                let own = OwnSheet {
                    index,
                    sheet_indexes: &sheet_indexes,
                };
                own.grow_to_references(formula.text(), &mut sizes);
            }
        }
    }

    sizes
}

/// The sheet of a formula, which a reference without a sheet name means.
struct OwnSheet<'a> {
    index: usize,
    /// By the name in lower case.
    sheet_indexes: &'a FxHashMap<String, usize>,
}

impl OwnSheet<'_> {
    fn grow_to_references(&self, formula: &str, sizes: &mut [SheetSize]) {
        let tokens = token_texts(formula);
        let mut target = Some(self.index);

        for (position, token) in tokens.iter().enumerate() {
            let next = tokens.get(position + 1).copied();
            if next == Some("!") {
                target = self.sheet_indexes.get(&sheet_key(token)).copied();
                continue;
            }

            // The sheet name of `Data!A1:B2` holds for both corners.
            if matches!(*token, "!" | ":") {
                continue;
            }

            let named_cell = match AreaEnd::read(token) {
                Some(AreaEnd::Cell { cell, .. }) if next != Some("(") => Some(cell),
                _ => None,
            };
            let size = target.and_then(|index| sizes.get_mut(index));
            if let (Some(cell), Some(grown)) = (named_cell, size) {
                grown.grow_to(cell);
            }

            if next != Some(":") {
                target = Some(self.index);
            }
        }
    }
}

/// `'It''s'` and `it's` name the same sheet.
fn sheet_key(token: &str) -> String {
    let unquoted = token
        .strip_prefix('\'')
        .and_then(|name| name.strip_suffix('\''));

    unquoted.map_or_else(
        || token.to_lowercase(),
        |name| name.replace("''", "'").to_lowercase(),
    )
}

fn token_texts(formula: &str) -> Vec<&str> {
    let mut at = Utf16Position::default();
    let mut texts = Vec::new();
    // Each token is its kind, its start, its end and whether a space comes before it.
    for &[_, start_unit, end_unit, _] in formula_tokens(formula).as_chunks().0 {
        let start = at.byte_of(formula, start_unit);
        let end = at.byte_of(formula, end_unit);
        texts.extend(formula.get(start..end));
    }

    texts
}

/// The engine counts UTF-16 units, as JavaScript does.
#[derive(Default)]
struct Utf16Position {
    byte: usize,
    unit: u32,
}

impl Utf16Position {
    /// The byte of `unit`, which must not lie before the last one asked for.
    fn byte_of(&mut self, text: &str, unit: u32) -> usize {
        let rest = text.get(self.byte..).unwrap_or_default();
        for character in rest.chars() {
            if self.unit >= unit {
                break;
            }

            self.unit += u32_from_usize(character.len_utf16());
            self.byte += character.len_utf8();
        }

        self.byte
    }
}
