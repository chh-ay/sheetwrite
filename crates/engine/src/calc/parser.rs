//! Formula text to `Ast`.

use super::*;
pub(crate) use sheetwrite_base::sheet_name_key;

/// A parsed formula and the resolution steps it needs, or the parse error.
pub(crate) type ParseResult = Result<(Ast, ParseFeatures), String>;

/// Finds the handle of the workbook sheet a formula names.
pub(crate) type SheetResolver<'a> = dyn Fn(&str) -> Option<SheetHandle> + 'a;

/// Gives a 3-D reference with bound endpoints the sheets it spans; fails when
/// an endpoint is not in the tab order.
pub(crate) type SpanPlacer<'a> = dyn Fn(&mut SheetSpanRef) -> bool + 'a;

/// Binds a table reference to a table slot while the formula is parsed.
/// `None` keeps the reference unbound, an error when read, until a table
/// edit binds it.
pub(crate) type TableBinder<'a> = dyn Fn(&WrittenTableRef<'_>) -> Option<StructuredRef> + 'a;

/// Which resolution steps a parsed formula needs: each is set when the
/// formula holds a node that the step rewrites, so ingest skips the others.
#[derive(Clone, Copy, Default)]
pub(crate) struct ParseFeatures {
    /// A sheet-qualified cell, range or 3-D reference.
    pub(crate) sheet_refs: bool,
    /// A bare name or an unknown function, which may name a defined name.
    pub(crate) names: bool,
    /// A table reference, bound or not.
    pub(crate) table_refs: bool,
    /// A sheet reference left detached: an external link or a sheet that the
    /// workbook does not have.
    pub(crate) detached_sheets: bool,
    /// A LAMBDA, whose parameter uses are numbered before the formula is
    /// stored.
    pub(crate) lambdas: bool,
    /// A GETPIVOTDATA call, whose formula pivot updates recalculate. Without
    /// one, and without names, no walk of the tree looks for it.
    pub(crate) pivot_data: bool,
    /// A REGEX function call, whose literal pattern the store's formulas
    /// share. Without one, no walk of the tree looks for patterns.
    pub(crate) regex: bool,
}

/// A formula parsed with its sheets and tables bound, and the resolution
/// steps it still needs.
pub(crate) struct ParsedFormula {
    pub(crate) ast: Ast,
    pub(crate) features: ParseFeatures,
}

/// Binary operator levels, loosest first.
const COMPARISON: u8 = 1;
const CONCATENATION: u8 = 2;
const ADDITION: u8 = 3;
const MULTIPLICATION: u8 = 4;
const POWER: u8 = 5;

/// `operand` under `steps`, signs or percents, the nearest first. Up to two
/// stay nested nodes, so `-1` and `--A1` read as such to code that looks for
/// them; more are one [`Ast::Chain`].
fn with_unary_steps(operand: Ast, steps: Vec<ChainStep>) -> Ast {
    if steps.len() > 2 {
        return Ast::chain(operand, steps.into());
    }

    steps.into_iter().fold(operand, |inner, step| match step {
        ChainStep::Neg => Ast::neg(Box::new(inner)),
        ChainStep::Pos => Ast::pos(Box::new(inner)),
        ChainStep::Percent => Ast::percent(Box::new(inner)),
        ChainStep::Binary(operator, right) => {
            Ast::binary(operator, Box::new(inner), Box::new(right))
        }
    })
}

#[inline]
const fn binary_operator(tok: &Tok<'_>) -> Option<(u8, BinaryOperator)> {
    Some(match tok {
        Tok::Cmp(op) => (COMPARISON, BinaryOperator::Comparison(*op)),
        Tok::Op('&') => (CONCATENATION, BinaryOperator::Arithmetic(Op::Concat)),
        Tok::Op('+') => (ADDITION, BinaryOperator::Arithmetic(Op::Add)),
        Tok::Op('-') => (ADDITION, BinaryOperator::Arithmetic(Op::Sub)),
        Tok::Op('*') => (MULTIPLICATION, BinaryOperator::Arithmetic(Op::Mul)),
        Tok::Op('/') => (MULTIPLICATION, BinaryOperator::Arithmetic(Op::Div)),
        Tok::Op('^') => (POWER, BinaryOperator::Arithmetic(Op::Pow)),
        Tok::Num(_)
        | Tok::Str(_)
        | Tok::Ident(..)
        | Tok::Structured(_)
        | Tok::Op(_)
        | Tok::LParen
        | Tok::RParen
        | Tok::Comma
        | Tok::Semicolon
        | Tok::LBrace
        | Tok::RBrace
        | Tok::Colon
        | Tok::TrimColon(_)
        | Tok::Bang
        | Tok::Error(_)
        | Tok::Hash
        | Tok::Intersect
        | Tok::End => return None,
    })
}

#[derive(Clone, Copy)]
struct SheetBinding<'a> {
    resolve: &'a SheetResolver<'a>,
    place_span: &'a SpanPlacer<'a>,
    bind_table: &'a TableBinder<'a>,
}

struct Parser<'a, 's> {
    cursor: Cursor<'a>,
    features: ParseFeatures,
    sheets: Option<SheetBinding<'s>>,
    /// The arguments of the calls being parsed, innermost last. Each call
    /// moves its own into one exact allocation when it closes.
    args: Vec<Ast>,
}

thread_local! {
    /// The argument stack, kept between parses so ingest does not allocate
    /// it for every formula.
    static PARSE_ARGS: std::cell::Cell<Vec<Ast>> = const { std::cell::Cell::new(Vec::new()) };
}

impl<'a> Parser<'a, '_> {
    #[inline]
    fn peek(&mut self) -> Option<&Tok<'a>> {
        self.cursor.peek_at(0)
    }

    #[inline]
    fn next(&mut self) -> Option<Tok<'a>> {
        self.cursor.next()
    }

    /// The `)` that closes a call or a group. A missing `)` at the end and a
    /// wrong token in its place get different messages.
    fn close_paren(&mut self) -> Result<(), String> {
        match self.next() {
            Some(Tok::RParen) => Ok(()),
            None | Some(Tok::End) => Err(MISSING_CLOSE_PAREN.into()),
            Some(_) => Err(NOT_EXPECTED.into()),
        }
    }

    fn guard_depth(depth: usize) -> Result<(), String> {
        if depth > PARSE_RECURSION_LIMIT {
            Err(TOO_MANY_LEVELS.into())
        } else {
            Ok(())
        }
    }

    /// A whole formula.
    fn formula(&mut self) -> Result<Ast, String> {
        self.formula_at(0)
    }

    /// A whole formula or the body of a LAMBDA. Its last operator is marked
    /// ([`Op::LastAdd`]) unless parentheses close the formula, as in
    /// `=(A1-A2)`: there the operator isn't what Excel calculates last.
    fn formula_at(&mut self, depth: usize) -> Result<Ast, String> {
        Self::guard_depth(depth)?;
        let first = self.postfix_at(depth)?;
        if self.peek().and_then(binary_operator).is_none() {
            return Ok(first);
        }

        let joined = self.joined_at(first, COMPARISON, depth)?;
        Ok(joined.with_last_operator())
    }

    /// A defined name's formula. In a name, unlike a cell, a comma outside
    /// parentheses joins areas into a union, as Excel writes
    /// `Sheet1!$A$1,Sheet1!$A$3`.
    fn name_expr(&mut self) -> Result<Ast, String> {
        let first = self.expr_at(0)?;
        if matches!(self.peek(), Some(Tok::Comma)) {
            return self.union_at(first, 0);
        }
        Ok(first)
    }

    /// `first` and the areas that the commas after it join to it, as one
    /// union.
    #[cold]
    fn union_at(&mut self, first: Ast, depth: usize) -> Result<Ast, String> {
        let mut areas = vec![first];
        while matches!(self.peek(), Some(Tok::Comma)) {
            let _ = self.next();
            areas.push(self.expr_at(depth + 1)?);
        }
        Ok(Ast::call(Func::Union, areas.into()))
    }

    fn expr_at(&mut self, depth: usize) -> Result<Ast, String> {
        Self::guard_depth(depth)?;
        self.binary_at(COMPARISON, depth)
    }

    /// Operands joined by binary operators of level `min_level` or tighter.
    /// Each level is left-associative.
    fn binary_at(&mut self, min_level: u8, depth: usize) -> Result<Ast, String> {
        let first = self.postfix_at(depth)?;
        self.joined_at(first, min_level, depth)
    }

    /// `left` and the operators of level `min_level` or tighter after it.
    #[inline]
    fn joined_at(&mut self, mut left: Ast, min_level: u8, depth: usize) -> Result<Ast, String> {
        while let Some((level, operator)) = self.peek().and_then(binary_operator) {
            if level < min_level {
                break;
            }

            let _ = self.next();
            let right = self.binary_at(level + 1, depth)?;

            left = if self.operator_at_level(level).is_some() {
                self.chain_at(left, ChainStep::Binary(operator, right), level, depth)?
            } else {
                Ast::binary(operator, Box::new(left), Box::new(right))
            };
        }

        Ok(left)
    }

    /// The next token when it is a binary operator of exactly `level`.
    fn operator_at_level(&mut self, level: u8) -> Option<BinaryOperator> {
        let (next_level, operator) = self.peek().and_then(binary_operator)?;
        (next_level == level).then_some(operator)
    }

    /// The operators of `level` that follow `first` and `step`, as one node.
    fn chain_at(
        &mut self,
        first: Ast,
        step: ChainStep,
        level: u8,
        depth: usize,
    ) -> Result<Ast, String> {
        let mut steps = vec![step];
        while let Some(operator) = self.operator_at_level(level) {
            let _ = self.next();
            let operand = self.binary_at(level + 1, depth)?;
            steps.push(ChainStep::Binary(operator, operand));
        }

        Ok(Ast::chain(first, steps.into()))
    }

    /// An operand and its suffixes: argument lists that call it, then `%`.
    /// Each suffix branch takes the operand whole, so an operand with no
    /// suffix, almost every one, is returned as `unary_at` built it.
    fn postfix_at(&mut self, depth: usize) -> Result<Ast, String> {
        let value = self.unary_at(depth)?;
        match self.peek() {
            Some(Tok::Op('%')) => Ok(self.percent_suffix(value)),
            Some(Tok::LParen) => self.called_value_family(value, depth),
            _ => Ok(value),
        }
    }

    #[cold]
    fn percent_suffix(&mut self, value: Ast) -> Ast {
        let mut steps = Vec::new();
        while matches!(self.peek(), Some(Tok::Op('%'))) {
            let _ = self.next();
            steps.push(ChainStep::Percent);
        }

        with_unary_steps(value, steps)
    }

    /// `value` called with the argument lists after it, as in
    /// `LAMBDA(x,x+1)(2)`, then the `%` signs after the calls. Out of line:
    /// almost no formula calls a value, and every operand of every formula
    /// passes `postfix_at`. The suffix keeps wasm-opt from inlining it back
    /// (`--no-inline=*_family` in Cargo.toml).
    #[cold]
    #[inline(never)]
    fn called_value_family(&mut self, value: Ast, depth: usize) -> Result<Ast, String> {
        let called = self.call_suffix_family(value, depth)?;
        Ok(self.percent_suffix(called))
    }

    /// `value` called with the argument lists after it. A call binds tighter
    /// than the reference operators, as Excel reads `A1:LAMBDA(r,r)(A3)`;
    /// out of line for the reason [`Self::called_value_family`] is.
    ///
    /// Every other loop of the parser adds to one flat node. Here each call
    /// goes around the tree so far, and everything that walks the tree calls
    /// itself once per level, so the calls have a limit of their own. What
    /// nests between them is limited by the parser's depth.
    #[cold]
    #[inline(never)]
    fn call_suffix_family(&mut self, mut value: Ast, depth: usize) -> Result<Ast, String> {
        let mut calls = value.nested_calls();

        while matches!(self.peek(), Some(Tok::LParen)) {
            let _ = self.next();
            let mut arguments = vec![value];
            let mut more = !matches!(self.peek(), Some(Tok::RParen));
            while more {
                let argument = self.argument_at(depth)?;
                calls = calls.max(argument.nested_calls());
                arguments.push(argument);
                more = self.comma_follows();
            }
            self.close_paren()?;
            calls += 1;
            if calls > NESTED_CALL_LIMIT {
                return Err(TOO_MANY_LEVELS.into());
            }
            self.features.names = true;
            value = Ast::UnknownFunc(Box::new(UnknownCall {
                name: LAMBDA_CALL.into(),
                args: arguments.into(),
            }));
        }
        Ok(value)
    }

    /// A primary and the calls of it after it (`LAMBDA(r,r)(A3)`), which
    /// the reference operators take as one operand.
    fn called_primary_at(&mut self, depth: usize) -> Result<Ast, String> {
        let value = self.primary_at(depth)?;
        if matches!(self.peek(), Some(Tok::LParen)) {
            return self.call_suffix_family(value, depth);
        }
        Ok(value)
    }

    fn unary_at(&mut self, depth: usize) -> Result<Ast, String> {
        Self::guard_depth(depth)?;

        if matches!(self.peek(), Some(Tok::Op('+' | '-'))) {
            return self.signed_at(depth);
        }
        if matches!(self.peek(), Some(Tok::Op('@'))) {
            return self.single_at(depth);
        }
        self.reference_at(depth)
    }

    /// The signs before an operand, and the operand.
    fn signed_at(&mut self, depth: usize) -> Result<Ast, String> {
        let mut signs = Vec::new();
        while let Some(Tok::Op(sign @ ('+' | '-'))) = self.peek() {
            signs.push(if *sign == '-' {
                ChainStep::Neg
            } else {
                ChainStep::Pos
            });
            let _ = self.next();
        }

        let operand = self.unary_at(depth)?;
        signs.reverse();
        Ok(with_unary_steps(operand, signs))
    }

    /// A range and the ranges it intersects with. Intersection binds
    /// tighter than every operator except `:`. Almost every operand is one
    /// primary, which one look at the token after it tells.
    fn reference_at(&mut self, depth: usize) -> Result<Ast, String> {
        let value = self.called_primary_at(depth)?;
        match self.peek() {
            Some(Tok::Colon) => self.chained_reference_at(value, depth),
            Some(Tok::Intersect) => self.intersection_at(value, depth),
            _ => Ok(value),
        }
    }

    /// The range operator after `first`, and the ranges the result
    /// intersects with.
    #[cold]
    fn chained_reference_at(&mut self, first: Ast, depth: usize) -> Result<Ast, String> {
        let range = self.range_chain_at(first, depth)?;
        if matches!(self.peek(), Some(Tok::Intersect)) {
            return self.intersection_at(range, depth);
        }
        Ok(range)
    }

    /// A primary and the references that `:` joins to it, as in `A1:A2:A3`
    /// or `A1:INDEX(B1:B9,3)`. The two ends of a written range, such as
    /// `A1:A2`, are one primary already.
    fn range_at(&mut self, depth: usize) -> Result<Ast, String> {
        let value = self.called_primary_at(depth)?;
        if matches!(self.peek(), Some(Tok::Colon)) {
            return self.range_chain_at(value, depth);
        }
        Ok(value)
    }

    /// The rest of `A1:A2:A3` after its first operand. Excel refuses an
    /// operand that can never be a reference, such as `5` or `SUM(A1)`.
    #[cold]
    fn range_chain_at(&mut self, first: Ast, depth: usize) -> Result<Ast, String> {
        let mut operands = vec![first];
        while matches!(self.peek(), Some(Tok::Colon)) {
            let _ = self.next();
            let operand = match self.peek() {
                None | Some(Tok::End) => {
                    let _ = self.next();
                    return Err(missing_area_end(":"));
                }
                Some(Tok::Op('@')) => self.single_at(depth + 1)?,
                Some(_) => self.called_primary_at(depth + 1)?,
            };
            operands.push(operand);
        }
        if operands.iter().any(signatures::cannot_be_reference) {
            return Err(RANGE_OF_VALUE.into());
        }
        Ok(Ast::call(Func::RangeOp, operands.into()))
    }

    /// The rest of `A1:C3 B2:D4` after its first operand. A chain keeps one
    /// flat operand list, since the order of intersection does not change
    /// its cells.
    #[cold]
    fn intersection_at(&mut self, first: Ast, depth: usize) -> Result<Ast, String> {
        let mut operands = vec![first];
        while matches!(self.peek(), Some(Tok::Intersect)) {
            let _ = self.next();
            operands.push(self.range_at(depth)?);
        }
        Ok(Ast::call(Func::Intersect, operands.into()))
    }

    /// `@` and the operand after it, which Excel reads as one value: the
    /// cell of a range in the formula's row or column, or an array's
    /// top-left value (`=@A1:A10`, `=@INDEX(A1:B9,0,1)`). Like `:` and the
    /// space, the reference operators bind tighter than `@`.
    #[cold]
    fn single_at(&mut self, depth: usize) -> Result<Ast, String> {
        let _ = self.next();
        // Intersecting a single value again changes nothing: `@@A1` is `@A1`.
        while matches!(self.peek(), Some(Tok::Op('@'))) {
            let _ = self.next();
        }

        let operand = self.reference_at(depth + 1)?;
        Ok(Ast::call(Func::Single, (vec![operand]).into()))
    }

    /// A number, or the first row of a whole-row range such as `1:3`.
    fn number_or_rows_at(&mut self, number: f64) -> Result<Ast, String> {
        if matches!(self.peek(), Some(Tok::Colon | Tok::TrimColon(_))) {
            let rows = self.written_range_at(AreaEnd::of(&Tok::Num(number)))?;
            return Ok(rows.unwrap_or(Ast::Num(number)));
        }
        Ok(Ast::Num(number))
    }

    /// The written range that starts with the end `first_end`, when the
    /// operator after it ends one: `:` before a cell, column or row that
    /// forms a range with it and that no `(`, `!` or `[` makes a call, a
    /// sheet or a table, as in `A1:B2`, `A:C` and `1:3`; or a trim operator,
    /// whose end must be one (`A1.:.B9`). `None` leaves `:` to the range
    /// operator.
    fn written_range_at(&mut self, first_end: Option<AreaEnd>) -> Result<Option<Ast>, String> {
        let edges = match self.peek() {
            Some(Tok::Colon) => None,
            Some(Tok::TrimColon(edges)) => Some(*edges),
            _ => return Ok(None),
        };
        let Some(start) = first_end else {
            return Ok(None);
        };
        let written = if edges.is_some() {
            let _ = self.next();
            self.area_after_colon(start)?
        } else {
            let Some(written) = self.area_after_next_colon(start) else {
                return Ok(None);
            };
            written
        };
        let AreaRef {
            first_row,
            first_column,
            last_row,
            last_column,
            flags,
        } = written;
        let range = Ast::Range(first_row, first_column, last_row, last_column, flags);
        Ok(Some(match edges {
            Some(trim) => trimmed(trim, range),
            None => self.spill_suffix(range),
        }))
    }

    /// The range from `start` to the end after the `:` that comes next,
    /// read only when that end forms one with `start` and is not a call, a
    /// sheet or a table (`A1:LOG10(2)`, `A1:C1!A3`, `A1:T1[Col]`).
    fn area_after_next_colon(&mut self, start: AreaEnd) -> Option<AreaRef> {
        let end = self.cursor.peek_at(1).and_then(AreaEnd::of)?;
        if matches!(
            self.cursor.peek_at(2),
            Some(Tok::LParen | Tok::Bang | Tok::Structured(_))
        ) {
            return None;
        }
        let range = area(start, end)?;
        let _ = self.next();
        let _ = self.next();
        Some(range)
    }

    /// Whether the `:` that comes next ends a written range on one sheet
    /// that starts with `start`: as [`Self::area_after_next_colon`] reads
    /// it, or with the sheet written again, as in `Sheet1!A1:Sheet1!B2`.
    fn sheet_area_follows(&mut self, start: AreaEnd) -> bool {
        let names_sheet = matches!(self.cursor.peek_at(1), Some(Tok::Ident(..)));
        let after_end = self.cursor.peek_at(2);
        if names_sheet && matches!(after_end, Some(Tok::Bang)) {
            return true;
        }
        if matches!(
            after_end,
            Some(Tok::LParen | Tok::Bang | Tok::Structured(_))
        ) {
            return false;
        }
        self.cursor
            .peek_at(1)
            .and_then(AreaEnd::of)
            .is_some_and(|end| area(start, end).is_some())
    }

    fn primary_at(&mut self, depth: usize) -> Result<Ast, String> {
        Self::guard_depth(depth)?;

        match self.next() {
            Some(Tok::Num(number)) => self.number_or_rows_at(number),
            Some(Tok::Str(value)) => Ok(Ast::Str(value.into())),
            Some(Tok::LParen) => {
                let first = self.expr_at(depth + 1)?;
                let value = if matches!(self.peek(), Some(Tok::Comma)) {
                    self.union_at(first, depth)?
                } else {
                    first
                };
                self.close_paren()?;
                Ok(value)
            }
            Some(Tok::Ident(name, quoted)) => self.ident_at(name, quoted, depth),
            Some(Tok::Structured(raw)) => self.structured_or_external_at(raw),
            Some(Tok::Error(FormulaError::Ref)) => Ok(Ast::InvalidRef),
            Some(Tok::Error(error)) => Ok(Ast::Error(error)),
            Some(Tok::LBrace) => self.array_constant(),
            None | Some(Tok::End) => Err("Enter a value to complete the formula.".into()),
            Some(_) => Err("Enter a value before this.".into()),
        }
    }

    fn array_constant(&mut self) -> Result<Ast, String> {
        let mut values = Vec::new();
        let mut columns = 0usize;
        let mut row_len = 0usize;
        loop {
            values.push(self.array_element()?);
            row_len += 1;
            match self.next() {
                Some(Tok::Comma) => {}
                Some(Tok::Semicolon) => {
                    end_array_row(&mut columns, row_len)?;
                    row_len = 0;
                }
                Some(Tok::RBrace) => {
                    end_array_row(&mut columns, row_len)?;
                    break;
                }
                None | Some(Tok::End) => return Err("Add } to close the array constant.".into()),
                _ => return Err("Use , ; or } between the values of an array constant.".into()),
            }
        }
        #[expect(clippy::map_err_ignore, reason = "only a width past u32 fails")]
        let width =
            u32::try_from(columns).map_err(|_| "The array constant is too wide.".to_owned())?;
        Ok(Ast::Array(Box::new(ArrayLiteral {
            columns: width,
            values: values.into(),
            references: None,
        })))
    }

    /// One array-constant element: a number with an optional sign, text, a
    /// logical value, or an error. References and expressions are rejected.
    fn array_element(&mut self) -> Result<Value, String> {
        let value = match self.next() {
            Some(Tok::Num(number)) => Value::number(number),
            Some(Tok::Op(sign @ ('+' | '-'))) => match self.next() {
                Some(Tok::Num(number)) => Value::number(if sign == '-' { -number } else { number }),
                _ => return Err("Enter a number after the sign in an array constant.".into()),
            },
            Some(Tok::Str(text)) => Value::text(text),
            Some(Tok::Ident(name, false)) if name.eq_ignore_ascii_case("TRUE") => Value::Bool(true),
            Some(Tok::Ident(name, false)) if name.eq_ignore_ascii_case("FALSE") => {
                Value::Bool(false)
            }
            Some(Tok::Error(error)) => Value::Error(error),
            _ => {
                return Err(
                    "An array constant can contain only numbers, text, logical values and errors."
                        .into(),
                )
            }
        };
        Ok(value)
    }

    fn structured_ref(
        &mut self,
        brackets: &'a str,
        table: Option<Cow<'a, str>>,
    ) -> Result<Ast, String> {
        self.features.table_refs = true;
        let written = WrittenTableRef {
            table,
            brackets: read_brackets(brackets, TableSpelling::Typed)?,
        };
        let bound = self
            .sheets
            .and_then(|binding| (binding.bind_table)(&written));
        Ok(bound.map_or_else(
            || Ast::UnresolvedStructured(Box::new(written.into_owned())),
            Ast::Structured,
        ))
    }

    /// A `[...]` that starts an operand. Before `Sheet1!`, it is the workbook
    /// of an external reference (`[Budget.xlsx]Annual!C10`), kept as a sheet
    /// reference whose name holds the workbook. Otherwise it is a table
    /// reference of the current table.
    fn structured_or_external_at(&mut self, raw: &'a str) -> Result<Ast, String> {
        let names_sheet = matches!(self.cursor.peek_at(0), Some(Tok::Ident(_, false)))
            && matches!(self.cursor.peek_at(1), Some(Tok::Bang));
        if !names_sheet {
            // `[Budget.xlsx]!Total`: a defined name of the other workbook.
            let names_name = matches!(self.cursor.peek_at(0), Some(Tok::Bang))
                && matches!(self.cursor.peek_at(1), Some(Tok::Ident(_, false)));
            if names_name {
                let _ = self.next();
                return self.qualified_name_at(raw.into(), false);
            }
            return self.structured_ref(raw, None);
        }

        let Some(Tok::Ident(sheet, _)) = self.next() else {
            unreachable!("peeked external sheet name");
        };
        let _ = self.next();
        self.sheet_ref_at(format!("{raw}{sheet}").into(), false)
    }

    fn ident_at(&mut self, name: Cow<'a, str>, quoted: bool, depth: usize) -> Result<Ast, String> {
        Self::guard_depth(depth)?;
        match self.peek() {
            Some(Tok::Structured(_)) => {
                let Some(Tok::Structured(raw)) = self.next() else {
                    unreachable!("peeked structured token");
                };
                return self.structured_ref(raw, Some(name));
            }
            Some(Tok::Colon) => {
                // A cell such as `A1` names no sheet: `A1:Sheet2!A3` is the
                // range operator between two references.
                let spans_sheets = matches!(self.cursor.peek_at(1), Some(Tok::Ident(..)))
                    && matches!(self.cursor.peek_at(2), Some(Tok::Bang))
                    && (quoted || parse_a1(&name).is_none());
                if spans_sheets {
                    return self.sheet_span_after(name, quoted);
                }
            }
            Some(Tok::Bang) => {
                let _ = self.next();
                return self.sheet_ref_at(name, quoted);
            }
            Some(Tok::LParen) => {
                let _ = self.next();
                return self.call_at(name, depth);
            }
            _ => {}
        }

        if name.eq_ignore_ascii_case("TRUE") {
            return Ok(Ast::Bool(true));
        }
        if name.eq_ignore_ascii_case("FALSE") {
            return Ok(Ast::Bool(false));
        }

        if matches!(self.peek(), Some(Tok::Colon | Tok::TrimColon(_))) {
            if let Some(range) = self.written_range_at(AreaEnd::of_name(name.as_ref()))? {
                return Ok(range);
            }
        }
        if let Some(CellRef { row, column, flags }) = parse_a1(name.as_ref()) {
            Ok(self.spill_suffix(Ast::Cell(row, column, flags)))
        } else if name.strip_suffix('.').and_then(parse_a1).is_some() {
            // `C1. :C8`: the dot of a trim operator cut off from its colon,
            // which Excel refuses; no name ends a cell with a dot.
            Err(NOT_EXPECTED.into())
        } else {
            self.features.names = true;
            Ok(Ast::Name((name.into_owned()).into()))
        }
    }

    /// `Sheet1:Sheet3!`, a reference that spans sheets, whose first sheet
    /// `name` the parser just read; the `:`, the last sheet and the `!`
    /// come next.
    fn sheet_span_after(&mut self, name: Cow<'a, str>, quoted: bool) -> Result<Ast, String> {
        let _ = self.next();
        let Some(Tok::Ident(last, last_quoted)) = self.next() else {
            unreachable!("peeked 3-D reference end");
        };
        let _ = self.next();
        // Excel quotes a span as a whole, so either quoted end quotes both.
        self.sheet_span_at(name.into_owned(), last.into_owned(), quoted || last_quoted)
    }

    /// One argument of a call: empty when a comma or the closing parenthesis
    /// comes first.
    #[inline]
    fn argument_at(&mut self, depth: usize) -> Result<Ast, String> {
        if matches!(self.peek(), Some(Tok::Comma | Tok::RParen)) {
            return Ok(Ast::Missing);
        }
        self.expr_at(depth + 1)
    }

    /// One argument of a LAMBDA. The last one is its body, a formula of its
    /// own; the others are names, which have no operator to mark.
    fn lambda_argument_at(&mut self, depth: usize) -> Result<Ast, String> {
        if matches!(self.peek(), Some(Tok::Comma | Tok::RParen)) {
            return Ok(Ast::Missing);
        }
        self.formula_at(depth + 1)
    }

    /// Takes the comma after an argument; whether another argument follows.
    #[inline]
    fn comma_follows(&mut self) -> bool {
        let comma = matches!(self.peek(), Some(Tok::Comma));
        if comma {
            let _ = self.next();
        }
        comma
    }

    /// The arguments of a call to `name` after its `(`.
    fn call_at(&mut self, name: Cow<'a, str>, depth: usize) -> Result<Ast, String> {
        let func = lookup_func(name.as_ref());
        if let Some(Func::Analysis(id)) = func {
            self.note_analysis_call(id);
        }
        let is_lambda = func == Some(Func::Analysis(crate::eval::analysis::LAMBDA_ID));
        let first = self.args.len();
        let mut more = !matches!(self.peek(), Some(Tok::RParen));
        while more {
            let argument = if is_lambda {
                self.lambda_argument_at(depth)?
            } else {
                self.argument_at(depth)?
            };
            self.args.push(argument);
            more = self.comma_follows();
        }
        // Excel refuses a call with more arguments; the error marks the last
        // token of the last one.
        if self.args.len() - first > crate::types::MAX_FUNCTION_ARGS {
            return Err(TOO_MANY_ARGUMENTS.into());
        }
        self.close_paren()?;
        // A built-in function's call that Excel refuses at entry, as typed
        // entry refuses it: a wrong argument count or a value where a
        // reference must be.
        let call_args = self.args.get(first..).unwrap_or(&[]);
        let refused = func.and_then(|found| {
            signatures::entry_refusal(found, call_args)
                .or_else(|| signatures::binding_name_refusal(found, call_args))
        });
        if let Some(refusal) = refused {
            return Err(refusal);
        }
        let arguments: Box<[Ast]> = self.args.drain(first..).collect();
        Ok(if let Some(known) = func {
            Ast::call(known, arguments)
        } else {
            if is_trim_function(&name) {
                return Err(NOT_EXPECTED.into());
            }
            self.features.names = true;
            Ast::UnknownFunc(Box::new(UnknownCall {
                name: name.into_owned(),
                args: arguments,
            }))
        })
    }

    const fn note_analysis_call(&mut self, id: u16) {
        use crate::eval::analysis::{GETPIVOTDATA_ID, LAMBDA_ID};

        match id {
            LAMBDA_ID => self.features.lambdas = true,
            GETPIVOTDATA_ID => self.features.pivot_data = true,
            _ if crate::eval::regex_patterns::is_regex_function(id) => self.features.regex = true,
            _ => {}
        }
    }

    fn sheet_ref_at(&mut self, sheet_name: Cow<'a, str>, quoted: bool) -> Result<Ast, String> {
        if quoted && !is_external_sheet(&sheet_name) && !sheet_name.contains(['\\', '/']) {
            if let Some((first, last)) = sheet_name.split_once(':') {
                return self.sheet_span_at(first.to_owned(), last.to_owned(), true);
            }
        }
        // `Sheet2!Rate`, a name scoped to a sheet, or `Budget.xlsx!Total`, a
        // name of another workbook: anything after `!` that is no cell or
        // column. The store binds it to a sheet of its own workbook, when
        // one has that name, else to the linked workbook.
        let names_name = matches!(self.peek(), Some(Tok::Ident(name, false)) if parse_a1(name).is_none())
            && !matches!(self.cursor.peek_at(1), Some(Tok::Colon));
        if names_name {
            return self.qualified_name_at(sheet_name, quoted);
        }
        // Excel writes a reference whose cells were deleted as `Sheet!#REF!`.
        if matches!(self.peek(), Some(Tok::Error(FormulaError::Ref))) {
            let _ = self.next();
            return Ok(Ast::InvalidRef);
        }
        self.features.sheet_refs = true;
        let start = self.area_end("!")?;
        let bound = self
            .sheets
            .and_then(|binding| (binding.resolve)(&sheet_name));
        self.features.detached_sheets |= bound.is_none();
        let trim = match self.peek() {
            Some(Tok::TrimColon(edges)) => Some(*edges),
            Some(Tok::Colon) => None,
            _ => return self.sheet_cell_at(sheet_name, quoted, start, bound),
        };
        if trim.is_none() && !self.sheet_area_follows(start) {
            return self.sheet_cell_at(sheet_name, quoted, start, bound);
        }
        let _ = self.next();
        // A trim reference names its sheet once, before its first end.
        let end = if trim.is_some() {
            self.area_end(":")?
        } else {
            let SheetAreaEnd {
                sheet: end_sheet,
                end,
            } = self.sheet_range_end(&sheet_name)?;
            if sheet_name_key(&end_sheet) != sheet_name_key(&sheet_name) {
                return Err("A range must stay on one sheet.".into());
            }
            end
        };
        let AreaRef {
            first_row: r0,
            first_column: c0,
            last_row: r1,
            last_column: c1,
            mut flags,
        } = area(start, end).ok_or(MIXED_AREA)?;
        flags.start = flags.start.with_quoted(quoted);
        let range = match bound {
            Some(handle) => Ast::AbsRange(SheetRef { handle }, r0, c0, r1, c1, flags),
            None => detached(sheet_name, quoted, Ast::Range(r0, c0, r1, c1, flags)),
        };
        Ok(match trim {
            Some(edges) => trimmed(edges, range),
            None => self.spill_suffix(range),
        })
    }

    /// The cell `start` after `sheet_name!`, which is no written range, and
    /// its spill `#`; on a sheet of this workbook when it is `bound`.
    fn sheet_cell_at(
        &mut self,
        sheet_name: Cow<'a, str>,
        quoted: bool,
        start: AreaEnd,
        bound: Option<SheetHandle>,
    ) -> Result<Ast, String> {
        let AreaEnd::Cell(CellRef {
            row,
            column,
            flags: cell_flags,
        }) = start
        else {
            return Err(LONE_AXIS.into());
        };
        let flags = cell_flags.with_quoted(quoted);
        let reference = match bound {
            Some(handle) => Ast::AbsCell(SheetRef { handle }, row, column, flags),
            None => detached(sheet_name, quoted, Ast::Cell(row, column, flags)),
        };
        Ok(self.spill_suffix(reference))
    }

    /// The cell or range after the `!` of a 3-D reference from sheet `first`
    /// to sheet `last`.
    #[cold]
    fn sheet_span_at(&mut self, first: String, last: String, quoted: bool) -> Result<Ast, String> {
        self.features.sheet_refs = true;
        let start = self.area_end("!")?;
        let (
            cell,
            AreaRef {
                first_row: row_start,
                first_column: col_start,
                last_row: row_end,
                last_column: col_end,
                flags: range_flags,
            },
        ) = if matches!(self.peek(), Some(Tok::Colon)) {
            let _ = self.next();
            (false, self.area_after_colon(start)?)
        } else if let AreaEnd::Cell(cell) = start {
            (true, normalize_range(cell, cell))
        } else {
            return Err(LONE_AXIS.into());
        };

        let endpoint = |name: String| match self.sheets.and_then(|binding| (binding.resolve)(&name))
        {
            Some(handle) => SheetSpanEndpoint {
                handle,
                name: None,
                quoted,
            },
            None => SheetSpanEndpoint {
                handle: SheetHandle::NONE,
                name: Some(name.into_boxed_str()),
                quoted,
            },
        };
        let mut span = SheetSpanRef {
            first: endpoint(first),
            last: endpoint(last),
            sheets: Vec::new(),
            row_start,
            col_start,
            row_end,
            col_end,
            flags: range_flags,
            cell,
        };
        if span.first.handle.is_none() || span.last.handle.is_none() {
            self.features.detached_sheets = true;
        } else if let Some(binding) = self.sheets {
            (binding.place_span)(&mut span);
        } else {
            // A parse without sheet bindings keeps the span as written.
        }
        Ok(Ast::SheetSpan(Box::new(span)))
    }

    /// The defined name after `sheet_name!`: of a sheet of this workbook
    /// (`Sheet2!Rate`) or of another workbook (`Budget.xlsx!Total`). It stays
    /// detached until the store binds it (`CellStore::bind_formula_names`).
    #[cold]
    fn qualified_name_at(&mut self, sheet_name: Cow<'a, str>, quoted: bool) -> Result<Ast, String> {
        let Some(Tok::Ident(name, _)) = self.next() else {
            return Err(NOT_EXPECTED.into());
        };
        self.features.names = true;
        self.features.detached_sheets = true;

        Ok(detached(
            sheet_name,
            quoted,
            Ast::Name(name.into_owned().into()),
        ))
    }

    /// `A1#` refers to the whole spill of the formula in A1. It is stored as
    /// `ANCHORARRAY(A1)`, the form that XLSX files use. Excel also takes `#`
    /// after a range (`A1:Y1#`, `ANCHORARRAY(A1:Y1)`), which is `#REF!`.
    fn spill_suffix(&mut self, anchor: Ast) -> Ast {
        if matches!(self.peek(), Some(Tok::Hash)) {
            let _ = self.next();
            Ast::call(Func::AnchorArray, (vec![anchor]).into())
        } else {
            anchor
        }
    }

    /// The end of `Sheet1!A1:B2` or of `Sheet1!A1:Sheet1!B2`, with the sheet
    /// the end names.
    fn sheet_range_end(&mut self, sheet_name: &str) -> Result<SheetAreaEnd, String> {
        let first = self.next();
        if let Some(Tok::Ident(end_sheet, _)) = &first {
            if matches!(self.peek(), Some(Tok::Bang)) {
                let end_sheet_name = end_sheet.to_string();
                let _ = self.next();
                return Ok(SheetAreaEnd {
                    sheet: end_sheet_name,
                    end: self.area_end("!")?,
                });
            }
        }

        let end = first
            .as_ref()
            .and_then(AreaEnd::of)
            .ok_or_else(|| missing_area_end(":"))?;
        Ok(SheetAreaEnd {
            sheet: sheet_name.to_owned(),
            end,
        })
    }

    fn area_end(&mut self, after: &str) -> Result<AreaEnd, String> {
        self.next()
            .as_ref()
            .and_then(AreaEnd::of)
            .ok_or_else(|| missing_area_end(after))
    }

    /// The range from `start` to the end after the `:` just read.
    fn area_after_colon(&mut self, start: AreaEnd) -> Result<AreaRef, String> {
        let end = self.area_end(":")?;
        area(start, end).ok_or_else(|| MIXED_AREA.into())
    }
}

/// The end of a range on one sheet and the sheet that end names, as
/// `Sheet1!A1:Sheet1!B2` repeats it.
struct SheetAreaEnd {
    sheet: String,
    end: AreaEnd,
}

const MIXED_AREA: &str = "A range joins two cells, two columns or two rows.";
const RANGE_OF_VALUE: &str = "A range needs a reference on each side of :, not a value.";
const LONE_AXIS: &str = "A column or row needs a range such as A:A or 1:1.";
const NOT_EXPECTED: &str = "This is not expected here.";
const MISSING_CLOSE_PAREN: &str = "Add ) to close the (.";
const TOO_MANY_ARGUMENTS: &str = "A function takes at most 255 arguments.";
const TOO_MANY_LEVELS: &str = "The formula has too many nested levels.";
/// The most calls of a value that may follow one another, as in
/// `LAMBDA(x,x)(1)(2)`, also in an argument or a callee.
const NESTED_CALL_LIMIT: usize = PARSE_RECURSION_LIMIT;

/// Whether `name` is the function an XLSX file stores a trim reference as
/// (`_xlfn._TRO_ALL`, or without its prefix), which Excel refuses typed: a
/// formula writes the operator (`C1.:.C8`).
#[cold]
#[inline(never)]
fn is_trim_function(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    let bare = upper.strip_prefix("_XLFN.").unwrap_or(&upper);
    matches!(bare, "_TRO_ALL" | "_TRO_LEADING" | "_TRO_TRAILING")
}

/// `target` on the sheet `sheet_name`, which this workbook does not have.
fn detached(sheet_name: Cow<'_, str>, quoted: bool, target: Ast) -> Ast {
    Ast::Detached(Box::new(DetachedRef {
        sheet: UnresolvedSheetRef {
            name: sheet_name.into_owned(),
            quoted,
        },
        target,
    }))
}

/// `range` without the blank edges `edges` names: a trim reference.
fn trimmed(edges: TrimEdges, range: Ast) -> Ast {
    let arguments: Box<[Ast]> = Box::new([range]);
    Ast::call(Func::TrimRef(edges), arguments)
}

fn missing_area_end(after: &str) -> String {
    format!("Enter a cell, column or row after {after}.")
}

/// Ends a row of an array constant that held `row_len` values. The first
/// row sets `columns`, 0 before it, the width every other row must have.
fn end_array_row(columns: &mut usize, row_len: usize) -> Result<(), String> {
    if *columns == 0 {
        *columns = row_len;
    }
    if row_len != *columns {
        return Err("All rows of an array constant must have the same length.".into());
    }
    Ok(())
}

/// The lookup key of a defined name of another workbook, from the text a
/// formula writes: `Budget.xlsx!Total`, `'C:\Reports\Budget.xlsx'!Total`,
/// `[Budget.xlsx]!Total` and `'C:\Reports\[Budget.xlsx]'!Total` all give
/// `[BUDGET.XLSX]!TOTAL`; the sheet-scoped `[Budget.xlsx]Annual!Total`
/// gives `[BUDGET.XLSX]ANNUAL!TOTAL`. The folder and the letter case are
/// left out, as for link sheets. A quote in a book or sheet name stays
/// doubled, as a quoted formula writes it. `None` for text without `!`.
pub(crate) fn external_name_key(text: &str) -> Option<String> {
    let (quoted_qualifier, name) = text.rsplit_once('!')?;
    let qualifier = quoted_qualifier
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
        .unwrap_or(quoted_qualifier);
    let key = if let Some(start) = qualifier.rfind('[') {
        format!("{}!{name}", &qualifier[start..])
    } else {
        let folder_end = qualifier.rfind('\\').max(qualifier.rfind('/'));
        let book = folder_end.map_or(qualifier, |at| &qualifier[at + 1..]);
        format!("[{book}]!{name}")
    };
    Some(key.to_uppercase())
}

/// The lookup key of a defined name: the name without case. A name of a
/// linked workbook, such as `Budget.xlsx!Total`, has the key of
/// `external_name_key`, so every spelling of it finds the same name.
pub(crate) fn workbook_name_key(value: &str) -> String {
    external_name_key(value).unwrap_or_else(|| sheetwrite_base::name_key(value))
}

/// Whether two table or column names are the same name, as
/// `workbook_name_key` compares them, without building the keys for the
/// usual ASCII names.
pub(crate) fn same_name(left: &str, right: &str) -> bool {
    if left.is_ascii() && right.is_ascii() && !left.contains('!') && !right.contains('!') {
        return left.eq_ignore_ascii_case(right);
    }
    workbook_name_key(left) == workbook_name_key(right)
}

/// Whether a sheet reference names a sheet of another workbook:
/// `[Budget.xlsx]Annual` or `C:\Reports\[Budget.xlsx]Annual`. Excel sheet
/// names cannot hold `[` or `]`, so a bracket marks the workbook.
pub(crate) fn is_external_sheet(name: &str) -> bool {
    name.contains(']')
}

fn trailing_token_error(tok: &Tok<'_>) -> String {
    if matches!(tok, Tok::RParen) {
        "This ) has no matching (.".into()
    } else {
        NOT_EXPECTED.into()
    }
}

/// The leading `=` is optional.
pub(crate) fn parse(source: &str) -> Result<Ast, String> {
    parse_with_features(source).map(|(ast, _)| ast)
}

/// [`parse`], with the resolution steps the formula needs.
pub(crate) fn parse_with_features(source: &str) -> ParseResult {
    parse_source(source, None)
}

/// [`parse`] for the formula of a defined name, where a comma outside
/// parentheses is the union operator.
pub(crate) fn parse_name(source: &str) -> Result<Ast, String> {
    parse_body_with(formula_body(source), None, Parser::name_expr).map(|(ast, _)| ast)
}

/// [`parse_with_features`], binding sheet names to their stable handles,
/// placing 3-D references and binding table references while the tree is
/// built. During ingest, a formula of the same shape as one parsed before
/// it gets a copy of that tree instead of a parse (`template`). A formula
/// that does not parse is `#VALUE!`; its caller stores the error, not the
/// parser's message.
#[expect(
    clippy::map_err_ignore,
    reason = "the store keeps #VALUE! for a formula that does not parse, not the message"
)]
pub(crate) fn parse_bound_with_features(
    source: &str,
    resolve: &SheetResolver<'_>,
    place_span: &SpanPlacer<'_>,
    bind_table: &TableBinder<'_>,
) -> Result<ParsedFormula, FormulaError> {
    let binding = SheetBinding {
        resolve,
        place_span,
        bind_table,
    };
    parse_source(source, Some(binding))
        .map(|(ast, features)| ParsedFormula { ast, features })
        .map_err(|_| FormulaError::Value)
}

/// Formula text without its surrounding space and leading `=`.
fn formula_body(source: &str) -> &str {
    let trimmed = source.trim();
    trimmed.strip_prefix('=').unwrap_or(trimmed)
}

fn parse_source(source: &str, sheets: Option<SheetBinding<'_>>) -> ParseResult {
    let body = formula_body(source);
    // Only ingest binds references, and only ingest meets long runs of
    // formulas of one shape, so only its parses look for a kept tree.
    if let Some(binding) = sheets.filter(|_| looks_for_shapes()) {
        return reuse_or_parse(body, binding.resolve, || parse_body(body, sheets));
    }
    parse_body(body, sheets)
}

/// Parses formula text without its `=`.
fn parse_body(body: &str, sheets: Option<SheetBinding<'_>>) -> ParseResult {
    parse_body_with(body, sheets, Parser::formula)
}

/// Parses formula text without its `=` with `read`, which reads the whole
/// formula.
fn parse_body_with<'a, 's>(
    body: &'a str,
    sheets: Option<SheetBinding<'s>>,
    read: impl FnOnce(&mut Parser<'a, 's>) -> Result<Ast, String>,
) -> ParseResult {
    let mut parser = Parser {
        cursor: Cursor::over_text(body),
        features: ParseFeatures::default(),
        sheets,
        args: PARSE_ARGS.take(),
    };
    let parsed = read(&mut parser);
    let trailing = match parsed {
        Ok(_) => parser.peek().map(trailing_token_error),
        Err(_) => None,
    };
    // A failed parse leaves the arguments of its open calls behind.
    parser.args.clear();
    PARSE_ARGS.set(std::mem::take(&mut parser.args));
    if let Some(error) = parser.cursor.lex_error() {
        return Err(error);
    }
    let ast = parsed?;
    if let Some(error) = trailing {
        return Err(error);
    }
    Ok((ast, parser.features))
}

/// The first error of the parser in `toks`, which end with [`Tok::End`], and
/// the index of the token it marks: the token that the parser read last, or
/// the first token after a complete formula. `None` when the tokens form one
/// formula. This is the parse of `parse` on tokens from formula help's
/// tolerant lexer, so formula help reports exactly what the parser rejects.
pub(crate) fn first_parse_error(toks: Vec<Tok<'_>>) -> Option<(String, usize)> {
    let mut parser = Parser {
        cursor: Cursor::over_tokens(toks),
        features: ParseFeatures::default(),
        sheets: None,
        args: Vec::new(),
    };

    let result = parser.formula();
    let read = parser.cursor.consumed;
    match result {
        Ok(_) => match parser.peek() {
            None | Some(Tok::End) => None,
            Some(tok) => Some((trailing_token_error(tok), read)),
        },
        Err(message) => Some((message, read.saturating_sub(1))),
    }
}
