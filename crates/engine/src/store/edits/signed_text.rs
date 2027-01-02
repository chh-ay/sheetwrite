//! Texts that begin with `+`, `-` or `@`, which can be formulas without a `=`.

use std::borrow::Cow;

use sheetwrite_base::CellPos;
use sheetwrite_document::{CellInput, EntryNote, Formula, SheetId};

use crate::calc::{
    bind_defined_names, is_external_sheet, parse, resolve_structured_refs, workbook_name_key, Ast,
    WrittenName, WrittenTableRef, LAMBDA_CALL,
};
use crate::eval::text_entry::TypedInput;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::AbsCellKey;

/// `SUM(A1)`, but not `A1` or `anna`.
fn begins_with_call(text: &str) -> bool {
    let is_in_name = |sign: char| sign.is_alphanumeric() || matches!(sign, '.' | '_');
    let after_name = text.trim_start_matches(is_in_name);
    after_name.len() < text.len() && after_name.starts_with('(')
}

/// `+1:30`, which Excel refuses, unlike `-1:30`, `+$1:$30` and `+(1:30)`.
fn has_plus_before_row(text: &str) -> bool {
    text.strip_prefix('+').is_some_and(|rows| {
        let after_row = rows.trim_start_matches(|sign: char| sign.is_ascii_digit());
        after_row.len() < rows.len() && after_row.starts_with(':')
    })
}

/// `+49-170-1234567`.
fn looks_like_phone_number(text: &str) -> bool {
    let Some(number) = text.strip_prefix('+') else {
        return false;
    };
    let is_allowed = |byte: u8| byte.is_ascii_digit() || byte == b'-';
    number.bytes().all(is_allowed) && number.matches('-').count() >= 2
}

/// True for `- milk`, false for `-1.5E3`: the only letter in a number is its exponent's.
fn has_word(text: &str) -> bool {
    text.contains(|sign: char| sign.is_alphabetic() && !matches!(sign, 'e' | 'E'))
}

fn has_node(ast: &Ast, is_wanted: &dyn Fn(&Ast) -> bool) -> bool {
    is_wanted(ast) || ast.any_child(&mut |child| has_node(child, is_wanted))
}

const fn is_number_or_operator(ast: &Ast) -> bool {
    matches!(
        ast,
        Ast::Num(_)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::Chain(..)
    )
}

/// A cell of a linked workbook that isn't there, or a table or column that isn't.
fn is_unknown_reference(ast: &Ast) -> bool {
    if let Ast::Detached(reference) = ast {
        return !matches!(reference.target, Ast::Name(_));
    }
    matches!(ast, Ast::UnresolvedStructured(_))
}

impl CellStore {
    /// The formula that a text with a sign is, or `None` where it stays a text. It is never
    /// refused. `runs_words` is false for a text from another program, where only numbers
    /// calculate.
    pub(super) fn signed_input(
        &self,
        text: &str,
        sheet_id: &SheetId,
        at: CellPos,
        runs_words: bool,
    ) -> Option<TypedInput> {
        let body = match text.as_bytes().first()? {
            b'+' | b'-' => text,
            b'@' => text.strip_prefix('@').filter(|own| begins_with_call(own))?,
            _ => return None,
        };

        if has_plus_before_row(body) {
            return None;
        }
        // A pasted list with dashes is long, and reading it as formulas costs most of the edit.
        if !runs_words && has_word(body) {
            return None;
        }

        let source = format!("={}", body.trim_end());
        Formula::new(&source)?;
        let ast = parse(&source).ok()?;
        let has_only_numbers = !has_node(&ast, &|node| !is_number_or_operator(node));
        if !has_only_numbers && !(runs_words && self.knows_all_words(ast, sheet_id, at)) {
            return None;
        }

        let is_like_phone_number = has_only_numbers && looks_like_phone_number(body.trim_end());
        Some(TypedInput {
            note: is_like_phone_number.then_some(EntryNote::LikeASum),
            ..CellInput::Formula(Cow::Owned(source)).into()
        })
    }

    /// True also without any word, as in `+TRUE`.
    fn knows_all_words(&self, ast: Ast, sheet_id: &SheetId, at: CellPos) -> bool {
        let Some(sheet) = self.tabs.with_id(sheet_id) else {
            return false;
        };
        let Ok(mut placed) = self.resolve_sheets(ast) else {
            return false;
        };

        let (row, column) = (at.row.index(), at.col.index());
        let tables = &self.bindings.tables;
        let bind = |written: &WrittenTableRef<'_>, sheet: SheetHandle, row: u32, column: u32| {
            tables.bind(written, AbsCellKey { sheet, row, column })
        };
        resolve_structured_refs(&mut placed, sheet, row, column, &bind);

        // The names of a LET or a LAMBDA are not asked for.
        let mut is_known = true;
        let bound = bind_defined_names(placed, &mut |written| {
            is_known &= self.knows_name(&written, sheet);
            None
        });
        is_known && !has_node(&bound, &is_unknown_reference)
    }

    fn knows_name(&self, written: &WrittenName<'_>, sheet: SheetHandle) -> bool {
        let names = &self.bindings.names;
        let key = workbook_name_key(written.name);
        if let Some(reference) = written.on_sheet {
            let sheet_name = &reference.sheet.name;
            let own_sheet = (!is_external_sheet(sheet_name))
                .then(|| self.sheet_called(sheet_name))
                .flatten();
            return match own_sheet {
                Some(named) => names.defines_on(&key, named),
                None => reference
                    .written_name()
                    .is_some_and(|linked| names.defines(&workbook_name_key(&linked))),
            };
        }

        if written.is_called {
            return written.name == LAMBDA_CALL
                || self.has_custom_function(written.name)
                || names.formula_id(written.name, sheet).is_some();
        }
        names.defines_on(&key, sheet) || self.bindings.tables.named(written.name).is_some()
    }
}
