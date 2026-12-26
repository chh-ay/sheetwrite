//! What the names in a formula stand for. Excel takes one of several values wherever it would take
//! one cell of a range, whether the name stands for cells, a calculation or an array such as
//! `{1,2}` (verified in Excel 16.0.20625).

use super::{
    bindings, identifier, is_qualified, text_gives_several, Binding, Edit, Given, TokenSpan,
    TokenView,
};
use crate::calculate::Shapes;
use crate::formula::parse;
use crate::formula::parse_a1;
use crate::formula::Ast;
use crate::formula::Tok;
use crate::store::names::{NameValues, NamesOnSheet};

/// The names that aren't the formula's own.
#[derive(Clone, Copy)]
pub(super) enum OtherNames<'a> {
    /// Of a workbook. One that isn't defined can stand for several values, as in Excel.
    Of(NamesOnSheet<'a>),
    /// There is no workbook, and each counts as one value.
    One,
    /// There is no workbook, and each can stand for several values.
    Unknown,
}

/// The uses of names in a formula, in text order, unless what they stand for isn't known.
#[derive(Default)]
pub(super) struct NameUses(Vec<NameUse>);

struct NameUse {
    /// The tokens of the name, with its sheet.
    span: TokenSpan,
    values: NameValues,
    /// The place among the names that the formula declares, if it is one of them.
    own: Option<usize>,
}

impl NameUses {
    pub(super) fn find(
        source: &str,
        view: &TokenView<'_, '_>,
        shapes: Shapes<'_>,
        other_names: OtherNames<'_>,
    ) -> Self {
        let search = NameSearch {
            source,
            view,
            other_names,
            own_names: bindings(view.tokens),
        };
        search.uses(shapes)
    }

    /// Whether the operand is a name for several values.
    pub(super) fn stands_for_several(&self, operand: TokenSpan) -> bool {
        let found = self.0.binary_search_by_key(&operand, |used| used.span);
        found.is_ok_and(|index| self.0[index].values != NameValues::One)
    }

    /// The edits that put cells in the place of the names in `span`. Any cells do: only whether
    /// they are one, a line or a block counts.
    pub(super) fn as_cells<'a>(
        &'a self,
        view: &'a TokenView<'_, '_>,
        span: TokenSpan,
    ) -> impl Iterator<Item = Edit<'static>> + 'a {
        let is_inside = move |used: &&NameUse| span.0 <= used.span.0 && used.span.1 <= span.1;
        self.0.iter().filter(is_inside).filter_map(|used| {
            let (from, to) = view.bytes(used.span.0, used.span.1)?;
            let cells = match used.values {
                NameValues::One => "$A$1",
                NameValues::Line => "$A$1:$A$2",
                NameValues::Several => "$A$1:$B$2",
            };
            Some((from, to, cells))
        })
    }
}

struct NameSearch<'a> {
    source: &'a str,
    view: &'a TokenView<'a, 'a>,
    other_names: OtherNames<'a>,
    /// The names that the formula declares itself.
    own_names: Vec<Binding<'a>>,
}

impl NameSearch<'_> {
    fn uses(&self, shapes: Shapes<'_>) -> NameUses {
        let tokens = 0..self.view.tokens.len();
        let mut found = NameUses(tokens.filter_map(|index| self.use_at(index)).collect());

        // The value of a LET name uses only names whose values end before its own.
        let mut values: Vec<_> = (0..)
            .zip(&self.own_names)
            .filter_map(|(own, binding)| match binding.given {
                Given::Value((_, end)) => Some((end, own)),
                Given::Parameter => None,
            })
            .collect();
        values.sort_unstable();

        for (_, own) in values {
            let Given::Value(span) = self.own_names[own].given else {
                continue;
            };
            if !self.value_gives_several(span, &found, shapes) {
                let of_this_name = found.0.iter_mut().filter(|used| used.own == Some(own));
                of_this_name.for_each(|used| used.values = NameValues::One);
            }
        }
        found
    }

    fn value_gives_several(&self, span: TokenSpan, uses: &NameUses, shapes: Shapes<'_>) -> bool {
        if self.view.is_one_value_or_cell(span) {
            return false;
        }

        let edits: Vec<_> = uses.as_cells(self.view, span).collect();
        let written = self.view.bytes(span.0, span.1);
        written.is_none_or(|bytes| text_gives_several(self.source, bytes, &edits, shapes))
    }

    /// The use of a name whose last token is at `index`.
    fn use_at(&self, index: usize) -> Option<NameUse> {
        let tokens = self.view.tokens;
        let name = tokens.get(index).and_then(identifier)?;
        let is_call_or_sheet = matches!(self.view.tok(index + 1), Some(Tok::LParen | Tok::Bang));
        let is_declared_here = self.own_names.iter().any(|own| own.declaration == index);
        if is_call_or_sheet || is_declared_here {
            return None;
        }

        if !is_qualified(tokens, index) {
            let covering = self.own_names.iter().enumerate();
            let innermost = covering
                .filter(|(_, own)| own.covers(index) && own.name.eq_ignore_ascii_case(name))
                .max_by_key(|(_, own)| own.start);
            if let Some((own, _)) = innermost {
                // Excel shows `LAMBDA(v,@v*2)` whatever the LAMBDA is called with.
                return Some(NameUse {
                    span: (index, index + 1),
                    values: NameValues::Several,
                    own: Some(own),
                });
            }
        }

        if parse_a1(name).is_some() {
            return None;
        }
        let is_after_sheet = index >= 2 && matches!(self.view.tok(index - 1), Some(Tok::Bang));
        let first = if is_after_sheet { index - 2 } else { index };
        let (from, to) = self.view.bytes(first, index + 1)?;
        let written = parse(self.source.get(from..to)?).ok()?;
        let values = self.values_of_other(&written)?;

        // The `A` of `A:A` is a column, unless the workbook has such a name.
        let joins = |at| matches!(self.view.tok(at), Some(Tok::Colon | Tok::TrimColon(_)));
        let is_range_end = joins(index + 1) || first.checked_sub(1).is_some_and(joins);
        if is_range_end && values == NameValues::One {
            return None;
        }
        Some(NameUse {
            span: (first, index + 1),
            values,
            own: None,
        })
    }

    /// `None` when `written` isn't a name, or when nothing is known about it.
    fn values_of_other(&self, written: &Ast) -> Option<NameValues> {
        let is_name = matches!(written, Ast::Name(_))
            || matches!(written, Ast::Detached(reference) if matches!(reference.target, Ast::Name(_)));
        if !is_name {
            return None;
        }

        match self.other_names {
            OtherNames::Of(names) => names.values(written),
            OtherNames::One => Some(NameValues::One),
            OtherNames::Unknown => None,
        }
    }
}
