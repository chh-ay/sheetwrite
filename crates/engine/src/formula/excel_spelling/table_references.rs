//! Table references between the spelling Excel shows and the one an XLSX file
//! holds: `[@Price]` in table `Sales` is `Sales[[#This Row],[Price]]` there,
//! and `Sales` alone is `Sales[]`.

use std::rc::Rc;

use rustc_hash::FxHashSet;

use super::trim_refs::Respelled;
use super::{bindings, identifier, is_local, is_qualified, replaced};
use crate::formula::read_brackets;
use crate::formula::same_name;
use crate::formula::workbook_name_key;
use crate::formula::write_table_ref;
use crate::formula::TableBrackets;
use crate::formula::TableColumns;
use crate::formula::TableRows;
use crate::formula::TableSpelling;
use crate::formula::Tok;
use crate::formula_help::Spanned;

/// The workbook's tables, as a conversion needs them.
#[derive(Clone, Default)]
pub(super) struct FormulaTables<'a> {
    /// The name keys of all tables. In a file Excel reads a table's name
    /// without brackets as `#NAME?`, and only this tells it from other names.
    names: Rc<FxHashSet<String>>,
    /// The table that holds the formula's cell.
    holder: Option<&'a str>,
}

impl<'a> FormulaTables<'a> {
    pub(super) fn new(names: &[String], holder: &'a str) -> Self {
        Self {
            names: Rc::new(names.iter().map(|name| workbook_name_key(name)).collect()),
            holder: (!holder.is_empty()).then_some(holder),
        }
    }

    /// The same tables for a formula in a cell of the table `holder`.
    pub(super) fn inside<'b>(&self, holder: Option<&'b str>) -> FormulaTables<'b> {
        FormulaTables {
            names: Rc::clone(&self.names),
            holder,
        }
    }

    /// `source` with `[]` after each table's name that stands alone.
    pub(super) fn bracketed(&self, source: &str, tokens: &[Spanned<'_>]) -> Option<String> {
        if self.names.is_empty() {
            return None;
        }
        let calls = |index: usize| {
            matches!(
                tokens.get(index + 1).map(|next| &next.tok),
                Some(Ok(Tok::LParen))
            )
        };
        let mut locals = None;
        let mut edits = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            let is_table = identifier(token).is_some_and(|name| {
                !is_qualified(tokens, index)
                    && !calls(index)
                    && self.names.contains(&workbook_name_key(name))
                    && !is_local(locals.get_or_insert_with(|| bindings(tokens)), index, name)
            });
            if is_table {
                edits.push((token.end, token.end, "[]"));
            }
        }
        replaced(source, &edits)
    }
}

struct TableRefText<'a> {
    table: Option<&'a str>,
    brackets: TableBrackets<'a>,
    start: usize,
    end: usize,
}

/// The table reference that starts at token `index`. The brackets of a linked
/// workbook, `[Budget.xlsx]Annual!C10`, are none.
fn table_ref_at<'a>(
    tokens: &'a [Spanned<'_>],
    index: usize,
    spelling: TableSpelling,
) -> Option<TableRefText<'a>> {
    let tok = |at: usize| tokens.get(at).and_then(|token| token.tok.as_ref().ok());
    let (table, brackets_at) = if let Tok::Ident(name, _) = tok(index)? {
        (Some(name.as_ref()), index + 1)
    } else {
        (None, index)
    };
    let Tok::Structured(text) = tok(brackets_at)? else {
        return None;
    };
    let follows_name = table.is_none()
        && index
            .checked_sub(1)
            .is_some_and(|before| matches!(tok(before), Some(Tok::Ident(..))));
    let names_workbook = matches!(tok(brackets_at + 1), Some(Tok::Bang))
        || (matches!(tok(brackets_at + 1), Some(Tok::Ident(..)))
            && matches!(tok(brackets_at + 2), Some(Tok::Bang)));
    if follows_name || names_workbook {
        return None;
    }
    Some(TableRefText {
        table,
        brackets: read_brackets(text, spelling).ok()?,
        start: tokens[index].start,
        end: tokens[brackets_at].end,
    })
}

/// `None` when `source` already spells the reference this way.
fn respelled(
    source: &str,
    reference: &TableRefText<'_>,
    table: Option<&str>,
    spelling: TableSpelling,
) -> Option<Respelled> {
    let mut text = String::new();
    let TableBrackets { rows, columns } = &reference.brackets;
    let names = columns.as_ref().try_map(|name| Some(name.as_ref()))?;
    write_table_ref(table, *rows, names, spelling, &mut text);
    (source.get(reference.start..reference.end) != Some(text.as_str())).then_some(Respelled {
        start: reference.start,
        end: reference.end,
        text,
    })
}

/// Excel leaves out the table's name for a column or a cell of the table that
/// holds the formula. `Sales[]` stays, for [`bare_table_at`].
pub(super) fn table_ref_from_xlsx(
    source: &str,
    tokens: &[Spanned<'_>],
    index: usize,
    tables: &FormulaTables<'_>,
) -> Option<Respelled> {
    let reference = table_ref_at(tokens, index, TableSpelling::File)?;
    let in_holder = reference
        .table
        .zip(tables.holder)
        .is_some_and(|(table, own)| same_name(table, own));
    let table = match (reference.brackets.rows, &reference.brackets.columns) {
        (TableRows::Unwritten, TableColumns::Whole) => return None,
        (TableRows::Unwritten | TableRows::ThisRow, TableColumns::One(_)) if in_holder => None,
        _ => reference.table,
    };
    respelled(source, &reference, table, TableSpelling::Typed)
}

/// The brackets of `Sales[]`. The reading of old-style formulas tells a table
/// from a name by them, so they are removed after it.
pub(super) fn bare_table_at(tokens: &[Spanned<'_>], index: usize) -> Option<(usize, usize)> {
    let reference = table_ref_at(tokens, index, TableSpelling::Typed)?;
    let is_whole = reference.brackets.rows == TableRows::Unwritten
        && matches!(reference.brackets.columns, TableColumns::Whole);
    (is_whole && reference.table.is_some()).then(|| (tokens[index].end, reference.end))
}

/// The cell beside the formula in the column that is the operand from byte
/// `start` to `end`: `Sales[h]` as `Sales[@h]`. `None` for any other operand,
/// and for a table that `has_several_rows` refuses.
pub(super) fn row_of_column(
    source: &str,
    tokens: &[Spanned<'_>],
    (start, end): (usize, usize),
    has_several_rows: impl Fn(Option<&str>) -> bool,
) -> Option<Respelled> {
    let index = tokens.partition_point(|token| token.start < start);
    let mut reference = table_ref_at(tokens, index, TableSpelling::Typed)?;
    let is_column = reference.brackets.rows == TableRows::Unwritten
        && matches!(reference.brackets.columns, TableColumns::One(_));
    if !is_column || reference.end != end || !has_several_rows(reference.table) {
        return None;
    }
    reference.brackets.rows = TableRows::ThisRow;
    respelled(source, &reference, reference.table, TableSpelling::Typed)
}

pub(super) fn table_ref_to_xlsx(
    source: &str,
    tokens: &[Spanned<'_>],
    index: usize,
    tables: &FormulaTables<'_>,
) -> Option<Respelled> {
    let reference = table_ref_at(tokens, index, TableSpelling::Typed)?;
    respelled(
        source,
        &reference,
        reference.table.or(tables.holder),
        TableSpelling::File,
    )
}
