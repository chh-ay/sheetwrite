//! The linked workbook a reference to another file's sheet names: by its
//! number in a file's list of links (`[1]Annual!C10`), by its file name in
//! the editor (`[Budget.xlsx]Annual!C10`).

use super::{replaced, Edit};
use crate::calc::Tok;
use crate::formula_tokens::{lex_tolerant, Spanned};

/// `source` with the book of each reference to a linked sheet replaced by
/// what `book(book, sheet)` gives, or kept where it gives `None`; `None`
/// when nothing changes. A quoted sheet (`'[1]My Sheet'!A1`) is matched as
/// written and its replacement quoted to match.
pub(crate) fn changed_books(
    source: &str,
    mut book: impl FnMut(&str, &str) -> Option<String>,
) -> Option<String> {
    if !source.contains('[') {
        return None;
    }
    let tokens = lex_tolerant(source);
    let mut books = Vec::new();
    let mut texts = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let Some(linked) = linked_book(source, &tokens, index) else {
            continue;
        };
        let quoted = matches!(token.tok, Ok(Tok::Ident(_, true)));
        let written = source.get(linked.start..linked.end)?;
        let unquoted = if quoted {
            written.replace("''", "'")
        } else {
            written.to_owned()
        };
        if let Some(replacement) = book(&unquoted, linked.sheet) {
            books.push(linked);
            texts.push(if quoted {
                replacement.replace('\'', "''")
            } else {
                replacement
            });
        }
    }
    let edits: Vec<Edit<'_>> = books
        .iter()
        .zip(&texts)
        .map(|(linked, text)| (linked.start, linked.end, text.as_str()))
        .collect();
    replaced(source, &edits)
}

/// A book a reference names: where it is written, between its brackets,
/// and the sheet the reference reads.
struct LinkedBook<'s> {
    start: usize,
    end: usize,
    sheet: &'s str,
}

/// The book the reference at token `index` names; `None` when the token
/// names no book. A bracket token is a book when a sheet name follows it at
/// once and no table name stands before it (`Sales[Amount]`).
fn linked_book<'s>(
    source: &str,
    tokens: &'s [Spanned<'_>],
    index: usize,
) -> Option<LinkedBook<'s>> {
    let token = &tokens[index];
    match &token.tok {
        Ok(Tok::Structured(_)) => {
            let next = tokens.get(index + 1)?;
            let Ok(Tok::Ident(sheet, false)) = &next.tok else {
                return None;
            };
            let after_name = index.checked_sub(1).is_some_and(|previous| {
                tokens[previous].end == token.start
                    && matches!(
                        tokens[previous].tok,
                        Ok(Tok::Ident(..) | Tok::Structured(_))
                    )
            });
            (next.start == token.end && !after_name).then_some(LinkedBook {
                start: token.start + 1,
                end: token.end - 1,
                sheet: sheet.as_ref(),
            })
        }
        Ok(Tok::Ident(name, true)) => {
            let written = source.get(token.start..token.end)?;
            let close = written.strip_prefix("'[")?.find(']')?;
            Some(LinkedBook {
                start: token.start + 2,
                end: token.start + 2 + close,
                sheet: name.split_once(']')?.1,
            })
        }
        _ => None,
    }
}
