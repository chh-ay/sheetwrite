use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::place::CellPos;
use sheetwrite_engine::formula_for_file;
use sheetwrite_engine::translate_formula;
use sheetwrite_engine::typed_formula;
use sheetwrite_engine::SeveralValues;
use sheetwrite_xlsx::sheet::FileFormula;
use sheetwrite_xlsx::sheet::FormulaKind;
use sheetwrite_xlsx::sheet::FormulaText;

/// Turns the formulas of one sheet of a file into the text that people type.
#[derive(Debug, Default)]
pub(crate) struct TypedFormulas {
    /// The first cells of formulas entered with Ctrl+Shift+Enter.
    pub(crate) old_arrays: FxHashSet<CellPos>,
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
                text.push_str(&moved_formula(&shared.text, shared.at, at));
            }

            return;
        }

        if formula.kind == FormulaKind::Array && !formula.is_marked {
            self.old_arrays.insert(at);
        }

        let typed = typed_text(formula);
        text.push_str(&typed);
        if let Some(index) = shared_index {
            self.shared.insert(index, SharedFormula { at, text: typed });
        }
    }
}

/// The formula of the cell `from` as it reads when copied to `target`.
pub(crate) fn moved_formula(text: &str, from: CellPos, target: CellPos) -> String {
    let distance = |start: u32, end: u32| end.wrapping_sub(start).cast_signed();
    let rows = distance(from.row.index(), target.row.index());
    let columns = distance(from.col.index(), target.col.index());

    translate_formula(text, rows, columns)
}

/// A formula in the spelling of a file, without its `=`.
#[derive(Debug)]
pub(crate) struct FormulaInFile {
    pub(crate) text: String,
    /// Excel must read it as a formula that can spill, which takes a mark in the file.
    pub(crate) needs_mark: bool,
}

pub(crate) fn formula_in_file(typed: &str) -> FormulaInFile {
    let (changed, needs_mark) = formula_for_file(typed);
    let text = changed.as_deref().unwrap_or(typed);
    FormulaInFile {
        text: text.strip_prefix('=').unwrap_or(text).to_owned(),
        needs_mark,
    }
}

fn typed_text(formula: FileFormula<'_>) -> String {
    let written = format!("={}", formula.text);
    // A formula without the mark was saved for an Excel before dynamic arrays, unless it fills an
    // area. The program doesn't read tables yet, so references to them keep the file's spelling.
    let several = if formula.is_marked || formula.kind == FormulaKind::Array {
        SeveralValues::Array
    } else {
        SeveralValues::Intersection
    };
    typed_formula(&written, several).unwrap_or(written)
}
