//! Another workbook in a formula: a file has its number in the list of links (`[1]Annual!C10`), and
//! Excel shows its file name (`[Budget.xlsx]Annual!C10`).

use sheetwrite_base::a1_notation::excel_quotes_sheet_name;

use super::{lex_tolerant, Spanned, Tok};

/// `source` with the workbook of each reference as `renamed` gives it, or `None` when nothing
/// changes.
pub(crate) fn renamed_workbooks(
    source: &str,
    renamed: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    if !source.contains('[') {
        return None;
    }

    respelled(source, linked_sheet, renamed)
}

/// As [`renamed_workbooks`], for a formula as people write it: with the path of the workbook, or
/// without brackets before a name (`Budget.xlsx!Total`). `renamed` is also asked about the sheets
/// of this workbook, which look the same.
pub(crate) fn renamed_shown_workbooks(
    source: &str,
    renamed: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    respelled(source, shown_workbook, renamed)
}

fn respelled(
    source: &str,
    find: impl for<'a> Fn(&'a [Spanned<'_>], usize) -> Option<LinkedSheet<'a>>,
    mut renamed: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    let tokens = lex_tolerant(source);
    let mut text = String::new();
    let mut copied = 0;
    for index in 0..tokens.len() {
        let linked = find(&tokens, index);
        let new = linked.and_then(|linked| Some((renamed(linked.workbook)?, linked)));
        if let Some((workbook, linked)) = new {
            text.push_str(source.get(copied..linked.start)?);
            text.push_str(&spell(&workbook, linked.sheet));
            copied = linked.end;
        }
    }

    text.push_str(source.get(copied..)?);
    (copied > 0).then_some(text)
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

fn shown_workbook<'a>(tokens: &'a [Spanned<'_>], index: usize) -> Option<LinkedSheet<'a>> {
    if let Some(as_in_files) = linked_sheet(tokens, index) {
        return Some(as_in_files);
    }

    let tok_at = |at: usize| tokens.get(at).and_then(|next| next.tok.as_ref().ok());
    let (Some(Tok::Ident(name, _)), Some(Tok::Bang)) = (tok_at(index), tok_at(index + 1)) else {
        return None;
    };
    let is_sheet_of_workbook = index
        .checked_sub(1)
        .is_some_and(|before| matches!(tok_at(before), Some(Tok::Structured(_))));
    if is_sheet_of_workbook {
        return None;
    }

    let (workbook, sheet) = match name.rfind('[') {
        Some(start) => name[start + 1..].split_once(']')?,
        None => (name.rsplit(['/', '\\']).next()?, ""),
    };
    Some(LinkedSheet {
        start: tokens[index].start,
        end: tokens[index].end,
        workbook,
        sheet,
    })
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
