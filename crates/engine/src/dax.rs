//! DAX, the formula language of the data model's measures and calculated columns, as Excel's Power
//! Pivot evaluates it. [`lexer`] and [`parser`] turn the text into a syntax tree with names as
//! text, [`bind`] resolves the names against the model of one pass into nodes that hold indices
//! only, and [`eval`] evaluates a node in a filter context and a stack of row contexts.

pub(crate) mod bind;
mod calculated;
pub(crate) mod eval;
#[cfg(test)]
mod excel_text_tests;
pub(crate) mod filter;
mod fold;
mod lexer;
pub(crate) mod model;
pub(crate) mod names;
mod parser;
mod scalar;
mod tables;
mod time;

use self::names::DaxName;
use crate::families::{is_resident, Module};
use crate::types::FormulaError;

/// Why a DAX formula cannot be evaluated. [`DaxError::formula_error`] gives the error value its
/// cells show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DaxError {
    Syntax,
    UnknownFunction,
    Reference,
    Kind,
    Cycle,
    Nesting,
}

/// Expressions nested deeper than this are an error, also across the
/// measures they name, so binding and evaluation stay within the stack.
const MAX_DEPTH: u32 = 512;

/// The levels between two looks at the stack. A level takes about 1 KiB, so they fit what the check
/// keeps free. A look at every level made measures that calculate each row take 50% to 60% longer.
const STACK_CHECK_LEVELS: u32 = 8;

/// This is inlined, so the DAX module asks about its own stack.
#[inline(always)]
fn too_deep(depth: u32) -> bool {
    depth > MAX_DEPTH || (depth.is_multiple_of(STACK_CHECK_LEVELS) && crate::stack::family_low())
}

impl DaxError {
    /// Gives `#NAME?` for syntax and unknown functions, `#REF!` for a missing reference, `#VALUE!`
    /// otherwise.
    pub(crate) const fn formula_error(self) -> FormulaError {
        match self {
            Self::Syntax | Self::UnknownFunction => FormulaError::Name,
            Self::Reference => FormulaError::Ref,
            Self::Kind | Self::Cycle | Self::Nesting => FormulaError::Value,
        }
    }
}

/// Why a text is no DAX formula for this engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DaxFault {
    Unreadable,
    /// The name of the first one, as the text has it.
    UnknownFunction(String),
}

/// Names of tables, columns and measures are not resolved.
fn check_syntax(text: &str) -> Result<(), DaxFault> {
    let syntax = parser::parse(text).map_err(|_error| DaxFault::Unreadable)?;
    let unknown = syntax.nodes.iter().find_map(|node| match node {
        parser::Node::Call { name, .. } if !bind::is_function_name(name) => Some(name.to_string()),
        _ => None,
    });
    unknown.map_or(Ok(()), |name| Err(DaxFault::UnknownFunction(name)))
}

/// `None` while the module isn't loaded.
#[must_use]
pub fn check_dax_syntax(text: &str) -> Option<Result<(), DaxFault>> {
    is_resident(Module::Dax).then(|| dax_syntax_family(text))
}

#[must_use]
pub fn rename_dax_reference(source: &str, table: &str, column: &str, to: &str) -> Option<String> {
    if !is_resident(Module::Dax) {
        return None;
    }
    dax_rename_family(source, [table, column], to)
}

/// See [`names::with_names`]. `None` also while the module isn't loaded.
pub(crate) fn with_dax_names(source: &str, replace: &mut names::NewName<'_>) -> Option<String> {
    is_resident(Module::Dax).then(|| dax_names_family(source, replace))?
}

#[inline(never)]
fn dax_names_family(source: &str, replace: &mut names::NewName<'_>) -> Option<String> {
    names::with_names(source, replace)
}

#[inline(never)]
fn dax_syntax_family(text: &str) -> Result<(), DaxFault> {
    check_syntax(text)
}

#[inline(never)]
fn dax_rename_family(source: &str, [table, column]: [&str; 2], to: &str) -> Option<String> {
    let same = |name: &str, wanted: &str| crate::calc::same_name(name, wanted);
    names::with_names(source, &mut |name| {
        let is_renamed = match name {
            DaxName::Table(found) | DaxName::TableOrVariable(found) => {
                column.is_empty() && same(found, table)
            }
            DaxName::Column {
                table: owner,
                column: found,
            } => same(owner, table) && same(found, column),
            DaxName::MeasureOrColumn(found) => table.is_empty() && same(found, column),
        };
        is_renamed.then(|| to.to_owned())
    })
}
