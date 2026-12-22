use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::CellPos;
use sheetwrite_engine::{convert_xlsx_formulas, translate_formula};
use sheetwrite_xlsx::{FileFormula, FormulaKind, FormulaText};

/// Turns the formulas of one sheet of a file into the text that people type.
#[derive(Debug, Default)]
pub(crate) struct TypedFormulas {
    shared: FxHashMap<u32, SharedFormula>,
}

#[derive(Debug)]
struct SharedFormula {
    at: CellPos,
    text: String,
}

impl FormulaText for TypedFormulas {
    fn convert(&mut self, at: CellPos, formula: FileFormula<'_>, text: &mut String) {
        let shared_index = match formula.kind {
            FormulaKind::Shared(index) => Some(index),
            FormulaKind::Normal | FormulaKind::Array => None,
        };

        if formula.text.is_empty() {
            if let Some(shared) = shared_index.and_then(|index| self.shared.get(&index)) {
                text.push_str(&shared.text_at(at));
            }

            return;
        }

        let typed = typed_text(formula);
        text.push_str(&typed);
        if let Some(index) = shared_index {
            self.shared.insert(index, SharedFormula { at, text: typed });
        }
    }
}

impl SharedFormula {
    fn text_at(&self, target: CellPos) -> String {
        let distance = |from: u32, to: u32| to.wrapping_sub(from).cast_signed();
        let rows = distance(self.at.row.index(), target.row.index());
        let columns = distance(self.at.col.index(), target.col.index());

        translate_formula(&self.text, rows, columns)
    }
}

fn typed_text(formula: FileFormula<'_>) -> String {
    let written = format!("={}", formula.text);
    // A formula without the mark was saved for an Excel before dynamic arrays, unless it fills an
    // area.
    let is_legacy = !formula.is_marked && formula.kind != FormulaKind::Array;
    let end = u32_from_usize(written.encode_utf16().count());
    // The program doesn't read tables yet, so references to them keep the file's spelling.
    let converted = convert_xlsx_formulas(&written, &[end], false, is_legacy, &[], "", &mut [0]);

    let changed = converted.ok().and_then(|texts| texts.into_iter().next());
    changed.unwrap_or(written)
}
