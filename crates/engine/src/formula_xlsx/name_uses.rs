//! Where a formula uses a name that stands for several values. Excel takes one of them wherever it
//! would take one cell of a range, whether the name stands for cells, a calculation or an array
//! such as `{1,2}` (verified in Excel 16.0.20625).

use super::old_style_reading::stands_for_many;
use super::{edited, identifier, is_qualified, Binding, Edit, Given, TokenSpan, TokenView};
use crate::calc::{parse, Tok};
use crate::eval::Shapes;
use crate::store::names::NamesOnSheet;

/// Any range does: only that it has several cells counts.
const SEVERAL_CELLS: &str = "$A$1:$B$2";

/// Helpers that give their `LAMBDA` a whole row or column at once.
const GIVING_ROWS_OR_COLUMNS: [&str; 2] = ["BYROW", "BYCOL"];

/// The uses of names for several values in a formula, each with its sheet, in text order.
#[derive(Default)]
pub(super) struct NameUses(Vec<TokenSpan>);

impl NameUses {
    /// The uses of the names of the workbook, if given, and of `own_names`, the ones that a `LET`
    /// or `LAMBDA` of the formula declares.
    pub(super) fn find(
        source: &str,
        view: &TokenView<'_, '_>,
        shapes: Shapes<'_>,
        names: Option<NamesOnSheet<'_>>,
        own_names: &[Binding<'_>],
    ) -> Self {
        let names_for_several = names.filter(|known| !known.all_stand_for_one());
        if names_for_several.is_none() && own_names.is_empty() {
            return Self::default();
        }

        let mut search = NameSearch {
            source,
            view,
            shapes,
            names: names_for_several,
            own_names,
            own_values: vec![None; own_names.len()],
            uses: Vec::new(),
        };
        search.uses = (0..view.tokens.len())
            .filter_map(|index| search.use_at(index))
            .collect();
        search.find_own_values();

        Self(search.several_in((0, view.tokens.len())).collect())
    }

    pub(super) fn contains(&self, operand: TokenSpan) -> bool {
        self.0.binary_search(&operand).is_ok()
    }

    /// The edits that put cells in the place of the names in `span`.
    pub(super) fn as_cells<'a>(
        &'a self,
        view: &'a TokenView<'_, '_>,
        span: TokenSpan,
    ) -> impl Iterator<Item = Edit<'static>> + 'a {
        let inside = self.0.iter().filter(move |found| is_inside(**found, span));
        inside.filter_map(|found| cells_in_place_of(view, *found))
    }
}

const fn is_inside(inner: TokenSpan, outer: TokenSpan) -> bool {
    outer.0 <= inner.0 && inner.1 <= outer.1
}

fn cells_in_place_of(view: &TokenView<'_, '_>, name: TokenSpan) -> Option<Edit<'static>> {
    let (from, to) = view.bytes(name.0, name.1)?;
    Some((from, to, SEVERAL_CELLS))
}

/// A use of a name that can stand for several values.
struct NameUse {
    span: TokenSpan,
    name: UsedName,
}

#[derive(Clone, Copy)]
enum UsedName {
    /// A name of the workbook for several values.
    OfWorkbook,
    /// The place among the names that the formula declares itself.
    Own(usize),
}

/// Where a name that the formula declares gets its value.
enum OwnValue {
    Written(TokenSpan),
    /// A row or a column that a helper gives.
    SeveralCells,
    /// The formula doesn't say it, so it counts as one value.
    Unknown,
}

struct NameSearch<'a> {
    source: &'a str,
    view: &'a TokenView<'a, 'a>,
    shapes: Shapes<'a>,
    names: Option<NamesOnSheet<'a>>,
    own_names: &'a [Binding<'a>],
    /// Whether each of `own_names` stands for several values, once that is found.
    own_values: Vec<Option<bool>>,
    uses: Vec<NameUse>,
}

impl NameSearch<'_> {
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
                return Some(NameUse {
                    span: (index, index + 1),
                    name: UsedName::Own(own),
                });
            }
        }

        let names = self.names?;
        let is_after_sheet = index >= 2 && matches!(self.view.tok(index - 1), Some(Tok::Bang));
        let first = if is_after_sheet { index - 2 } else { index };
        let is_several = if is_after_sheet {
            let (from, to) = self.view.bytes(first, index + 1)?;
            let with_sheet = parse(self.source.get(from..to)?).ok()?;
            names.qualified_stands_for_several(&with_sheet)
        } else {
            names.stands_for_several(name)
        };
        is_several.then_some(NameUse {
            span: (first, index + 1),
            name: UsedName::OfWorkbook,
        })
    }

    fn find_own_values(&mut self) {
        let formula = (0, self.view.tokens.len());
        while let Some(own) = self.unknown_in(formula) {
            self.find_own_value(own);
        }
    }

    /// The value of a name can use another name, whose value uses the next, in chains almost as
    /// long as the formula. So the names that wait for another one are on a list: one call inside
    /// the other for each step would run out of stack.
    fn find_own_value(&mut self, first: usize) {
        let mut waiting = vec![first];
        while let Some(&own) = waiting.last() {
            let value = self.own_value(own);
            if let Some(needed) = self.needed_for(&value) {
                waiting.push(needed);
                continue;
            }

            self.own_values[own] = Some(match value {
                OwnValue::Written(span) => self.gives_several(span),
                OwnValue::SeveralCells => true,
                OwnValue::Unknown => false,
            });
            waiting.pop();
        }
    }

    fn needed_for(&self, value: &OwnValue) -> Option<usize> {
        match value {
            OwnValue::Written(span) => self.unknown_in(*span),
            OwnValue::SeveralCells | OwnValue::Unknown => None,
        }
    }

    /// The first own name that `span` uses before it is known what the name stands for.
    fn unknown_in(&self, span: TokenSpan) -> Option<usize> {
        let mut uses = self.uses.iter().filter(|used| is_inside(used.span, span));
        uses.find_map(|used| match used.name {
            UsedName::Own(own) if self.own_values[own].is_none() => Some(own),
            UsedName::Own(_) | UsedName::OfWorkbook => None,
        })
    }

    fn own_value(&self, own: usize) -> OwnValue {
        let Binding { given, end, .. } = self.own_names[own];
        let position = match given {
            Given::Value(span) => return OwnValue::Written(span),
            Given::Parameter(position) => position,
        };
        if let Some(arguments) = self.view.direct_call(end) {
            let argument = arguments.get(position).copied();
            return argument.map_or(OwnValue::Unknown, OwnValue::Written);
        }

        let gets_rows_or_columns = (0..end).any(|index| {
            let mut helpers = GIVING_ROWS_OR_COLUMNS.iter();
            self.view.close(index + 1) == Some(end + 1)
                && helpers.any(|helper| self.view.calls(index, helper))
        });
        if gets_rows_or_columns {
            OwnValue::SeveralCells
        } else {
            OwnValue::Unknown
        }
    }

    fn gives_several(&self, span: TokenSpan) -> bool {
        let names = self.several_in(span);
        let edits: Vec<_> = names
            .filter_map(|name| cells_in_place_of(self.view, name))
            .collect();
        if edits.is_empty() && self.view.is_one_value_or_cell(span) {
            return false;
        }
        let written = self.view.bytes(span.0, span.1);
        let text = written.and_then(|(from, to)| edited(self.source, from, to, &edits));
        text.and_then(|value| parse(&value).ok())
            .is_some_and(|ast| stands_for_many(&ast, self.shapes))
    }

    /// The uses in `span` of names that are known to stand for several values.
    fn several_in(&self, span: TokenSpan) -> impl Iterator<Item = TokenSpan> + '_ {
        let uses = self
            .uses
            .iter()
            .filter(move |used| is_inside(used.span, span));
        let several = uses.filter(|used| match used.name {
            UsedName::OfWorkbook => true,
            UsedName::Own(own) => self.own_values[own] == Some(true),
        });
        several.map(|used| used.span)
    }
}
