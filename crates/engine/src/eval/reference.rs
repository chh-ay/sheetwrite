//! References whose coordinates are known only during evaluation.
//!
//! Decision: OFFSET and INDIRECT are volatile, as in Excel, instead of
//! recording the cells each evaluation read as dynamic graph edges.
//! - Every edit already recalculates the volatile set and its static readers,
//!   so an edited target always refreshes the formula.
//! - Dynamic edges would retain up to the range budget per formula, need a
//!   bound and an eviction rule, and need repair on every row or column edit.
//!   Volatility retains no edges and needs no structural repair, because the
//!   next evaluation reads the reference again.
//! - Workbooks without these functions pay nothing: the volatile set stays
//!   empty, and nonvolatile recalculation has no new per-cell check.
//! - The cost is paid by workbooks that use them: one evaluation of each such
//!   formula per edit (about 5 ms per edit for 10,000 OFFSET formulas).
//!
//! Runtime reads go through the shared [`EvalPass`], so a reference that
//! reaches its own formula meets the visiting set and returns a circular reference.
//!
//! Evaluation resolves the calls where it meets them, inside the live LET and
//! LAMBDA scopes. Formula cells also rewrite the calls into plain references
//! before evaluation, so consumers that accept only a written reference
//! (ROWS, SUMIF, INDEX, ...) see one.

use std::cell::RefCell;
use std::rc::Rc;

use crate::calc::{
    parse_a1, write_column_letters, Ast, CellRef, Func, NameUse, RangeFlags, RefFlags, SheetRef,
};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellRange, EvalResult, FormulaError, Value};

use super::almost_whole::position_from;
use super::argument::{Argument, Reference};
use super::branches::chooses_arguments;
use super::lookup::positive_index;
use super::matrix::{optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_COLS, SPILL_MAX_ROWS};
use super::place::{current_formula_origin, read_shifted};
use super::reference_list::lists_references;
use super::shape::Extent;
use super::value::{bool_from_value, number_from_value, text_from_value};
use super::{address_text, sheet_envelopes, EvalAt, EvalPass};

const OFFSET_MIN_ARGS: usize = 3;
const OFFSET_MAX_ARGS: usize = 5;

/// Where a call sits in the tree that the formula-cell rewrite walks.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum RewriteScope {
    /// The formula's own result: a one-cell reference stays a range, so the
    /// spill path still sees an array-producing expression.
    Root,
    /// Any other position: a one-cell reference becomes a cell, which scalar
    /// consumers such as IF and IFERROR read as a value.
    Nested,
    /// In the arguments of LET, a call or a helper, whose names are bound only
    /// during evaluation. Only `A1#` and defined names are rewritten here;
    /// evaluation resolves the calls.
    Deferred,
    /// In the body of a LAMBDA: as [`Self::Deferred`], and defined names stay
    /// too. The body may use the LAMBDA's own name, and each call decides
    /// whether that goes on.
    Body,
    /// In an argument that IF, CHOOSE and the like may never evaluate. Nothing in it
    /// is read here, `A1#` neither: evaluation resolves all of it, if it gets there.
    Branch,
}

/// Where the reference rewrite stands: the evaluation it resolves calls for,
/// and the scope of the node it is at.
#[derive(Clone, Copy)]
pub(super) struct RewriteAt {
    pub(super) at: EvalAt,
    pub(super) scope: RewriteScope,
}

impl RewriteAt {
    /// A child node: one call deeper, in the child scope.
    const fn child(self) -> Self {
        Self {
            at: self.at.deeper(),
            scope: self.scope.child(),
        }
    }

    const fn deeper_in(self, scope: RewriteScope) -> Self {
        Self {
            at: self.at.deeper(),
            scope,
        }
    }
}

impl RewriteScope {
    const fn child(self) -> Self {
        match self {
            Self::Deferred => Self::Deferred,
            Self::Body => Self::Body,
            Self::Branch => Self::Branch,
            Self::Root | Self::Nested => Self::Nested,
        }
    }

    /// The scope of arguments that are resolved only during evaluation.
    const fn deferred(self) -> Self {
        match self {
            Self::Body => Self::Body,
            Self::Branch => Self::Branch,
            Self::Root | Self::Nested | Self::Deferred => Self::Deferred,
        }
    }

    /// The scope of an argument that may never be evaluated.
    const fn branch(self) -> Self {
        match self {
            Self::Body => Self::Body,
            Self::Root | Self::Nested | Self::Deferred | Self::Branch => Self::Branch,
        }
    }

    /// What replaces an OFFSET or INDIRECT call at this position whose range
    /// resolved to `resolved`; `None` keeps the call. A #REF! becomes the node
    /// consumers already know. Other errors keep the call below the root, so
    /// evaluation reports them where they occur. At the root the error is the
    /// result; keeping the call there would charge the spill budget for an
    /// unknown shape on every recalculation.
    fn resolved_node(self, resolved: Result<CellRange, FormulaError>) -> Option<Ast> {
        match resolved {
            Ok(range) if self == Self::Nested => Some(reference_ast(range)),
            Ok(range) => Some(range_ast(range)),
            Err(FormulaError::Ref) => Some(Ast::InvalidRef),
            Err(error) if self == Self::Root => {
                Some(Ast::Array(Box::new(crate::calc::ArrayLiteral {
                    columns: 1,
                    values: Rc::from([Value::Error(error)]),
                    references: None,
                })))
            }
            Err(_) => None,
        }
    }
}

/// Whether calls of `func` are references that evaluation resolves: OFFSET,
/// INDIRECT, the range operator (`A1:INDEX(B1:B9,3)`) and the trim
/// references (`A1:.B9`).
pub(super) const fn is_runtime_reference(func: Func) -> bool {
    matches!(
        func,
        Func::Offset | Func::Indirect | Func::RangeOp | Func::TrimRef(_)
    )
}

/// Whether `ast` resolves a reference at run time ([`is_runtime_reference`]),
/// through the defined names it reads too.
pub(super) fn ast_contains_runtime_ref(ast: &Ast, names: NameScope<'_>) -> bool {
    let contains = move |child: &Ast| ast_contains_runtime_ref(child, names);
    match ast {
        Ast::Func(func, ..) if is_runtime_reference(*func) => true,
        Ast::Func(_, arguments, _) => arguments.iter().any(contains),
        Ast::UnknownFunc(call) => {
            let arguments = &call.args;
            arguments.iter().any(contains)
        }
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            contains(left) || contains(right)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => contains(inner),
        Ast::Chain(chain, _) => chain.operands().any(contains),
        Ast::LetSlot { expression, .. } => contains(expression),
        Ast::DefinedName(used, _) => {
            names.formula_satisfies_family(*used, ast_contains_runtime_ref)
        }
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::Detached(_)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::RegexPattern(_) => false,
        Ast::Lambda(definition) => contains(&definition.body),
    }
}

/// Whether the formula-cell rewrite replaces a node in `ast`: an `A1#`, a
/// runtime reference, or a defined name.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is replaced only through its children"
)]
fn rewrite_replaces(ast: &Ast) -> bool {
    match ast {
        Ast::Func(func, ..) if *func == Func::AnchorArray || is_runtime_reference(*func) => true,
        Ast::DefinedName(..) => true,
        _ => ast.any_child(&mut rewrite_replaces),
    }
}

const fn sheet_ref(handle: SheetHandle) -> SheetRef {
    SheetRef { handle }
}

/// [`range_ast`], but one cell is a cell, which also reads as a value.
pub(super) const fn reference_ast(range: CellRange) -> Ast {
    if !is_single_cell(range) {
        return range_ast(range);
    }

    Ast::AbsCell(
        sheet_ref(range.sheet),
        range.row_start,
        range.col_start,
        RefFlags::ABSOLUTE,
    )
}

/// A reference this evaluation computed. It names the cells it was computed
/// for, so it is `$`-fixed and a reference shift does not move it again.
pub(super) const fn range_ast(range: CellRange) -> Ast {
    Ast::AbsRange(
        sheet_ref(range.sheet),
        range.row_start,
        range.col_start,
        range.row_end,
        range.col_end,
        RangeFlags::ABSOLUTE,
    )
}

pub(super) const fn is_single_cell(range: CellRange) -> bool {
    range.row_start == range.row_end && range.col_start == range.col_end
}

/// What OFFSET and INDIRECT had each formula read last.
pub(super) type ChosenReads = crate::formula_slots::FormulaMap<RuntimeReads>;

/// The ranges runtime references resolved to in one anchor evaluation.
#[derive(Clone, Default)]
pub(super) struct RuntimeReads {
    pub(super) ranges: Vec<CellRange>,
    /// Past [`RUNTIME_READ_LIMIT`] the ranges are bounding ranges that can
    /// cover cells the anchor never read, so a change inside them does not
    /// prove that the anchor read it.
    pub(super) merged: bool,
}

thread_local! {
    /// The reads of the spill anchor being evaluated; `None` outside such an
    /// evaluation. The spill loop uses them to find anchors that read a spill
    /// installed after them.
    static RUNTIME_READS: RefCell<Option<RuntimeReads>> = const { RefCell::new(None) };
}

/// Suspends dependency recording while a read-only preview runs, including
/// a preview requested from inside an enclosing evaluation.
pub(super) struct RuntimeReadPause(Option<RuntimeReads>);

impl RuntimeReadPause {
    pub(super) fn enter() -> Self {
        Self(RUNTIME_READS.with(|reads| reads.replace(None)))
    }
}

impl Drop for RuntimeReadPause {
    fn drop(&mut self) {
        _ = RUNTIME_READS.with(|reads| reads.replace(self.0.take()));
    }
}

/// Starts recording runtime reads and returns the enclosing recording, which
/// [`finish_runtime_reads`] restores.
pub(super) fn start_runtime_reads() -> Option<RuntimeReads> {
    RUNTIME_READS.with(|reads| reads.replace(Some(RuntimeReads::default())))
}

/// The reads recorded since the matching [`start_runtime_reads`].
pub(super) fn finish_runtime_reads(enclosing: Option<RuntimeReads>) -> RuntimeReads {
    RUNTIME_READS
        .with(|reads| reads.replace(enclosing))
        .unwrap_or_default()
}

/// Recorded ranges kept apart per anchor evaluation. Past it, ranges merge
/// into one bounding range per sheet: a LAMBDA can resolve a reference per
/// element, and a coarser range only requeues an anchor more often.
const RUNTIME_READ_LIMIT: usize = 256;

fn record_runtime_read(reads: &mut RuntimeReads, range: CellRange) {
    if reads.ranges.len() < RUNTIME_READ_LIMIT {
        reads.ranges.push(range);
        return;
    }

    let merged = sheet_envelopes(reads.ranges.drain(..).chain(std::iter::once(range)));
    reads.ranges = merged;
    reads.merged = true;
}

impl CellStore {
    /// The range a runtime reference ([`is_runtime_reference`]) refers to now.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
    )]
    pub(super) fn runtime_range(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        let EvalAt { sheet, depth } = at;
        let range = match func {
            Func::Offset => self.offset_reference(arguments, sheet, pass, depth)?,
            Func::Indirect => self.indirect_reference(arguments, sheet, pass, depth)?,
            Func::RangeOp => self.range_operator_range(arguments, at, pass)?,
            Func::TrimRef(edges) => self.trimmed_range(arguments, edges, sheet, pass)?,
            _ => return Err(FormulaError::Ref),
        };

        let is_past_rows = range.row_end as usize >= SPILL_MAX_ROWS;
        let is_named = func == Func::Indirect && range.is_row_of_emptied_table();
        if (is_past_rows && !is_named) || range.col_end as usize >= SPILL_MAX_COLS {
            return Err(FormulaError::Ref);
        }

        RUNTIME_READS.with(|slot| {
            if let Some(reads) = slot.borrow_mut().as_mut() {
                record_runtime_read(reads, range);
            }
        });
        Ok(range)
    }

    /// A scalar context reads a one-cell reference as that cell. A larger
    /// reference is `#VALUE!`, as a written range is in the same place.
    pub(super) fn eval_runtime_reference(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Value {
        if lists_references(func, arguments, pass.shapes(self.name_scope(at.sheet))) {
            return Value::Error(FormulaError::Value);
        }

        match self.runtime_range(func, arguments, at, pass) {
            Ok(range) if is_single_cell(range) => self.eval_at(
                EvalAt::new(range.sheet, at.depth + 1),
                range.row_start as usize,
                range.col_start as usize,
                pass,
            ),
            Ok(_) => Value::Error(FormulaError::Value),
            Err(error) => Value::Error(error),
        }
    }

    pub(super) fn eval_runtime_reference_matrix(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let range = self.runtime_range(func, arguments, at, pass)?;
        self.eval_matrix_arg(&range_ast(range), at.sheet, pass, at.depth + 1)
    }

    /// A copy of a formula's tree in which every `A1#` is the range its anchor
    /// spills into now, and every OFFSET or INDIRECT outside LET and LAMBDA is
    /// the reference it resolves to now.
    pub(super) fn resolve_spill_refs(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Ast {
        // A formula that is one call over arguments the rewrite keeps becomes
        // the node its range resolves to, so the arguments are not copied.
        if let Ast::Func(func, arguments, _) = ast {
            let shapes = pass.shapes(self.name_scope(sheet));
            if is_runtime_reference(*func)
                && !arguments.iter().any(rewrite_replaces)
                && !lists_references(*func, arguments, shapes)
            {
                let range =
                    self.runtime_range(*func, arguments, EvalAt::new(sheet, depth + 1), pass);
                return RewriteScope::Root
                    .resolved_node(range)
                    .unwrap_or_else(|| ast.clone());
            }
        }
        let mut resolved = ast.clone();
        let root = RewriteAt {
            at: EvalAt::new(sheet, depth),
            scope: RewriteScope::Root,
        };
        self.rewrite_references(&mut resolved, root, pass);
        resolved
    }

    /// The expansion of a LET whose arguments call OFFSET or INDIRECT, with
    /// those calls rewritten inside the LET's live slot scope. Bindings that
    /// the calls read are evaluated once and cached for the evaluation that
    /// follows in the same scope.
    pub(super) fn resolve_let_runtime_refs(
        &self,
        arguments: &[Ast],
        mut expanded: Ast,
        rewrite: RewriteAt,
        pass: &mut EvalPass<'_>,
    ) -> Ast {
        if arguments
            .iter()
            .any(|argument| ast_contains_runtime_ref(argument, self.name_scope(rewrite.at.sheet)))
        {
            self.rewrite_references(&mut expanded, rewrite, pass);
        }
        expanded
    }

    fn rewrite_references(&self, ast: &mut Ast, rewrite: RewriteAt, pass: &mut EvalPass<'_>) {
        let RewriteAt {
            at: EvalAt { sheet, depth },
            ..
        } = rewrite;
        if depth > crate::types::FORMULA_RECURSION_LIMIT {
            return;
        }
        match ast {
            Ast::Func(Func::AnchorArray, arguments, _) => {
                if rewrite.scope != RewriteScope::Branch {
                    *ast = self.read_spill_reference(arguments, EvalAt::new(sheet, depth), pass);
                }
            }
            Ast::Func(func, arguments, _) if is_runtime_reference(*func) => {
                if let Some(node) = self.rewritten_runtime_call(*func, arguments, rewrite, pass) {
                    *ast = node;
                }
            }
            Ast::Func(Func::Let | Func::Analysis(_), arguments, _) => {
                self.rewrite_deferred(arguments, rewrite, pass)
            }
            Ast::UnknownFunc(call) => self.rewrite_deferred(&mut call.args, rewrite, pass),
            Ast::Func(func, arguments, _) if chooses_arguments(*func) => {
                let mut place = rewrite.child();
                for argument in arguments {
                    self.rewrite_references(argument, place, pass);
                    place = rewrite.deeper_in(rewrite.scope.branch());
                }
            }
            Ast::Lambda(definition) => {
                let body = &mut Rc::make_mut(definition).body;
                self.rewrite_references(body, rewrite.deeper_in(RewriteScope::Body), pass);
            }
            Ast::DefinedName(used, _) => {
                if let Some(node) = self.written_out_name(*used, rewrite, pass) {
                    *ast = node;
                }
            }
            Ast::Func(..)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::Chain(..)
            | Ast::LetSlot { .. }
            | Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Name(_)
            | Ast::UnresolvedStructured(_)
            | Ast::Structured(_)
            | Ast::Cell(..)
            | Ast::Detached(_)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::InvalidRef
            | Ast::LetName { .. }
            | Ast::Array(_) => {
                ast.fold_children_mut(&mut |node| {
                    self.rewrite_references(node, rewrite.child(), pass);
                    false
                });
            }
            Ast::Parameter { .. } | Ast::RegexPattern(_) => {}
        }
    }

    /// What takes the place of a use of the name `used`: its formula, placed for
    /// the formula's cell and rewritten. The copy is only evaluated, never
    /// written back. `None` keeps the use, as for a named range or in the
    /// body of a LAMBDA.
    ///
    /// The read of the name lasts until the names in its formula are written
    /// out too, so one that comes back to it finds it undefined. That becomes
    /// an error in the copy, which is evaluated without the read.
    fn written_out_name(
        &self,
        used: NameUse,
        rewrite: RewriteAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Ast> {
        if rewrite.scope == RewriteScope::Body {
            return None;
        }
        let read = self.name_scope(rewrite.at.sheet).read(used);
        if let Some(error) = read.chain_error() {
            return Some(Ast::Error(error));
        }
        let mut formula = read.placed_formula()?;
        self.rewrite_references(&mut formula, rewrite.deeper_in(rewrite.scope), pass);
        Some(formula)
    }

    /// The node an OFFSET or INDIRECT call resolves to once its arguments
    /// are rewritten; `None` keeps the call, as a deferred scope does.
    fn rewritten_runtime_call(
        &self,
        func: Func,
        arguments: &mut [Ast],
        rewrite: RewriteAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Ast> {
        for argument in arguments.iter_mut() {
            self.rewrite_references(argument, rewrite.child(), pass);
        }
        let shapes = pass.shapes(self.name_scope(rewrite.at.sheet));
        if !matches!(rewrite.scope, RewriteScope::Root | RewriteScope::Nested)
            || lists_references(func, arguments, shapes)
        {
            return None;
        }
        rewrite
            .scope
            .resolved_node(self.runtime_range(func, arguments, rewrite.at.deeper(), pass))
    }

    /// Rewrites `arguments`, whose runtime references are resolved only when
    /// the call that holds them is evaluated.
    fn rewrite_deferred(&self, arguments: &mut [Ast], rewrite: RewriteAt, pass: &mut EvalPass<'_>) {
        let deferred = rewrite.deeper_in(rewrite.scope.deferred());
        for argument in arguments {
            self.rewrite_references(argument, deferred, pass);
        }
    }

    fn offset_reference(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<CellRange, FormulaError> {
        if !(OFFSET_MIN_ARGS..=OFFSET_MAX_ARGS).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }

        let at = EvalAt::new(sheet, depth + 1);
        let base = self.eval_argument(&arguments[0], at, pass);
        let Reference::Range(named) = base.into_reference()? else {
            return Err(FormulaError::Value);
        };
        let source = named.in_place()?;
        let mut number = |index: usize| match arguments.get(index) {
            None | Some(Ast::Missing) => Ok(None),
            Some(expression) => {
                number_from_value(&self.eval_ast(expression, sheet, pass, depth + 1)).map(Some)
            }
        };
        let (rows, columns, height, width) = (number(1)?, number(2)?, number(3)?, number(4)?);
        let (row_start, row_end) = offset_span(
            (source.row_start, source.row_end),
            rows,
            height,
            SPILL_MAX_ROWS,
        )?;
        let (col_start, col_end) = offset_span(
            (source.col_start, source.col_end),
            columns,
            width,
            SPILL_MAX_COLS,
        )?;
        Ok(CellRange::new(
            source.sheet,
            row_start,
            col_start,
            row_end,
            col_end,
        ))
    }

    fn indirect_reference(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<CellRange, FormulaError> {
        if arguments.is_empty() || arguments.len() > 2 {
            return Err(FormulaError::Value);
        }

        let value = self.eval_ast(&arguments[0], sheet, pass, depth + 1);
        if let Value::Error(error) = value {
            return Err(error);
        }
        let text = text_from_value(&value)?;
        // Left empty, it is FALSE: `=INDIRECT("A1",)` reads R1C1 text.
        let a1 = match arguments.get(1) {
            None => true,
            Some(expression) => {
                bool_from_value(&self.eval_ast(expression, sheet, pass, depth + 1))?
            }
        };

        // The formula parser trims spaces, strips `=` and unwraps brackets;
        // reference text must not get those, so `"=A1"` stays #REF! as in Excel.
        if text.trim() != text || text.starts_with(['=', '(']) {
            return Err(FormulaError::Ref);
        }

        let converted;
        let source = if a1 {
            text.as_ref()
        } else {
            converted = match r1c1_to_a1(&text, current_formula_origin().unwrap_or_default()) {
                Ok(converted) => converted,
                Err(error) => return self.indirect_named_reference(&text, sheet).ok_or(error),
            };
            &converted
        };
        // A plain cell address, the usual INDIRECT text, is the cell the
        // formula parse below would find, without the parse.
        if let Some(CellRef {
            row: target_row,
            column: target_col,
            ..
        }) = parse_a1(source)
        {
            let formula_sheet = self.name_scope(sheet).sheet;
            return Ok(CellRange::new(
                formula_sheet,
                target_row,
                target_col,
                target_row,
                target_col,
            ));
        }
        let (row, column) = current_formula_origin().unwrap_or_default();
        let entry = self.parse_formula_entry(source, sheet, row, column);
        entry
            .ast
            .as_ref()
            .and_then(|ast| read_shifted((0, 0), || range_from_ast(ast, self.name_scope(sheet))))
            .or_else(|| self.indirect_named_reference(source, sheet))
            .ok_or(FormulaError::Ref)
    }

    fn indirect_named_reference(
        &self,
        text: &str,
        formula_sheet: SheetHandle,
    ) -> Option<CellRange> {
        let (sheet, name) = match text.rsplit_once('!') {
            Some((qualifier, name)) => {
                let unquoted = qualifier
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''));
                let title = unquoted.unwrap_or(qualifier).replace("''", "'");
                (self.sheet_called(&title)?, name)
            }
            None => (formula_sheet, text),
        };
        let (row, column) = current_formula_origin().unwrap_or_default();
        let entry = self.parse_formula_entry(name, sheet, row, column);
        match entry.ast.as_ref()? {
            Ast::Structured(_) => range_from_ast(entry.ast.as_ref()?, self.name_scope(sheet)),
            Ast::DefinedName(used, _) => self.name_scope(sheet).read(*used).range(),
            Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Name(_)
            | Ast::UnresolvedStructured(_)
            | Ast::Cell(..)
            | Ast::Detached(_)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::InvalidRef
            | Ast::Func(..)
            | Ast::UnknownFunc(..)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::Chain(..)
            | Ast::LetSlot { .. }
            | Ast::LetName { .. }
            | Ast::Array { .. }
            | Ast::Parameter { .. }
            | Ast::Lambda(_)
            | Ast::RegexPattern(_) => None,
        }
    }
}

fn r1c1_to_a1(text: &str, origin: (u32, u32)) -> Result<String, FormulaError> {
    let (prefix, reference) = text
        .rsplit_once('!')
        .map_or(("", text), |(sheet, reference)| {
            (&text[..sheet.len() + 1], reference)
        });
    let mut output = String::from(prefix);
    for (index, part) in reference.split(':').enumerate() {
        if index > 1 {
            return Err(FormulaError::Ref);
        }
        if index != 0 {
            output.push(':');
        }
        let endpoint = part.to_ascii_uppercase();
        let remainder = endpoint.strip_prefix('R').ok_or(FormulaError::Ref)?;
        let separator = remainder.find('C').ok_or(FormulaError::Ref)?;
        let row = r1c1_axis(&remainder[..separator], origin.0, SPILL_MAX_ROWS)?;
        let column = r1c1_axis(&remainder[separator + 1..], origin.1, SPILL_MAX_COLS)?;
        write_column_letters(column, &mut output);
        output.push_str(&(row + 1).to_string());
    }
    Ok(output)
}

fn r1c1_axis(text: &str, origin: u32, limit: usize) -> Result<u32, FormulaError> {
    let coordinate = if text.is_empty() {
        i64::from(origin)
    } else if let Some(relative) = text
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
    {
        let offset = relative.parse::<i64>().map_err(|_| FormulaError::Ref)?;
        i64::from(origin)
            .checked_add(offset)
            .ok_or(FormulaError::Ref)?
    } else {
        let position = text.parse::<i64>().map_err(|_| FormulaError::Ref)?;
        position.checked_sub(1).ok_or(FormulaError::Ref)?
    };
    if coordinate < 0 || coordinate >= limit as i64 {
        return Err(FormulaError::Ref);
    }
    Ok(coordinate as u32)
}

impl CellStore {
    /// `OFFSET`, `INDIRECT`, the reference operators, `AREAS`, `CHOOSE`,
    /// `ROW(S)`, `COLUMN(S)` and `ADDRESS`. See `eval_func_family` for why
    /// families live in out-of-line `*_family` handlers.
    #[inline(never)]
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
    )]
    pub(super) fn eval_reference_family(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        match func {
            Func::Offset | Func::Indirect | Func::RangeOp | Func::TrimRef(_) => {
                self.eval_runtime_reference(func, arguments, at, pass)
            }
            Func::AnchorArray => {
                let reference = self.read_spill_reference(arguments, at, pass);
                match range_from_ast(&reference, self.name_scope(sheet)) {
                    Some(range) if is_single_cell(range) => {
                        self.eval_ast(&reference_ast(range), sheet, pass, depth + 1)
                    }
                    Some(_) => Value::Error(FormulaError::Value),
                    None => Value::Error(FormulaError::Ref),
                }
            }
            Func::Intersect => self.eval_intersection(arguments, sheet, pass, depth),
            Func::Single => self.eval_implicit_intersection(arguments, sheet, pass, depth),
            Func::Areas => self.eval_areas(arguments, sheet, pass, depth),
            Func::Choose => self
                .eval_choose(arguments, at, pass)
                .unwrap_or_else(Value::Error),
            Func::Row | Func::Column => self
                .eval_coordinate(func == Func::Row, arguments, at, pass)
                .unwrap_or_else(Value::Error),
            Func::Rows | Func::Columns => self
                .eval_extent(func == Func::Rows, arguments, at, pass)
                .unwrap_or_else(Value::Error),
            Func::Address => self
                .eval_address(arguments, at, pass)
                .unwrap_or_else(Value::Error),
            // UNION lands here too: a union has several areas, and a value
            // position takes one.
            _ => Value::Error(FormulaError::Value),
        }
    }

    /// CHOOSE(index, value, ...): the chosen argument, the first cell of a
    /// chosen range or array.
    fn eval_choose(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if arguments.len() < 2 {
            return Err(FormulaError::Value);
        }
        let index_value = self.eval_ast(&arguments[0], sheet, pass, depth + 1);
        let position = positive_index(&index_value)?;
        let selected = arguments.get(position + 1).ok_or(FormulaError::Value)?;
        if range_from_ast(selected, self.name_scope(sheet)).is_some() {
            return Ok(self
                .stored_matrix_arg(selected, sheet, pass, depth + 1)?
                .into_first());
        }
        if let Some(result) = self.eval_dynamic_array(selected, sheet, pass, depth + 1) {
            return result.map(EvalMatrix::into_first);
        }
        Ok(self.eval_ast(selected, sheet, pass, depth + 1))
    }

    /// ROWS or COLUMNS(array). A reference has its size without its cells, which keeps `ROWS(A:A)` at
    /// 1048576 instead of the used rows. One value has one row, but an empty value has no size.
    fn eval_extent(
        &self,
        is_rows: bool,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let [argument] = arguments else {
            return Err(FormulaError::Value);
        };
        let size = match self.eval_argument(argument, at.deeper(), pass) {
            Argument::Reference(Reference::Range(range)) => {
                if self.sheets.get(range.sheet.index()).is_none() {
                    return Err(FormulaError::Ref);
                }
                Extent {
                    rows: usize_from_u32(range.row_end - range.row_start) + 1,
                    columns: usize_from_u32(range.col_end - range.col_start) + 1,
                }
            }
            Argument::Reference(Reference::Union(_)) => return Err(FormulaError::Ref),
            Argument::References(list) => list.size(),
            Argument::Array(matrix) => matrix.cells().size(),
            Argument::Value(Value::Error(error)) => return Err(error),
            Argument::Value(Value::Blank) => return Err(FormulaError::Value),
            Argument::Value(_) => Extent::CELL,
        };
        let count = if is_rows { size.rows } else { size.columns };
        Ok(Value::number(count as f64))
    }

    /// `ADDRESS(row, column, [abs_num], [a1], [sheet_text])`.
    fn eval_address(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if !(2..=5).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let scalar =
            |ast: &Ast, pass: &mut EvalPass<'_>| self.eval_ast(ast, sheet, pass, depth + 1);
        let index = |ast: &Ast, pass: &mut EvalPass<'_>| {
            let position = position_from(&scalar(ast, pass))?;
            usize::try_from(position - 1).map_err(|_| FormulaError::Value)
        };
        let row = index(&arguments[0], pass)?;
        let column = index(&arguments[1], pass)?;
        let abs = match optional_ast(arguments, 2) {
            Some(ast) => match position_from(&scalar(ast, pass))? {
                value @ 1..=4 => value,
                _ => return Err(FormulaError::Value),
            },
            None => 1,
        };
        let a1 = match optional_ast(arguments, 3) {
            Some(ast) => bool_from_value(&scalar(ast, pass))?,
            None => true,
        };
        let sheet_name = match optional_ast(arguments, 4) {
            Some(ast) => Some(text_from_value(&scalar(ast, pass))?.into_owned()),
            None => None,
        };
        Ok(Value::text(address_text(
            row,
            column,
            abs,
            a1,
            sheet_name.as_deref(),
        )?))
    }
}

/// The first and last row, or column, of a range.
type Span = (u32, u32);

/// OFFSET's rows (or columns), from those of its base. A negative size runs up
/// or left from the shifted first one, and a size between -1 and 1 takes two.
fn offset_span(
    (first, last): Span,
    shift: Option<f64>,
    size: Option<f64>,
    limit: usize,
) -> Result<Span, FormulaError> {
    let start = f64::from(first) + shift.unwrap_or(0.0).trunc();
    let end = match size {
        None => start + f64::from(last - first),
        Some(0.0) => return Err(FormulaError::Ref),
        Some(cells) => start + cells.trunc() - cells.signum(),
    };
    let (low, high) = (start.min(end), start.max(end));
    if low < 0.0 || high >= limit as f64 {
        return Err(FormulaError::Ref);
    }
    Ok((low as u32, high as u32))
}
