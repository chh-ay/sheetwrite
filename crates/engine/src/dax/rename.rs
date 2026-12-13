//! Renames tables, columns and measures in DAX formula text, as Excel
//! updates a model's formulas when one of them is renamed.

use super::bind::is_function_name;
use super::lexer::{spanned_tokens, Spanned, Token};

/// Words that DAX reads as keywords, so a table with that name is quoted.
const KEYWORDS: [&str; 6] = ["VAR", "RETURN", "IN", "NOT", "TRUE", "FALSE"];

/// What a rename changes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rename<'a> {
    /// The table whose name or column changes; empty, with a `column`, for
    /// `[Name]` references without a table: measures, and columns of a
    /// calculated column's own table.
    pub(crate) table: &'a str,
    /// The column or measure to rename; empty to rename the table itself.
    pub(crate) column: &'a str,
    pub(crate) to: &'a str,
}

/// `source` with the references `rename` names renamed; `None` when the
/// text is not DAX syntax, so the caller keeps it as it is.
pub(crate) fn rename_reference(source: &str, rename: Rename<'_>) -> Option<String> {
    let tokens = spanned_tokens(source).ok()?;
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for (index, spanned) in tokens.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|before| tokens.get(before));
        let next = tokens.get(index + 1);
        let Some(replacement) = replacement(spanned, previous, next, rename) else {
            continue;
        };
        out.push_str(&source[copied..spanned.start]);
        out.push_str(&replacement);
        copied = spanned.end;
    }
    out.push_str(&source[copied..]);
    Some(out)
}

/// The new text of one token, if the rename changes it.
fn replacement(
    spanned: &Spanned,
    previous: Option<&Spanned>,
    next: Option<&Spanned>,
    rename: Rename<'_>,
) -> Option<String> {
    let same = |name: &str, wanted: &str| crate::tables::same_name(name, wanted);
    if rename.column.is_empty() {
        let is_call = next.is_some_and(|after| after.token == Token::OpenParen);
        return match &spanned.token {
            Token::QuotedTable(name) if same(name, rename.table) => Some(quoted_table(rename.to)),
            Token::Word(name) if !is_call && same(name, rename.table) => {
                Some(table_name(rename.to))
            }
            Token::Number(_)
            | Token::Text(_)
            | Token::Word(_)
            | Token::QuotedTable(_)
            | Token::Bracketed(_)
            | Token::Operator(_)
            | Token::OpenParen
            | Token::CloseParen
            | Token::OpenBrace
            | Token::CloseBrace
            | Token::Comma => None,
        };
    }
    let Token::Bracketed(name) = &spanned.token else {
        return None;
    };
    let owner = previous.and_then(|before| match &before.token {
        Token::Word(owner) | Token::QuotedTable(owner) => Some(owner.as_ref()),
        Token::Number(_)
        | Token::Text(_)
        | Token::Bracketed(_)
        | Token::Operator(_)
        | Token::OpenParen
        | Token::CloseParen
        | Token::OpenBrace
        | Token::CloseBrace
        | Token::Comma => None,
    });
    let owner_matches = owner.map_or(rename.table.is_empty(), |found| {
        !rename.table.is_empty() && same(found, rename.table)
    });
    (owner_matches && same(name, rename.column))
        .then(|| format!("[{}]", rename.to.replace(']', "]]")))
}

/// A table name as a reference writes it: bare when it is a plain word
/// DAX does not read as anything else, quoted otherwise.
fn table_name(name: &str) -> String {
    let plain = name
        .chars()
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
        && !KEYWORDS
            .iter()
            .any(|keyword| keyword.eq_ignore_ascii_case(name))
        && !is_function_name(name);
    if plain {
        name.to_owned()
    } else {
        quoted_table(name)
    }
}

fn quoted_table(name: &str) -> String {
    format!("'{}'", name.replace('\'', "''"))
}
