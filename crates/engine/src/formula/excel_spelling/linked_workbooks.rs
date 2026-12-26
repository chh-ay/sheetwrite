//! Another workbook in a formula: a file has its number in the list of links (`[1]Annual!C10`), and
//! Excel shows its file name (`[Budget.xlsx]Annual!C10`).

use sheetwrite_base::place::a1_notation::excel_quotes_sheet_name;

use super::{replaced, Edit};
use crate::formula::Tok;
use crate::formula_help::lex_tolerant;
use crate::formula_help::Spanned;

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
    let changes: Vec<_> = (0..tokens.len())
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

    let is_bang = |at: usize| matches!(tok_at(at), Some(Tok::Bang));

    let tok = tok_at(index)?;
    if let Tok::Ident(name, true) = tok {
        let (workbook, sheet) = name.strip_prefix('[')?.split_once(']')?;
        return is_bang(index + 1).then_some(LinkedSheet {
            start: token.start,
            end: token.end,
            workbook,
            sheet,
        });
    }

    let Tok::Structured(brackets) = tok else {
        return None;
    };

    // Right after a name, brackets hold a table's column, as in `Sales[Price]`.
    let follows_name = index.checked_sub(1).is_some_and(|before| {
        tokens[before].end == token.start
            && matches!(tok_at(before), Some(Tok::Ident(..) | Tok::Structured(_)))
    });
    if follows_name {
        return None;
    }

    let (sheet, last) = match tok_at(index + 1) {
        Some(Tok::Ident(sheet, false)) if is_bang(index + 2) => (sheet.as_ref(), index + 1),
        Some(Tok::Bang) => ("", index),
        Some(_) | None => return None,
    };
    Some(LinkedSheet {
        start: token.start,
        end: tokens[last].end,
        workbook: brackets.strip_prefix('[')?.strip_suffix(']')?,
        sheet,
    })
}
