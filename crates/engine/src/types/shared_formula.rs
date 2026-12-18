//! The members of a shared formula, made from the master's entry.

use super::{rewritten_reads, FormulaEntry};
use crate::calc::{translate_relative_refs, Ast};
use crate::store::names::NameScope;

impl FormulaEntry {
    /// The text the formula was written with, before an edit or a copy
    /// moved its references: one text for every member of a shared formula,
    /// which differ only in where their references point. A key for work
    /// that depends on the formula's functions and shape alone.
    pub(crate) fn template(&self) -> &str {
        &self.source
    }

    /// The entry of a copy of this formula `row_delta` rows and
    /// `column_delta` columns away, as a shared formula's member is: the
    /// tree moved, no parse. `None` where a parse of the moved text could
    /// differ: a name or a table reference can be relative to the cell, a
    /// source error keeps no tree, and a reference moved off the sheet
    /// turns the whole tree, not that reference, into `#REF!`.
    pub(crate) fn translated(
        &self,
        names: NameScope<'_>,
        row_delta: i64,
        column_delta: i64,
    ) -> Option<Self> {
        let ast = self.ast.as_ref()?;
        if self.uses_names() || self.uses_tables() || self.source_error().is_some() {
            return None;
        }
        let mut moved = ast.clone();
        translate_relative_refs(&mut moved, row_delta, column_delta);
        if moved == Ast::InvalidRef {
            return None;
        }
        let reads = rewritten_reads(&moved, names);
        let mut entry = Self {
            ast: Some(moved),
            source: self.source.clone(),
            reads,
            flags: self.flags,
        };
        entry.set_flag(Self::STALE_REFERENCES, self.flags & Self::REFERENCE == 0);
        Some(entry)
    }
}
