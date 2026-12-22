//! DAX, the formula language of the data model's measures and calculated
//! columns, as Excel's Power Pivot evaluates it (design note on #1446).
//!
//! A formula goes through four steps:
//! - [`lexer`] and [`parser`] turn the text into a syntax tree, with names
//!   as text;
//! - [`bind`] resolves the names against the model of one pass (tables,
//!   columns, measures and variables) into a [`bind::Program`] whose nodes
//!   hold indices only;
//! - [`eval`] evaluates a program node in a filter context ([`filter`]) and
//!   a stack of row contexts, with [`tables`] for table expressions and
//!   `CALCULATE`;
//! - [`model`] reads the model: table columns as settled cell values, and
//!   relationships as maps from many-side rows to one-side rows.
//!
//! Callers outside this module see the evaluation entries of [`eval`], and
//! the host sees `checkDaxSyntax` and `renameDaxReference`.

pub(crate) mod bind;
mod calculated;
pub(crate) mod eval;
#[cfg(test)]
mod excel_text_tests;
pub(crate) mod filter;
mod fold;
mod lexer;
pub(crate) mod model;
mod parser;
mod rename;
mod scalar;
mod tables;
mod time;

use wasm_bindgen::prelude::wasm_bindgen;

use crate::families::is_resident;
use crate::loadable_module::Module;
use crate::types::FormulaError;

/// Why a DAX formula cannot be evaluated. Each maps to the error value its
/// cells show; see [`DaxError::formula_error`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DaxError {
    /// The text is not DAX syntax.
    Syntax,
    /// A function DAX does not have.
    UnknownFunction,
    /// A table, column or measure that does not exist.
    Reference,
    /// An argument of the wrong kind, such as an expression where a column
    /// must be, or a reference a measure cannot make.
    Kind,
    /// Measures that refer to each other in a cycle.
    Cycle,
    /// Measures nested deeper than the binder's limit.
    Nesting,
}

impl DaxError {
    /// The error value cells show: `#NAME?` for syntax and unknown
    /// functions, `#REF!` for a missing reference, `#VALUE!` otherwise.
    pub(crate) const fn formula_error(self) -> FormulaError {
        match self {
            Self::Syntax | Self::UnknownFunction => FormulaError::Name,
            Self::Reference => FormulaError::Ref,
            Self::Kind | Self::Cycle | Self::Nesting => FormulaError::Value,
        }
    }
}

/// Whether `text` is DAX that Excel's data model evaluates: DAX syntax
/// whose every call is a function the engine knows. Names of tables,
/// columns and measures are not resolved.
fn check_syntax(text: &str) -> bool {
    parser::parse(text).is_ok_and(|syntax| {
        syntax
            .nodes
            .iter()
            .all(|node| !matches!(node, parser::Node::Call { name, .. } if !bind::is_function_name(name)))
    })
}

/// Whether formula text is DAX that Excel's data model evaluates, as its
/// measure dialog checks a formula: DAX syntax and functions; names are not
/// resolved. `undefined` until the DAX family has loaded; the call asks for it.
#[wasm_bindgen(
    js_name = checkDaxSyntax,
    return_description = "`true` when the text is DAX with known functions, `false` when not, `undefined` while the DAX family loads."
)]
#[expect(unreachable_pub, reason = "wasm_bindgen exports need `pub`")]
#[must_use]
pub fn check_dax_syntax(
    #[wasm_bindgen(param_description = "Formula text, with or without the leading `=`.")]
    text: &str,
) -> Option<bool> {
    is_resident(Module::Dax).then(|| dax_syntax_family(text))
}

/// Renames a table, a column or a measure in a DAX formula, as Excel
/// updates the model's formulas.
#[wasm_bindgen(
    js_name = renameDaxReference,
    return_description = "The renamed formula; `undefined` when the text is not DAX or while the DAX family loads."
)]
#[expect(unreachable_pub, reason = "wasm_bindgen exports need `pub`")]
#[must_use]
pub fn rename_dax_reference(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(
        param_description = "Table whose references change; empty, with a `column`, means `[Name]` references without a table."
    )]
    table: &str,
    #[wasm_bindgen(
        param_description = "Column or measure to rename; empty renames the table itself."
    )]
    column: &str,
    #[wasm_bindgen(param_description = "The new name.")] to: &str,
) -> Option<String> {
    if !is_resident(Module::Dax) {
        return None;
    }
    dax_rename_family(source, rename::Rename { table, column, to })
}

/// The DAX family's body of [`check_dax_syntax`].
#[inline(never)]
fn dax_syntax_family(text: &str) -> bool {
    check_syntax(text)
}

/// The DAX family's body of [`rename_dax_reference`].
#[inline(never)]
fn dax_rename_family(source: &str, change: rename::Rename<'_>) -> Option<String> {
    rename::rename_reference(source, change)
}
