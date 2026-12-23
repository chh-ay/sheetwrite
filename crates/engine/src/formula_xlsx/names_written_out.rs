//! A formula with the kind of value in the place of each name, for the question whether Excel must
//! read it as a dynamic array. `=SUM(Prices*2)` needs the mark for the same reason as
//! `=SUM(A1:A5*2)`.

use super::old_style_reading::stands_for_many;
use super::{
    bindings, edited, identifier, is_qualified, replaced, Binding, Edit, Given, TokenSpan,
    TokenView,
};
use crate::calc::{parse, Ast, Tok};
use crate::eval::Shapes;
use crate::store::names::{NameValues, NamesOnSheet};

/// Any range and any array do: only their kind counts.
const SEVERAL_CELLS: &str = "$A$1:$B$2";
const ARRAY_CONSTANT: &str = "{1,2}";

/// Helpers that give their `LAMBDA` a whole row or column at once.
const GIVING_ROWS_OR_COLUMNS: [&str; 2] = ["BYROW", "BYCOL"];

/// `source` with a range or an array in the place of each name that stands for several values: a
/// name of the workbook, of a `LET` or of a `LAMBDA`. `None` when it has none.
pub(super) fn with_names_written_out(
    source: &str,
    view: &TokenView<'_, '_>,
    shapes: Shapes<'_>,
    names: Option<NamesOnSheet<'_>>,
) -> Option<String> {
    let names_for_several = names.filter(|known| !known.all_stand_for_one());
    let own_names = bindings(view.tokens);
    if names_for_several.is_none() && own_names.is_empty() {
        return None;
    }

    let mut writer = NameWriter {
        source,
        view,
        shapes,
        names: names_for_several,
        own_values: vec![None; own_names.len()],
        own_names,
    };
    let edits = writer.edits((0, view.tokens.len()));
    replaced(source, &edits)
}

struct NameWriter<'a> {
    source: &'a str,
    view: &'a TokenView<'a, 'a>,
    shapes: Shapes<'a>,
    names: Option<NamesOnSheet<'a>>,
    /// What each of `own_names` stands for, once it was asked.
    own_values: Vec<Option<NameValues>>,
    /// The names that the formula declares itself.
    own_names: Vec<Binding<'a>>,
}

impl NameWriter<'_> {
    fn edits(&mut self, (start, end): TokenSpan) -> Vec<Edit<'static>> {
        let mut edits = Vec::new();
        for index in start..end {
            let text = match self.values_at(index) {
                NameValues::One => continue,
                NameValues::Many => SEVERAL_CELLS,
                NameValues::ArrayConstant => ARRAY_CONSTANT,
            };
            if let Some((from, to)) = self.view.bytes(self.first_token(index), index + 1) {
                edits.push((from, to, text));
            }
        }
        edits
    }

    /// What the name at token `index` stands for. Any other token stands for one value.
    fn values_at(&mut self, index: usize) -> NameValues {
        let tokens = self.view.tokens;
        let Some(name) = tokens.get(index).and_then(identifier) else {
            return NameValues::One;
        };
        let is_called = matches!(self.view.tok(index + 1), Some(Tok::LParen));
        let is_declared_here = self.own_names.iter().any(|own| own.declaration == index);
        if is_called || is_declared_here {
            return NameValues::One;
        }

        if !is_qualified(tokens, index) {
            let covering = self.own_names.iter().enumerate();
            let innermost = covering
                .filter(|(_, own)| own.covers(index) && own.name.eq_ignore_ascii_case(name))
                .max_by_key(|(_, own)| own.start);
            if let Some((own, _)) = innermost {
                return self.values_of_own_name(own);
            }
        }
        self.workbook_values((self.first_token(index), index + 1))
    }

    /// The first token of the name at token `index`, with its sheet or workbook: `Sheet1!Prices`.
    fn first_token(&self, index: usize) -> usize {
        if index >= 2 && matches!(self.view.tok(index - 1), Some(Tok::Bang)) {
            index - 2
        } else {
            index
        }
    }

    fn workbook_values(&self, span: TokenSpan) -> NameValues {
        let Some(names) = self.names else {
            return NameValues::One;
        };
        let written = self.view.bytes(span.0, span.1);
        let text = written.and_then(|(from, to)| self.source.get(from..to));
        let operand = text.and_then(|name| parse(name).ok());
        operand.map_or(NameValues::One, |ast| names.values(&ast))
    }

    fn values_of_own_name(&mut self, own: usize) -> NameValues {
        if let Some(known) = self.own_values[own] {
            return known;
        }

        let Binding { given, end, .. } = self.own_names[own];
        let values = match given {
            Given::Value(span) => self.values_of(span),
            Given::Parameter(position) => self.parameter_values(position, end),
        };
        self.own_values[own] = Some(values);
        values
    }

    /// What a `LAMBDA` that ends at token `end` gets for the parameter at `position`, as far as
    /// the formula says it.
    fn parameter_values(&mut self, position: usize, end: usize) -> NameValues {
        if let Some(arguments) = self.view.direct_call(end) {
            let argument = arguments.get(position).copied();
            return argument.map_or(NameValues::One, |span| self.values_of(span));
        }

        let gets_rows_or_columns = (0..end).any(|index| {
            let mut helpers = GIVING_ROWS_OR_COLUMNS.iter();
            self.view.close(index + 1) == Some(end + 1)
                && helpers.any(|helper| self.view.calls(index, helper))
        });
        if gets_rows_or_columns {
            NameValues::Many
        } else {
            NameValues::One
        }
    }

    fn values_of(&mut self, span: TokenSpan) -> NameValues {
        let edits = self.edits(span);
        let written = self.view.bytes(span.0, span.1);
        let text = written.and_then(|(from, to)| edited(self.source, from, to, &edits));
        match text.and_then(|value| parse(&value).ok()) {
            Some(Ast::Array(_)) => NameValues::ArrayConstant,
            Some(ast) if stands_for_many(&ast, self.shapes) => NameValues::Many,
            _ => NameValues::One,
        }
    }
}
