//! How Excel without dynamic arrays reads a formula: where it cuts a range or
//! an array to one value. Dynamic-array Excel shows an `@` there, and an import
//! of such a file writes it.

use super::{add_edit, edited, Edit, TokenView};
use crate::calc::{lookup_func, parse, value_args, Ast, Func, TableColumns, Tok};
use crate::eval::{ast_produces_array, expand_let_reachable_ast, Shapes};

/// Where an operand stands for Excel's legacy evaluation, which reads a
/// formula without dynamic-array metadata: the value, reference and array
/// operand classes of [MS-XLS] 2.2.2 (formulas).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    /// The formula's result, an operator's operand or an argument that takes
    /// one value: a range or an array here is intersected.
    Value,
    /// The same inside an argument that takes a range, as in
    /// `SUM(COUNTIF(A1:A9,{4,6}))`: a range is intersected, an array is not.
    InnerValue,
    /// An argument that takes a range as it is, such as SUM's.
    Reference,
    /// An argument that Excel evaluates as an array, such as SUMPRODUCT's:
    /// nothing inside it is intersected.
    Array,
}

impl Position {
    /// Where an operator's operand stands when the operator is here.
    const fn of_operand(self) -> Self {
        match self {
            Self::Array => Self::Array,
            Self::Value => Self::Value,
            Self::InnerValue | Self::Reference => Self::InnerValue,
        }
    }
}

/// Excel's functions that can return a range of several cells whatever their
/// arguments; legacy evaluation intersects each call at a value position, as
/// `=@INDEX(A1:A10,B1)` shows ([functions that return ranges or
/// arrays](https://support.microsoft.com/en-us/office/excel-functions-that-return-ranges-or-arrays-7d1970e2-cbaa-4279-b59c-b9dd3900fc69)).
const REFERENCE_FUNCTIONS: [&str; 3] = ["INDEX", "INDIRECT", "OFFSET"];

/// Functions that Excel reduces to one value even where a range is taken.
const ONE_VALUE_FUNCTIONS: [&str; 5] = ["COLUMN", "FILTERXML", "IFERROR", "IFNA", "ROW"];

const CHOICE_FUNCTIONS: [&str; 4] = ["CHOOSE", "IF", "IFS", "SWITCH"];

/// Excel's functions that can return a range or an array: they never run once
/// for each element of an array constant.
const RANGE_OR_ARRAY_RESULTS: [&str; 30] = [
    "CELL",
    "DROP",
    "EXPAND",
    "FILTERXML",
    "GROWTH",
    "HLOOKUP",
    "HYPERLINK",
    "INDEX",
    "INDIRECT",
    "LINEST",
    "LOGEST",
    "MAKEARRAY",
    "MUNIT",
    "OFFSET",
    "RANDARRAY",
    "REGEXEXTRACT",
    "SEQUENCE",
    "SORT",
    "SORTBY",
    "TAKE",
    "TEXTSPLIT",
    "TOCOL",
    "TOROW",
    "TREND",
    "TRIMRANGE",
    "UNIQUE",
    "VLOOKUP",
    "WRAPCOLS",
    "WRAPROWS",
    "XLOOKUP",
];

/// A function's name, then the first and last index of its arguments that
/// Excel evaluates as arrays.
type ArrayArguments = (&'static str, u8, u8);

/// The arguments that Excel evaluates as arrays even in a legacy formula, so
/// nothing inside them is intersected: SUMPRODUCT's, the matrix and paired
/// statistics functions', LOOKUP's vectors and INDEX's array (the
/// array-class parameters of Excel's function table).
const ARRAY_ARGUMENTS: [ArrayArguments; 39] = [
    ("AGGREGATE", 2, u8::MAX),
    ("CHISQ.TEST", 0, u8::MAX),
    ("CHITEST", 0, u8::MAX),
    ("CORREL", 0, u8::MAX),
    ("COVAR", 0, u8::MAX),
    ("COVARIANCE.P", 0, u8::MAX),
    ("COVARIANCE.S", 0, u8::MAX),
    ("F.TEST", 0, u8::MAX),
    ("FILTER", 0, 1),
    ("FORECAST", 1, u8::MAX),
    ("FORECAST.LINEAR", 1, u8::MAX),
    ("FREQUENCY", 0, u8::MAX),
    ("FTEST", 0, u8::MAX),
    ("GROWTH", 0, 2),
    ("INDEX", 0, 0),
    ("INTERCEPT", 0, u8::MAX),
    ("IRR", 0, 0),
    ("LINEST", 0, 2),
    ("LOGEST", 0, 2),
    ("LOOKUP", 1, u8::MAX),
    ("MDETERM", 0, u8::MAX),
    ("MINVERSE", 0, u8::MAX),
    ("MIRR", 0, 0),
    ("MMULT", 0, u8::MAX),
    ("MODE", 0, u8::MAX),
    ("MODE.MULT", 0, u8::MAX),
    ("MODE.SNGL", 0, u8::MAX),
    ("PEARSON", 0, u8::MAX),
    ("PROB", 0, 1),
    ("RSQ", 0, u8::MAX),
    ("SLOPE", 0, u8::MAX),
    ("STEYX", 0, u8::MAX),
    ("SUMPRODUCT", 0, u8::MAX),
    ("SUMX2MY2", 0, u8::MAX),
    ("SUMX2PY2", 0, u8::MAX),
    ("SUMXMY2", 0, u8::MAX),
    ("T.TEST", 0, 1),
    ("TREND", 0, 2),
    ("TTEST", 0, 1),
];

/// Whether Excel evaluates the argument at `index` of a call of `name` as an
/// array ([`ARRAY_ARGUMENTS`]).
fn array_argument(name: &str, index: usize) -> bool {
    ARRAY_ARGUMENTS.iter().any(|&(function, first, last)| {
        function == name && usize::from(first) <= index && index <= usize::from(last)
    })
}

fn argument_position(name: &str, func: Option<Func>, index: usize, call: Position) -> Position {
    if call == Position::Array || array_argument(name, index) {
        return Position::Array;
    }
    let chosen = match name {
        "IF" | "CHOOSE" | "SWITCH" => index > 0,
        "IFS" => index % 2 == 1,
        _ => false,
    };
    if chosen && call == Position::Reference {
        return Position::Reference;
    }
    if CHOICE_FUNCTIONS.contains(&name) || matches!(name, "IFERROR" | "IFNA") {
        return Position::InnerValue;
    }
    let takes_value = match name {
        "INDIRECT" | "TRANSPOSE" => true,
        "INDEX" | "OFFSET" => index > 0,
        "REDUCE" | "SCAN" => false,
        _ => func.is_some_and(|known| value_args(known).takes(index)),
    };
    if !takes_value {
        Position::Reference
    } else if RANGE_OR_ARRAY_RESULTS.contains(&name) {
        Position::Value
    } else {
        call.of_operand()
    }
}

/// Whether a parsed operand can stand for more than one value: a range of
/// several cells, a table column, a spill or an array of several values.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is as the shape check says; listing them adds nothing"
)]
fn stands_for_many(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Range(row_start, col_start, row_end, col_end, _)
        | Ast::AbsRange(_, row_start, col_start, row_end, col_end, _) => {
            row_start != row_end || col_start != col_end
        }
        Ast::SheetRange(range) => {
            range.row_start != range.row_end || range.col_start != range.col_end
        }
        Ast::UnresolvedStructured(reference) => {
            reference.brackets.rows.spans_rows()
                || !matches!(reference.brackets.columns, TableColumns::One(_))
        }
        Ast::Array(array) => array.values.len() > 1,
        // A LET is what its last argument gives, not what its names hold.
        Ast::Func(Func::Let, ..) => expand_let_reachable_ast(ast)
            .map_or(true, |expanded| stands_for_many(&expanded, shapes)),
        _ => ast_produces_array(ast, shapes),
    }
}

/// An `@` that a formula writes.
struct ExplicitIntersection {
    /// The byte where the `@` is.
    at: usize,
    /// Whether legacy evaluation intersects its operand anyway: it stands at
    /// a value position and can stand for more than one value, so a legacy
    /// import puts the `@` back.
    restored: bool,
}

/// How Excel's legacy evaluation reads a formula: where it intersects, which
/// dynamic-array Excel shows with `@` ([implicit intersection
/// operator](https://support.microsoft.com/en-us/office/implicit-intersection-operator-ce3be07b-0101-4450-a24e-c1c999be2b34)).
pub(super) struct LegacyReading {
    /// The operands that legacy evaluation intersects and that have no `@`.
    pub(super) implicit: Vec<ImplicitIntersection>,
    /// The `@` the formula writes.
    explicit: Vec<ExplicitIntersection>,
}

/// An operand that legacy evaluation intersects and that has no `@`.
pub(super) struct ImplicitIntersection {
    /// The byte where the operand starts.
    pub(super) start: usize,
    /// The byte where the operand ends.
    pub(super) end: usize,
    /// Whether `@` needs parentheses to take all of the operand, an
    /// intersection such as `A1:C3 B2:D4`.
    grouped: bool,
}

impl LegacyReading {
    /// The reading of the formula in `view`, or `None` when its tokens are
    /// not one formula that this reading follows.
    pub(super) fn of(view: &TokenView<'_, '_>, source: &str, shapes: Shapes<'_>) -> Option<Self> {
        if view.tokens.iter().any(|token| token.tok.is_err()) {
            return None;
        }
        let mut walk = LegacyWalk {
            view,
            source,
            shapes,
            reading: Self {
                implicit: Vec::new(),
                explicit: Vec::new(),
            },
            bound_names: Vec::new(),
        };
        walk.expression(0, view.tokens.len(), Position::Value)?;
        Some(walk.reading)
    }

    /// Whether Excel must read the formula as a dynamic array: legacy
    /// evaluation would intersect an operand that has no `@`.
    pub(super) const fn is_dynamic(&self) -> bool {
        !self.implicit.is_empty()
    }

    /// Whether a legacy import puts back the `@` at byte `at`.
    pub(super) fn restores(&self, at: usize) -> bool {
        self.explicit
            .iter()
            .any(|explicit| explicit.at == at && explicit.restored)
    }

    /// The `@` to insert before each intersected operand from byte `from`
    /// to byte `to`.
    pub(super) fn insertions(&self, from: usize, to: usize) -> Vec<Edit<'static>> {
        let mut edits = Vec::new();
        for &ImplicitIntersection {
            start,
            end,
            grouped,
        } in &self.implicit
        {
            if start < from || end > to {
                continue;
            }
            add_edit(&mut edits, (start, start, if grouped { "@(" } else { "@" }));
            if grouped {
                add_edit(&mut edits, (end, end, ")"));
            }
        }
        edits
    }
}

/// The walk behind [`LegacyReading::of`], from the formula's result inward.
struct LegacyWalk<'a, 'n> {
    view: &'a TokenView<'a, 'a>,
    source: &'a str,
    shapes: Shapes<'n>,
    reading: LegacyReading,
    /// The names that the LETs and LAMBDAs around this place define. Excel
    /// reduces each to one value where a function or operator takes one, as
    /// `LAMBDA(a,v,@a+@v)` shows.
    bound_names: Vec<String>,
}

impl LegacyWalk<'_, '_> {
    /// The tokens from `start` to `end` as one expression at `position`. An
    /// empty argument is an expression with nothing to intersect.
    fn expression(&mut self, start: usize, end: usize, position: Position) -> Option<()> {
        if start == end {
            return Some(());
        }
        let mut operands = Vec::new();
        let mut at = start;
        loop {
            let operand_end = self.view.operand_end(at).filter(|&found| found <= end)?;
            operands.push((at, operand_end));
            if operand_end == end {
                break;
            }
            let binary = matches!(
                self.view.tok(operand_end),
                Some(Tok::Op('+' | '-' | '*' | '/' | '^' | '&') | Tok::Cmp(_))
            );
            if !binary {
                return None;
            }
            at = operand_end + 1;
        }

        let each = if operands.len() > 1 {
            position.of_operand()
        } else {
            position
        };
        operands
            .into_iter()
            .try_for_each(|(first, last)| self.operand(first, last, each))
    }

    fn operand(&mut self, start: usize, end: usize, position: Position) -> Option<()> {
        let mut first = start;
        let mut last = end;
        let mut inner = position;
        while matches!(self.view.tok(first), Some(Tok::Op('+' | '-'))) {
            first += 1;
            inner = inner.of_operand();
        }
        while last > first && matches!(self.view.tok(last - 1), Some(Tok::Op('%'))) {
            last -= 1;
            inner = inner.of_operand();
        }

        if matches!(self.view.tok(first), Some(Tok::Op('@'))) {
            return self.explicit(first, last, inner);
        }
        if self.view.primary_end(first)? == last {
            return self.primary(first, last, inner);
        }
        // An intersection such as `A1:C3 B2:D4`, of references only.
        if matches!(inner, Position::Value | Position::InnerValue) && self.reads_many(first, last) {
            self.record(first, last, true);
        }
        Some(())
    }

    /// The `@` at token `at` and its operand up to `end`. The operand is one
    /// value already; the arguments inside it stand where they do, and an
    /// intersection holds references only.
    fn explicit(&mut self, at: usize, end: usize, position: Position) -> Option<()> {
        if self.view.intersection_end(at + 1)? != end {
            return None;
        }
        let restored = self.is_intersected(at + 1, end, position);
        self.reading.explicit.push(ExplicitIntersection {
            at: self.view.tokens.get(at)?.start,
            restored,
        });
        if self.view.primary_end(at + 1)? != end {
            return Some(());
        }
        let operand = if position == Position::Array {
            Position::Array
        } else {
            Position::Reference
        };
        match self.view.called_name(at + 1) {
            Some(name) if self.view.close(at + 2) == Some(end - 1) => {
                self.arguments(&name, at + 1, end, operand)
            }
            _ => self.primary(at + 1, end, operand),
        }
    }

    fn primary(&mut self, start: usize, end: usize, position: Position) -> Option<()> {
        let tok = self.view.tok(start)?;
        // A group or a call that the range operator joins to another
        // reference, as in `(A1):A3`, is read as the whole range below.
        let whole = |open: usize| self.view.close(open) == Some(end - 1);
        if matches!(tok, Tok::LParen) && whole(start) {
            // `(A1:B2,D1)`, a union, is one reference of several areas.
            return match self.view.arguments(start + 1, end - 1)?.as_slice() {
                &[(first, last)] => self.expression(first, last, position),
                _ => Some(()),
            };
        }
        if let Some(name) = self.view.called_name(start).filter(|_| whole(start + 1)) {
            return self.call(&name, start, end, position);
        }
        if self.is_intersected(start, end, position) {
            self.record(start, end, false);
        }
        Some(())
    }

    fn call(&mut self, name: &str, start: usize, end: usize, position: Position) -> Option<()> {
        self.arguments(name, start, end, position)?;
        if self.is_intersected(start, end, position) {
            self.record(start, end, false);
        }
        Some(())
    }

    fn arguments(
        &mut self,
        name: &str,
        start: usize,
        end: usize,
        position: Position,
    ) -> Option<()> {
        let func = lookup_func(name);
        let arguments = self.view.arguments(start + 2, end - 1)?;
        let names_outside = self.bound_names.len();
        for (index, &(first, last)) in arguments.iter().enumerate() {
            let defines_name = match name {
                "LAMBDA" => index + 1 < arguments.len(),
                "LET" => index % 2 == 0 && index + 1 < arguments.len(),
                _ => false,
            };
            if defines_name {
                self.bound_names.extend(self.written_name(first, last));
                continue;
            }
            self.expression(first, last, argument_position(name, func, index, position))?;
        }
        self.bound_names.truncate(names_outside);
        Some(())
    }

    /// The name that the tokens from `start` to `end` are, in upper case.
    fn written_name(&self, start: usize, end: usize) -> Option<String> {
        match self.view.tok(start) {
            Some(Tok::Ident(name, false)) if end == start + 1 => Some(name.to_uppercase()),
            _ => None,
        }
    }

    fn is_intersected(&self, start: usize, end: usize, position: Position) -> bool {
        let called = self
            .view
            .called_name(start)
            .filter(|_| self.view.close(start + 1) == Some(end - 1));
        let is_reduced = |name: &str| ONE_VALUE_FUNCTIONS.contains(&name);
        let applies = match position {
            Position::Array => false,
            Position::Value => true,
            Position::InnerValue => match called.as_deref() {
                Some(name) => {
                    is_reduced(name)
                        || CHOICE_FUNCTIONS.contains(&name)
                        || REFERENCE_FUNCTIONS.contains(&name)
                }
                None => !matches!(self.view.tok(start), Some(Tok::LBrace)),
            },
            Position::Reference => called.as_deref().is_some_and(is_reduced),
        };
        applies && self.intersects(start, end)
    }

    /// Whether legacy evaluation intersects the operand from `start` to
    /// `end` at a value position: a call that can return a range of several
    /// cells, or an operand that can stand for more than one value.
    fn intersects(&self, start: usize, end: usize) -> bool {
        if let Some(name) = self.view.called_name(start) {
            if REFERENCE_FUNCTIONS.contains(&name.as_str()) {
                return true;
            }
            // In Excel, ROW and COLUMN of a range give one number per row or
            // column of it.
            let first_argument = self
                .view
                .arguments(start + 2, end - 1)
                .and_then(|arguments| arguments.first().copied());
            if matches!(name.as_str(), "ROW" | "COLUMN")
                && first_argument.is_some_and(|(first, last)| self.reads_many(first, last))
            {
                return true;
            }
        }
        let is_bound = |name: String| self.bound_names.contains(&name);
        self.written_name(start, end).is_some_and(is_bound) || self.reads_many(start, end)
    }

    /// Whether the operand from `start` to `end`, with the `@` recorded
    /// inside it, can stand for more than one value. One token other than a
    /// table column is one value, a cell or a name.
    fn reads_many(&self, start: usize, end: usize) -> bool {
        if end == start + 1 && !matches!(self.view.tok(start), Some(Tok::Structured(_))) {
            return false;
        }
        let Some((from, to)) = self.view.bytes(start, end) else {
            return false;
        };
        let edits = self.reading.insertions(from, to);
        edited(self.source, from, to, &edits)
            .and_then(|text| parse(&text).ok())
            .is_some_and(|ast| stands_for_many(&ast, self.shapes))
    }

    fn record(&mut self, start: usize, end: usize, grouped: bool) {
        if let Some((from, to)) = self.view.bytes(start, end) {
            self.reading.implicit.push(ImplicitIntersection {
                start: from,
                end: to,
                grouped,
            });
        }
    }
}
