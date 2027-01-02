//! The defined names in the text of a formula, each with its sheet, to write them in another form.

use sheetwrite_base::same_local_name;

use super::{bindings, identifier, is_declared, lex_tolerant, parse, Ast, Binding, Spanned, Tok};

/// A use of a name that LET and LAMBDA don't declare.
pub(crate) struct WrittenUse<'a> {
    pub(crate) name: &'a str,
    /// As in `Notes!Rate`, without its quotes.
    pub(crate) sheet: Option<&'a str>,
    /// As in `Rate(3)`.
    pub(crate) is_called: bool,
    declared: &'a [Binding<'a>],
    index: usize,
}

impl WrittenUse<'_> {
    /// Whether `name` alone would be a variable in this place.
    pub(crate) fn is_variable(&self, name: &str) -> bool {
        let mut covering = self.declared.iter().filter(|own| own.covers(self.index));
        covering.any(|own| same_local_name(own.name, name))
    }
}

/// `new_form` gives a use its new text, `None` where it stays. Returns `None` when all stay.
pub(crate) fn rewrite_names(
    source: &str,
    new_form: &dyn Fn(&WrittenUse<'_>) -> Option<String>,
) -> Option<String> {
    let tokens = lex_tolerant(source);
    let declared = bindings(&tokens);

    let mut rewritten = String::new();
    let mut copied = 0;
    for index in 0..tokens.len() {
        let Some(place) = NamePlace::at(source, &tokens, index) else {
            continue;
        };
        if place.sheet.is_none() && is_declared(&declared, index, place.name) {
            continue;
        }

        let used = WrittenUse {
            name: place.name,
            sheet: place.sheet.as_deref(),
            is_called: place.is_called,
            declared: &declared,
            index,
        };
        if let Some(text) = new_form(&used) {
            rewritten.push_str(&source[copied..place.start]);
            rewritten.push_str(&text);
            copied = tokens[index].end;
        }
    }

    (copied > 0).then(|| rewritten + &source[copied..])
}

struct NamePlace<'a> {
    name: &'a str,
    sheet: Option<String>,
    start: usize,
    is_called: bool,
}

impl<'a> NamePlace<'a> {
    /// `None` unless the token at `index` is the last one of a name of this workbook, or of a
    /// function.
    fn at(source: &str, tokens: &'a [Spanned<'_>], index: usize) -> Option<Self> {
        let token = &tokens[index];
        let name = identifier(token)?;
        let is_before = |tok: &Tok<'_>| matches!(tokens.get(index + 1), Some(next) if next.tok.as_ref() == Ok(tok));
        let is_table = matches!(tokens.get(index + 1), Some(next) if matches!(next.tok, Ok(Tok::Structured(_))));
        if is_before(&Tok::Bang) || is_table {
            return None;
        }
        let is_called = is_before(&Tok::LParen);

        let before = |distance: usize| index.checked_sub(distance).map(|at| &tokens[at]);
        if !matches!(before(1), Some(mark) if matches!(mark.tok, Ok(Tok::Bang))) {
            return Some(Self {
                name,
                sheet: None,
                start: token.start,
                is_called,
            });
        }

        let qualifier = before(2)?;
        // `[Budget.xlsx]Annual!Total` is a name of the other workbook.
        let is_of_other = matches!(before(3), Some(book)
            if book.end == qualifier.start && matches!(book.tok, Ok(Tok::Structured(_))));
        let written = source.get(qualifier.start..token.end)?;
        let Ok(Ast::Detached(reference)) = parse(written) else {
            return None;
        };
        (!is_of_other && matches!(reference.target, Ast::Name(_))).then(|| Self {
            name,
            sheet: Some(reference.sheet.name.clone()),
            start: qualifier.start,
            is_called,
        })
    }
}
