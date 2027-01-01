use super::bind::is_function_name;
use super::lexer::{spanned_tokens, Spanned, Token};

/// A table with one of these names is quoted.
const KEYWORDS: [&str; 6] = ["VAR", "RETURN", "IN", "NOT", "TRUE", "FALSE"];

/// What a formula of the data model names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DaxName<'f> {
    Table(&'f str),
    /// A word that stands alone: a table if there is one with this name, or else a variable.
    TableOrVariable(&'f str),
    Column {
        table: &'f str,
        column: &'f str,
    },
    /// `[Name]` without a table: a measure, or a column of the formula's own table.
    MeasureOrColumn(&'f str),
}

pub(crate) type NewName<'r> = dyn FnMut(DaxName<'_>) -> Option<String> + 'r;

/// The formula with the names that `replace` gives, without quotes or brackets, in place of its own.
/// `None` for a name keeps it. All are replaced at once, so two of them can trade places. `None`
/// for a text that is no DAX.
pub(crate) fn with_names(source: &str, replace: &mut NewName<'_>) -> Option<String> {
    let tokens = spanned_tokens(source).ok()?;
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for (index, spanned) in tokens.iter().enumerate() {
        let before = index.checked_sub(1).and_then(|place| tokens.get(place));
        let Some(name) = name_of(&spanned.token, before, tokens.get(index + 1)) else {
            continue;
        };
        let Some(new) = replace(name) else {
            continue;
        };

        out.push_str(&source[copied..spanned.start]);
        out.push_str(&match name {
            DaxName::Table(_) | DaxName::TableOrVariable(_) => table_name(&new),
            DaxName::Column { .. } | DaxName::MeasureOrColumn(_) => {
                format!("[{}]", new.replace(']', "]]"))
            }
        });
        copied = spanned.end;
    }

    out.push_str(&source[copied..]);
    Some(out)
}

fn name_of<'t>(
    token: &'t Token,
    before: Option<&'t Spanned>,
    after: Option<&Spanned>,
) -> Option<DaxName<'t>> {
    match token {
        Token::QuotedTable(name) => Some(DaxName::Table(name)),
        Token::Word(name) => match after.map(|next| &next.token) {
            Some(Token::OpenParen) => None,
            Some(Token::Bracketed(_)) => Some(DaxName::Table(name)),
            _ => (!is_keyword(name)).then_some(DaxName::TableOrVariable(name)),
        },
        Token::Bracketed(column) => Some(match before.map(|previous| &previous.token) {
            Some(Token::Word(table) | Token::QuotedTable(table)) => {
                DaxName::Column { table, column }
            }
            _ => DaxName::MeasureOrColumn(column),
        }),
        Token::Number(_)
        | Token::Text(_)
        | Token::Operator(_)
        | Token::OpenParen
        | Token::CloseParen
        | Token::OpenBrace
        | Token::CloseBrace
        | Token::Comma => None,
    }
}

fn is_keyword(word: &str) -> bool {
    KEYWORDS
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(word))
}

/// A name is bare when it is a plain word DAX does not read as anything else, and quoted otherwise.
/// Excel also wants quotes around letters beyond ASCII.
fn table_name(name: &str) -> String {
    let plain = name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
        && !is_keyword(name)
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

#[cfg(test)]
mod tests;
