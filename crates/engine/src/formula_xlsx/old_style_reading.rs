//! How Excel without dynamic arrays reads a formula: where it cuts a range or
//! an array to one value. Dynamic-array Excel shows an `@` there, and an import
//! of such a file writes it.

use super::name_uses::NameUses;
use super::{add_edit, text_gives_several, Edit, TokenSpan, TokenView};
use crate::calc::{lookup_func, value_args, Func, Tok, PARSE_RECURSION_LIMIT};
use crate::eval::Shapes;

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
    /// An argument that takes a range as it is, but one value of an array, such
    /// as N's.
    Range,
    /// An argument that Excel evaluates as an array, such as SUMPRODUCT's.
    Array,
    /// The ranges of SUBTOTAL inside another function, where OFFSET may give one
    /// for each value of an array: nothing is intersected.
    EachRange,
}

impl Position {
    /// Where an operator's operand stands when the operator is here.
    const fn of_operand(self) -> Self {
        match self {
            Self::Array => Self::Array,
            Self::EachRange => Self::EachRange,
            Self::Value | Self::Range => Self::Value,
            Self::InnerValue | Self::Reference => Self::InnerValue,
        }
    }
}

/// Excel's functions that can return a range: like a range, their result is
/// intersected inside an argument that takes a range, where an array stays
/// whole ([functions that return ranges or
/// arrays](https://support.microsoft.com/en-us/office/excel-functions-that-return-ranges-or-arrays-7d1970e2-cbaa-4279-b59c-b9dd3900fc69)).
const REFERENCE_FUNCTIONS: [&str; 5] = ["CHOOSE", "IF", "INDEX", "INDIRECT", "OFFSET"];

/// Functions that Excel reduces to one value even where a range is taken.
const ONE_VALUE_FUNCTIONS: [&str; 7] = [
    "CELL",
    "COLUMN",
    "FILTERXML",
    "HYPERLINK",
    "IFERROR",
    "IFNA",
    "ROW",
];

/// Common functions that give one value whatever their arguments are, so their
/// calls needn't be parsed to know it.
const SURELY_ONE_VALUE: [&str; 11] = [
    "AND",
    "AVERAGE",
    "COLUMNS",
    "COUNT",
    "COUNTA",
    "MAX",
    "MIN",
    "OR",
    "ROWS",
    "SUM",
    "SUMPRODUCT",
];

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

/// What an argument takes where its function's own declaration doesn't say it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    /// Everything, evaluated as an array even in a legacy formula, so nothing
    /// inside is intersected: SUMPRODUCT's arguments, the matrix and paired
    /// statistics functions', LOOKUP's vectors and INDEX's array (the
    /// array-class parameters of Excel's function table).
    Array,
    /// A range or an array as it is, while the engine reads one value there. A
    /// calculation inside is intersected, as in SUM's arguments.
    Whole,
    /// One value, while the engine reads an array there as a whole.
    OneValue,
    /// An array as it is, but one cell of a range.
    ArrayButNoRange,
    /// A range as it is, but one value of an array, in a call that isn't itself
    /// in an argument taking a range.
    RangeButNoArray,
}

/// A function's name, the first and last index of its arguments, and what they
/// take.
type ListedArguments = (&'static str, u8, u8, Takes);

const ARGUMENTS: [ListedArguments; 68] = [
    ("AGGREGATE", 2, u8::MAX, Takes::Array),
    ("BYCOL", 0, 0, Takes::Array),
    ("BYROW", 0, 0, Takes::Array),
    ("CHISQ.TEST", 0, u8::MAX, Takes::Array),
    ("CHITEST", 0, u8::MAX, Takes::Array),
    ("CHOOSECOLS", 1, u8::MAX, Takes::ArrayButNoRange),
    ("CHOOSEROWS", 1, u8::MAX, Takes::ArrayButNoRange),
    ("CORREL", 0, u8::MAX, Takes::Array),
    ("COVAR", 0, u8::MAX, Takes::Array),
    ("COVARIANCE.P", 0, u8::MAX, Takes::Array),
    ("COVARIANCE.S", 0, u8::MAX, Takes::Array),
    ("EXPAND", 3, 3, Takes::OneValue),
    ("F.TEST", 0, u8::MAX, Takes::Array),
    ("FILTER", 0, 1, Takes::Array),
    ("FORECAST", 1, u8::MAX, Takes::Array),
    ("FORECAST.LINEAR", 1, u8::MAX, Takes::Array),
    ("FREQUENCY", 0, u8::MAX, Takes::Array),
    ("FTEST", 0, u8::MAX, Takes::Array),
    ("GROUPBY", 6, 6, Takes::Array),
    ("GROWTH", 0, 2, Takes::Array),
    ("GROWTH", 3, 3, Takes::OneValue),
    ("HYPERLINK", 1, 1, Takes::ArrayButNoRange),
    ("IFERROR", 0, u8::MAX, Takes::ArrayButNoRange),
    ("IFNA", 0, u8::MAX, Takes::ArrayButNoRange),
    ("INDEX", 0, 0, Takes::Array),
    ("INTERCEPT", 0, u8::MAX, Takes::Array),
    ("IRR", 0, 0, Takes::Array),
    ("LINEST", 0, 1, Takes::Array),
    ("LINEST", 2, 3, Takes::OneValue),
    ("LOGEST", 0, 1, Takes::Array),
    ("LOGEST", 2, 3, Takes::OneValue),
    ("LOOKUP", 1, u8::MAX, Takes::Array),
    ("MAP", 0, u8::MAX, Takes::Array),
    ("MDETERM", 0, u8::MAX, Takes::Array),
    ("MINVERSE", 0, u8::MAX, Takes::Array),
    ("MIRR", 0, 0, Takes::Array),
    ("MMULT", 0, u8::MAX, Takes::Array),
    ("MODE", 0, u8::MAX, Takes::Array),
    ("MODE.MULT", 0, u8::MAX, Takes::Array),
    ("MODE.SNGL", 0, u8::MAX, Takes::Array),
    ("N", 0, 0, Takes::RangeButNoArray),
    ("PEARSON", 0, u8::MAX, Takes::Array),
    ("PROB", 0, 1, Takes::Array),
    ("REDUCE", 0, 0, Takes::Whole),
    ("REDUCE", 1, 1, Takes::Array),
    ("ROWS", 0, 0, Takes::Array),
    ("RSQ", 0, u8::MAX, Takes::Array),
    ("SCAN", 1, 1, Takes::Array),
    ("SLOPE", 0, u8::MAX, Takes::Array),
    ("SORT", 0, 0, Takes::Array),
    ("SORT", 3, 3, Takes::OneValue),
    ("STEYX", 0, u8::MAX, Takes::Array),
    ("SUMPRODUCT", 0, u8::MAX, Takes::Array),
    ("SUMX2MY2", 0, u8::MAX, Takes::Array),
    ("SUMX2PY2", 0, u8::MAX, Takes::Array),
    ("SUMXMY2", 0, u8::MAX, Takes::Array),
    ("T", 0, 0, Takes::RangeButNoArray),
    ("T.TEST", 0, 1, Takes::Array),
    ("TAKE", 0, 0, Takes::Array),
    ("TRANSPOSE", 0, 0, Takes::ArrayButNoRange),
    ("TREND", 0, 2, Takes::Array),
    ("TREND", 3, 3, Takes::OneValue),
    ("TTEST", 0, 1, Takes::Array),
    ("UNIQUE", 0, 0, Takes::Array),
    ("UNIQUE", 1, 2, Takes::OneValue),
    ("VSTACK", 0, u8::MAX, Takes::Array),
    ("XLOOKUP", 1, 2, Takes::Array),
    ("XMATCH", 1, 1, Takes::Array),
];

/// What [`ARGUMENTS`] says about the argument at `index` of a call of `name`.
fn listed(name: &str, index: usize) -> Option<Takes> {
    let found = ARGUMENTS.iter().find(|&&(function, first, last, _)| {
        function == name && usize::from(first) <= index && index <= usize::from(last)
    });
    found.map(|&(.., takes)| takes)
}

fn argument_position(name: &str, func: Option<Func>, index: usize, call: Position) -> Position {
    let holds_subtotal = !matches!(call, Position::Value | Position::Range);
    let is_range_of_subtotal = name == "SUBTOTAL" && index > 0 && holds_subtotal;
    if call == Position::EachRange || is_range_of_subtotal {
        return Position::EachRange;
    }
    // What a LET or LAMBDA calculates is cut even inside SUMPRODUCT, and so is
    // the condition of an IF there.
    if matches!(name, "LAMBDA" | "LET") {
        return Position::Reference;
    }
    if CHOICE_FUNCTIONS.contains(&name) && !is_choice(name, index) {
        return Position::InnerValue;
    }
    let takes = listed(name, index);
    if takes == Some(Takes::Array) {
        return Position::Array;
    }
    if CHOICE_FUNCTIONS.contains(&name) {
        return if call == Position::Array {
            Position::Array
        } else {
            Position::Reference
        };
    }
    if takes == Some(Takes::ArrayButNoRange) {
        return Position::InnerValue;
    }
    if call == Position::Value && takes == Some(Takes::RangeButNoArray) {
        return Position::Range;
    }

    let takes_value = match name {
        "INDIRECT" => true,
        "INDEX" | "OFFSET" => index > 0,
        // A name for a LAMBDA gets its arguments whole.
        _ => {
            let is_declared = func.is_some_and(|known| value_args(known).takes(index));
            takes == Some(Takes::OneValue) || (is_declared && takes != Some(Takes::Whole))
        }
    };
    if !takes_value && call == Position::Array {
        Position::Array
    } else if !takes_value {
        Position::Reference
    } else if RANGE_OR_ARRAY_RESULTS.contains(&name) {
        // `SUMPRODUCT(VLOOKUP(@A1:A3,C1:D9,2,FALSE))`: cut even in there.
        Position::Value
    } else {
        call.of_operand()
    }
}

/// Whether the argument at `index` of a choice function is what it gives, not what it decides by.
fn is_choice(name: &str, index: usize) -> bool {
    if name == "IFS" {
        index % 2 == 1
    } else {
        index > 0
    }
}

/// Whether the result of a function is an array, never a range. A function that
/// isn't known, such as a name for a `LAMBDA`, can give a range.
fn gives_array(name: &str) -> bool {
    let can_give_range = matches!(name, "LAMBDA" | "LET")
        || ONE_VALUE_FUNCTIONS.contains(&name)
        || REFERENCE_FUNCTIONS.contains(&name);
    lookup_func(name).is_some() && !can_give_range
}

#[cfg(test)]
pub(crate) fn reduces_result(name: &str) -> bool {
    ONE_VALUE_FUNCTIONS.contains(&name)
}

/// What stands in the argument at `index` when the call is the whole formula.
#[cfg(test)]
pub(crate) fn reading_of_argument(name: &str, func: Func, index: usize) -> &'static str {
    match argument_position(name, Some(func), index, Position::Value) {
        Position::Value => "value",
        Position::InnerValue => "inner value",
        Position::Reference => "reference",
        Position::Range => "range",
        Position::Array => "array",
        Position::EachRange => "each range",
    }
}

/// Whether the argument at `index` is read range by range inside SUMPRODUCT.
#[cfg(test)]
pub(crate) fn reads_each_range(name: &str, func: Func, index: usize) -> bool {
    argument_position(name, Some(func), index, Position::Array) == Position::EachRange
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
    /// not one formula that this reading follows. The walk goes one call
    /// deeper for each bracket, so it leaves out what the parser refuses for
    /// its nesting.
    pub(super) fn of(
        view: &TokenView<'_, '_>,
        source: &str,
        shapes: Shapes<'_>,
        names: &NameUses,
    ) -> Option<Self> {
        if view.nesting > PARSE_RECURSION_LIMIT
            || view.tokens.iter().any(|token| token.tok.is_err())
        {
            return None;
        }

        let mut walk = LegacyWalk {
            view,
            source,
            shapes,
            names,
            reading: Self {
                implicit: Vec::new(),
                explicit: Vec::new(),
            },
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
    names: &'a NameUses,
    reading: LegacyReading,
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
                // What a choice decides by is read by where the choice stands.
                let place = if CHOICE_FUNCTIONS.contains(&name.as_str()) {
                    position
                } else {
                    operand
                };
                self.arguments(&name, at + 1, end, place)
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
        if self.is_called_lambda(start, end) {
            return self.called_lambda(start, end, position);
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

    /// Whether the tokens from `start` to `end` are a `LAMBDA` with its values, as in
    /// `LAMBDA(x,x*2)(A1)`.
    fn is_called_lambda(&self, start: usize, end: usize) -> bool {
        let close = self.view.close(start + 1);
        self.view.calls(start, "LAMBDA")
            && close.and_then(|lambda_end| self.view.close(lambda_end + 1)) == Some(end - 1)
    }

    fn called_lambda(&mut self, start: usize, end: usize, position: Position) -> Option<()> {
        let lambda_end = self.view.close(start + 1)?;
        self.arguments("LAMBDA", start, lambda_end + 1, position)?;

        let given = if position == Position::Array {
            Position::Array
        } else {
            Position::Reference
        };
        for (first, last) in self.view.direct_call(lambda_end)? {
            self.expression(first, last, given)?;
        }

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
        for (index, &(first, last)) in arguments.iter().enumerate() {
            let place = if name == "AGGREGATE" && index == 3 && self.takes_rank(start + 2) {
                position.of_operand()
            } else if index == 0 && self.chooses_range(name, &arguments, position) {
                Position::Value
            } else {
                argument_position(name, func, index, position)
            };
            self.expression(first, last, place)?;
        }
        Some(())
    }

    /// Whether a call of IF or CHOOSE gives one of several cells where one value is taken. Then
    /// Excel takes one value of an array that it decides by, too: `=@CHOOSE(@{1,2},A1:A2,B1:B2)`.
    fn chooses_range(&self, name: &str, arguments: &[TokenSpan], position: Position) -> bool {
        matches!(name, "CHOOSE" | "IF")
            && matches!(position, Position::Value | Position::InnerValue)
            && arguments.iter().skip(1).any(|&(first, last)| {
                !matches!(self.view.tok(first), Some(Tok::LBrace)) && self.reads_many(first, last)
            })
    }

    /// Whether the number at token `function` stands for one of AGGREGATE's functions that take a
    /// rank, such as LARGE, instead of a second range.
    fn takes_rank(&self, function: usize) -> bool {
        const FIRST_WITH_RANK: f64 = 14.0;
        !matches!(self.view.tok(function), Some(Tok::Num(number)) if *number < FIRST_WITH_RANK)
    }

    /// Whether Excel takes one value of the operand from `start` to `end`: it
    /// can give several, and the place isn't known to take them.
    fn is_intersected(&self, start: usize, end: usize, position: Position) -> bool {
        let called = self.view.called_name(start).filter(|_| {
            self.view.close(start + 1) == Some(end - 1) || self.is_called_lambda(start, end)
        });
        let name = called.as_deref();
        if name.is_some_and(|function| SURELY_ONE_VALUE.contains(&function)) {
            return false;
        }

        let takes_several = match position {
            Position::Value => false,
            Position::InnerValue => match name {
                Some(function) => gives_array(function),
                None => matches!(self.view.tok(start), Some(Tok::LBrace)),
            },
            Position::Reference => {
                !name.is_some_and(|function| ONE_VALUE_FUNCTIONS.contains(&function))
            }
            Position::Range => match name {
                Some(function) => !gives_array(function),
                None => !matches!(self.view.tok(start), Some(Tok::LBrace)),
            },
            Position::Array | Position::EachRange => true,
        };
        !takes_several && self.reads_many(start, end)
    }

    /// Whether the operand from `start` to `end`, with the `@` recorded
    /// inside it, can give several values.
    fn reads_many(&self, start: usize, end: usize) -> bool {
        if self.names.stands_for_several((start, end)) {
            return true;
        }
        if self.view.is_one_value_or_cell((start, end)) {
            return false;
        }
        let Some((from, to)) = self.view.bytes(start, end) else {
            return true;
        };
        let mut edits = self.reading.insertions(from, to);
        for name in self.names.as_cells(self.view, (start, end)) {
            add_edit(&mut edits, name);
        }
        text_gives_several(self.source, (from, to), &edits, self.shapes)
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
