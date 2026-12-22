//! Regular expressions that never take more steps than they are given.
//!
//! [`syntax`] reads a pattern, [`program`] turns it into states, and
//! [`search`] follows all ways through them side by side (Thompson's and
//! Pike's method). So a pattern such as `(a+)+b` takes time in proportion to
//! its size times the text, and every state it visits is counted.

mod look;
mod program;
mod search;
mod syntax;
#[cfg(test)]
mod tests;

pub(crate) use program::Program;
pub(crate) use search::Detail;
pub(crate) use search::Match;
pub(crate) use search::Search;
pub(crate) use search::TooManySteps;

/// The pattern has a fault, uses syntax that isn't supported or is too large.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PatternRefused;

/// Reads `pattern`. Case is ignored for the letters A to Z only.
pub(crate) fn compile(pattern: &str, ignores_case: bool) -> Result<Program, PatternRefused> {
    Program::new(syntax::read(pattern, ignores_case)?)
}
