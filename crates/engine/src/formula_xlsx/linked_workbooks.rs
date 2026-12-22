//! Another workbook in a formula: a file has its number in the list of links (`[1]Annual!C10`), and
//! Excel shows its file name (`[Budget.xlsx]Annual!C10`).

use sheetwrite_base::a1_notation::excel_quotes_sheet_name;

use super::{replaced, Edit};
use crate::calc::Tok;
use crate::formula_tokens::{lex_tolerant, Spanned};

/// `source` with the workbook of each reference as `renamed` gives it, or `None` when nothing
/// changes.
pub(crate) fn renamed_workbooks(
    source: &str,
    mut renamed: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    if !source.contains('[') {
        return None;
    }

    let tokens = lex_tolerant(source);
    let changes: Vec<(usize, usize, String)> = (0..tokens.len())
        .filter_map(|index| {
            let linked = linked_sheet(&tokens, index)?;
            let workbook = renamed(linked.workbook)?;
            Some((linked.start, linked.end, spell(&workbook, linked.sheet)))
        })
        .collect();

    let edits: Vec<Edit<'_>> = changes
        .iter()
        .map(|(start, end, text)| (*start, *end, text.as_str()))
        .collect();
    replaced(source, &edits)
}

fn spell(workbook: &str, sheet: &str) -> String {
    // Without a sheet, a name of the other workbook follows.
    let text = if sheet.is_empty() {
        workbook.to_owned()
    } else {
        format!("[{workbook}]{sheet}")
    };

    if excel_quotes_sheet_name(&text) {
        format!("'{}'", text.replace('\'', "''"))
    } else {
        text
    }
}

/// What stands before the `!` of a reference to another workbook.
struct LinkedSheet<'a> {
    start: usize,
    end: usize,
    workbook: &'a str,
    sheet: &'a str,
}

fn linked_sheet<'a>(tokens: &'a [Spanned<'_>], index: usize) -> Option<LinkedSheet<'a>> {
    let token = tokens.get(index)?;
    let tok_at = |at: usize| tokens.get(at).and_then(|next| next.tok.as_ref().ok());

    match token.tok.as_ref().ok()? {
        Tok::Ident(name, true) if matches!(tok_at(index + 1), Some(Tok::Bang)) => {
            let (workbook, sheet) = name.strip_prefix('[')?.split_once(']')?;
            Some(LinkedSheet {
                start: token.start,
                end: token.end,
                workbook,
                sheet,
            })
        }
        Tok::Structured(brackets) => {
            // Right after a name, brackets hold a table's column, as in `Sales[Price]`.
            let follows_name = index.checked_sub(1).is_some_and(|before| {
                tokens[before].end == token.start
                    && matches!(tok_at(before), Some(Tok::Ident(..) | Tok::Structured(_)))
            });
            if follows_name {
                return None;
            }

            let (sheet, last) = match tok_at(index + 1)? {
                Tok::Bang => ("", index),
                Tok::Ident(sheet, false) if matches!(tok_at(index + 2), Some(Tok::Bang)) => {
                    (sheet.as_ref(), index + 1)
                }
                _ => return None,
            };
            Some(LinkedSheet {
                start: token.start,
                end: tokens[last].end,
                workbook: brackets.strip_prefix('[')?.strip_suffix(']')?,
                sheet,
            })
        }
        _ => None,
    }
}
