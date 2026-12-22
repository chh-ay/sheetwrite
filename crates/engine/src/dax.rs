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

use crate::families::{is_resident, Module};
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
    /// Expressions or measures nested too deep.
    Nesting,
}

/// Expressions nested deeper than this are an error, also across the
/// measures they name, so binding and evaluation stay within the stack.
const MAX_DEPTH: u32 = 512;

/// The levels between two looks at the stack. A level takes about 1 KiB, so
/// they fit what the check keeps free. A look at every level made measures
/// that calculate each row take 50% to 60% longer.
const STACK_CHECK_LEVELS: u32 = 8;

/// Whether an expression at level `depth` is too deep to go on. Inlined, so
/// the DAX module asks about its own stack.
#[inline(always)]
fn too_deep(depth: u32) -> bool {
    depth > MAX_DEPTH || (depth.is_multiple_of(STACK_CHECK_LEVELS) && crate::stack::family_low())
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

#[must_use]
pub fn check_dax_syntax(text: &str) -> Option<bool> {
    is_resident(Module::Dax).then(|| dax_syntax_family(text))
}

#[must_use]
pub fn rename_dax_reference(source: &str, table: &str, column: &str, to: &str) -> Option<String> {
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
