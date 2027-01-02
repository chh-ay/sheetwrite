//! LET names resolved to slots when a formula is entered, and the slot frame a pass keeps for their
//! values. A LET whose bindings are all plain scalar computations has its uses rewritten in place
//! to [`Ast::LetName`], which keeps the name, so the formula writes back unchanged. The first use
//! evaluates the binding and keeps the value in the slot, instead of copying the binding into each
//! use as the expansion does. A scalar binding is never a range, a reference or an array, so every
//! shape check gives the same answer on both paths.

use std::ptr;
use std::rc::Rc;

use crate::calc::{value_args, Ast, Func};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

use super::argument::{can_be_reference, Argument, Reference};
use super::array::ArrayResult;
use super::matrix::{range_from_ast, EvalMatrix};
use super::reference::ast_contains_runtime_ref;
use super::reference_list::ReferenceList;
use super::{ast_produces_array, expand_let_ast, valid_let_name, EvalAt, EvalPass};

/// Each outermost LET numbers its slots from zero in tree order, nested LETs included.
pub(crate) fn resolve_let_names(ast: &mut Ast, names: NameScope<'_>) {
    resolve_lets(ast, names, true);
}

/// `is_whole` for the whole formula, whose result a cell takes as a value.
fn resolve_lets(ast: &mut Ast, names: NameScope<'_>, is_whole: bool) {
    #[cfg(test)]
    if !RESOLVE_LET_NAMES.with(std::cell::Cell::get) {
        return;
    }

    if let Ast::Func(Func::Let, arguments, _) = ast {
        if let_resolvable(arguments, names, is_whole) {
            let mut bindings = Vec::new();
            let mut next = 0;
            resolve_scope(arguments, &mut bindings, &mut next);
        }
        return;
    }
    ast.fold_children_mut(&mut |child| {
        resolve_lets(child, names, false);
        false
    });
}

#[cfg(test)]
thread_local! {
    /// Tests turn it off to compare with the expanding path.
    pub(crate) static RESOLVE_LET_NAMES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether every LET in `args` can read its bindings through slots: its expansion succeeds, so its
/// limits hold; every binding is a scalar computation; nothing resolves references at run time
/// (`OFFSET`, `INDIRECT`) or calls an analysis function, `LAMBDA` included; and no use tells a cell
/// from its value, because a slot holds a value.
fn let_resolvable(arguments: &[Ast], names: NameScope<'_>, as_value: bool) -> bool {
    expand_let_ast(arguments).is_ok()
        && arguments
            .iter()
            .all(|argument| !ast_contains_runtime_ref(argument, names))
        && lets_have_scalar_bindings(arguments, names)
        && match let_reads(arguments, &[], names) {
            Reads::Cells => false,
            Reads::ValuesIfTaken => as_value,
            Reads::Values => true,
        }
}

/// What an expression does with the names in it that may be cells, such as `x` in
/// `LET(x,IF(A1>0,B1,C1),x*2)`. Each case allows more than the one before.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reads {
    /// A use tells the cell from its value, as `ROW(x)` and `COUNTA(x)` do.
    Cells,
    /// It hands a name on, as `IF(A1>0,x,1)` does, so what takes the result decides.
    ValuesIfTaken,
    Values,
}

impl Reads {
    /// For an expression that stands where only its value counts.
    const fn taken(self) -> Self {
        match self {
            Self::Cells => Self::Cells,
            Self::ValuesIfTaken | Self::Values => Self::Values,
        }
    }

    /// For an expression that stands where a cell differs from its value.
    const fn told_apart(self) -> Self {
        match self {
            Self::Cells | Self::ValuesIfTaken => Self::Cells,
            Self::Values => Self::Values,
        }
    }
}

/// `enclosing` has the names of the LETs around that may be cells.
fn let_reads(arguments: &[Ast], enclosing: &[&str], names: NameScope<'_>) -> Reads {
    let mut cells = enclosing.to_vec();
    let (pairs, result) = arguments.as_chunks::<2>();
    for [name, expression] in pairs {
        let bound = reads(expression, &cells, names);
        if bound == Reads::Cells {
            return Reads::Cells;
        }

        let may_be_cell = bound == Reads::ValuesIfTaken || can_be_reference(expression, names);
        if let (true, Ast::Name(text)) = (may_be_cell, name) {
            cells.push(text);
        }
    }
    result
        .iter()
        .map(|expression| reads(expression, &cells, names))
        .min()
        .unwrap_or(Reads::Values)
}

/// Visits each node once: asking twice would double the time with every LET inside a LET.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node takes the values of its children"
)]
fn reads(ast: &Ast, cells: &[&str], names: NameScope<'_>) -> Reads {
    match ast {
        Ast::Name(used)
            if cells
                .iter()
                .any(|cell| sheetwrite_base::same_local_name(cell, used)) =>
        {
            Reads::ValuesIfTaken
        }
        Ast::Func(Func::Let, arguments, _) => let_reads(arguments, cells, names),
        Ast::Func(func, arguments, _) => arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| {
                let found = reads(argument, cells, names);
                match func {
                    Func::If if index > 0 => found,
                    Func::Ifs | Func::Switch | Func::Choose => found,
                    Func::If | Func::IfError | Func::IfNa => found.taken(),
                    other if value_args(*other).takes(index) => found.taken(),
                    _ => found.told_apart(),
                }
            })
            .min()
            .unwrap_or(Reads::Values),
        _ if ast.any_child(&mut |child| reads(child, cells, names) == Reads::Cells) => Reads::Cells,
        _ => Reads::Values,
    }
}

/// Whether every binding is scalar and nothing outside the core function set is called.
fn lets_have_scalar_bindings(arguments: &[Ast], names: NameScope<'_>) -> bool {
    let last = arguments.len().saturating_sub(1);
    arguments[..last].chunks(2).all(|pair| {
        pair.get(1)
            .is_some_and(|binding| scalar_binding(binding, names))
    }) && arguments
        .get(last)
        .is_some_and(|result| nested_lets_scalar(result, names))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node holds no LET"
)]
fn nested_lets_scalar(ast: &Ast, names: NameScope<'_>) -> bool {
    let nested = |child: &Ast| nested_lets_scalar(child, names);
    match ast {
        Ast::Func(Func::Let, arguments, _) => lets_have_scalar_bindings(arguments, names),
        Ast::Func(Func::Analysis(_), ..) | Ast::UnknownFunc(_) | Ast::Lambda(_) => false,
        Ast::Func(_, arguments, _) => arguments.iter().all(nested),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => nested(left) && nested(right),
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => nested(inner),
        Ast::Chain(chain, _) => chain.operands().all(nested),
        _ => true,
    }
}

/// A scalar binding is a constant, another binding's name, a call with a scalar result, or an
/// operator over those and single cells. A bare cell is not one, because a function reads it as a
/// one-cell range.
pub(crate) fn scalar_binding(expression: &Ast, names: NameScope<'_>) -> bool {
    match expression {
        Ast::Num(_) | Ast::Str(_) | Ast::Bool(_) | Ast::Error(_) | Ast::Name(_) => true,
        Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..) => scalar_operand(expression, names),
        Ast::Func(..) => call_has_scalar_result(expression, names),
        Ast::Missing
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::Detached(_)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::UnknownFunc(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => false,
    }
}

fn scalar_operand(ast: &Ast, names: NameScope<'_>) -> bool {
    match ast {
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Name(_)
        | Ast::Cell(..)
        | Ast::AbsCell(..) => true,
        Ast::Detached(reference) => matches!(reference.target, Ast::Cell(..)),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            scalar_operand(left, names) && scalar_operand(right, names)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
            scalar_operand(inner, names)
        }
        Ast::Chain(chain, _) => chain
            .operands()
            .all(|operand| scalar_operand(operand, names)),
        Ast::Func(..) => call_has_scalar_result(ast, names),
        Ast::Missing
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::UnknownFunc(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => false,
    }
}

/// Whether `call` is a scalar to every shape check, so a name bound to it reads like the call
/// itself: no call that can give several cells or that shape checks see through, none that produces
/// an array, no analysis function, and no argument with a LET that cannot resolve.
fn call_has_scalar_result(call: &Ast, names: NameScope<'_>) -> bool {
    let Ast::Func(func, arguments, _) = call else {
        return false;
    };
    if matches!(
        func,
        Func::Analysis(_)
            | Func::Intersect
            | Func::Union
            | Func::Index
            | Func::Choose
            | Func::Offset
            | Func::Indirect
            | Func::RangeOp
            | Func::TrimRef(_)
            | Func::AnchorArray
            | Func::Let
    ) {
        return false;
    }
    !ast_produces_array(call, super::Shapes::top(names))
        && arguments
            .iter()
            .all(|argument| nested_lets_scalar(argument, names))
}

type Binding = (String, u32);

/// Each binding's expression sees the bindings before it, the result expression all of them.
fn resolve_scope(arguments: &mut [Ast], bindings: &mut Vec<Binding>, next: &mut u32) {
    let outer = bindings.len();
    let (pairs, result) = arguments.as_chunks_mut::<2>();
    for [name, expression] in pairs {
        // The names of a LET in a binding that nothing uses are not checked.
        // That LET is never evaluated.
        let Ast::Name(text) = name else {
            continue;
        };
        if !valid_let_name(text) {
            continue;
        }

        // Numbered before the LETs inside its expression, because slot zero
        // marks the outermost LET.
        let slot = *next;
        *next += 1;
        resolve_uses(expression, bindings, next);
        bindings.push((text.to_string(), slot));
        *name = Ast::LetName {
            slot,
            name: std::mem::take(text),
        };
    }
    for expression in result {
        resolve_uses(expression, bindings, next);
    }
    bindings.truncate(outer);
}

fn resolve_uses(ast: &mut Ast, bindings: &mut Vec<Binding>, next: &mut u32) {
    if let Ast::Name(name) = ast {
        if let Some(&(_, slot)) = bindings
            .iter()
            .rev()
            .find(|(binding, _)| sheetwrite_base::same_local_name(binding, name))
        {
            *ast = Ast::LetName {
                slot,
                name: std::mem::take(name),
            };
        }
        return;
    }
    if let Ast::Func(Func::Let, arguments, _) = ast {
        resolve_scope(arguments, bindings, next);
        return;
    }
    ast.fold_children_mut(&mut |child| {
        resolve_uses(child, bindings, next);
        false
    });
}

/// One LAMBDA call of a pass; the default is no call. A LET inside a LAMBDA
/// has other values in each call.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CallId(u32);

impl CallId {
    pub(crate) const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// The values of the LET slots of one pass, and the binding expression each
/// resolved slot reads.
///
/// Expanded and resolved LETs each address their slots from a base, which the
/// next LET sets above the slots in use and restores when it ends.
///
/// # Safety of the binding references
///
/// `bindings` holds raw pointers to binding expressions inside the tree of
/// the formula being evaluated. They are sound because:
/// - a pointer is stored only while the LET that owns the expression is being
///   evaluated, and that evaluation borrows the formula's tree;
/// - evaluation borrows the whole store immutably, so no formula tree can be
///   changed or dropped while a pointer into it exists;
/// - [`LetFrame::close_resolved`] drops the pointers of a formula's LETs when
///   its outermost resolved LET ends, and the pass clears the frame at its
///   end by dropping it, so no pointer outlives the evaluation that stored it;
/// - only [`LetFrame::binding`] reads them, for a slot of the formula being
///   evaluated.
#[derive(Default)]
pub(crate) struct LetFrame {
    values: Vec<Option<EvalResult>>,
    bindings: Vec<*const Ast>,
    /// Where the resolved slots of the formula being evaluated start, once
    /// its outermost resolved LET has opened them.
    resolved_base: Option<usize>,
    expanded: Vec<KeptBinding>,
    expanded_base: usize,
    /// Slots of calls that wait for a recursive call to end.
    waiting: Vec<(usize, KeptBinding)>,
}

type SharedArray = FormulaResult<Rc<EvalMatrix>>;

/// What an expanded LET binding evaluated to in the call `owner`.
#[derive(Default)]
pub(crate) struct KeptBinding {
    owner: CallId,
    kept: Kept,
}

enum Kept {
    /// The name gives cells, such as `IF(A1>0,B1,C1)`; every use reads them.
    Cells(Reference),
    References(ReferenceList),
    /// The forms of the result that uses asked for so far.
    Result {
        scalar: Option<EvalResult>,
        array: Option<SharedArray>,
    },
}

impl Default for Kept {
    fn default() -> Self {
        Self::Result {
            scalar: None,
            array: None,
        }
    }
}

impl KeptBinding {
    fn scalar(&self) -> Option<EvalResult> {
        match &self.kept {
            Kept::Result { scalar, .. } => scalar.clone(),
            Kept::Cells(_) | Kept::References(_) => None,
        }
    }

    fn array(&self) -> Option<SharedArray> {
        match &self.kept {
            Kept::Result { array, .. } => array.clone(),
            Kept::Cells(_) | Kept::References(_) => None,
        }
    }

    /// What [`CellStore::eval_let_argument`] kept.
    fn argument(&self) -> Option<Argument> {
        match &self.kept {
            Kept::Cells(reference) => return Some(Argument::Reference(reference.clone())),
            Kept::References(list) => return Some(Argument::References(list.clone())),
            Kept::Result { .. } => {}
        }

        Some(match self.array()? {
            Err(error) => Argument::error(error),
            Ok(array) if array.is_one_value() => Argument::Value(array.value(0, 0)),
            Ok(array) => Argument::Array(EvalMatrix::unshared(array)),
        })
    }

    fn keep_scalar(&mut self, value: EvalResult) {
        if let Kept::Result { scalar, .. } = &mut self.kept {
            *scalar = Some(value);
        }
    }

    fn keep_array(&mut self, shared: SharedArray) {
        if let Kept::Result { array, .. } = &mut self.kept {
            *array = Some(shared);
        }
    }
}

pub(crate) enum ResolvedScope {
    Outermost {
        /// The resolved base of the formula that was being evaluated.
        enclosing: Option<usize>,
    },
    Nested,
}

impl LetFrame {
    /// Returns the enclosing expanded LET's base for
    /// [`LetFrame::close_expanded`].
    pub(crate) fn open_expanded(&mut self, slots: u32) -> usize {
        let base = self.expanded.len();
        self.expanded
            .resize_with(base + usize_from_u32(slots), KeptBinding::default);
        self.move_expanded_base(base)
    }

    pub(crate) fn close_expanded(&mut self, enclosing: usize) {
        let base = self.move_expanded_base(enclosing);
        self.expanded.truncate(base);
        self.waiting.retain(|&(index, _)| index < base);
    }

    /// Reads the slots of another expanded LET, as a LAMBDA's body reads those
    /// of the LET that wrote it. Returns the base until now.
    pub(crate) const fn move_expanded_base(&mut self, base: usize) -> usize {
        std::mem::replace(&mut self.expanded_base, base)
    }

    pub(crate) const fn expanded_base(&self) -> usize {
        self.expanded_base
    }

    pub(crate) fn kept(&self, slot: u32, owner: CallId) -> Option<&KeptBinding> {
        let index = self.expanded_base + usize_from_u32(slot);
        let current = self.expanded.get(index)?;
        if current.owner == owner {
            return Some(current);
        }
        self.waiting
            .iter()
            .rev()
            .find(|(waiting, kept)| *waiting == index && kept.owner == owner)
            .map(|(_, kept)| kept)
    }

    /// The binding of `slot` in the call `owner`, to keep a value in.
    pub(crate) fn kept_mut(
        &mut self,
        slot: u32,
        owner: CallId,
        is_running: impl Fn(CallId) -> bool,
    ) -> Option<&mut KeptBinding> {
        let index = self.expanded_base + usize_from_u32(slot);
        if let Some(position) = self
            .waiting
            .iter()
            .rposition(|(waiting, kept)| *waiting == index && kept.owner == owner)
        {
            return Some(&mut self.waiting[position].1);
        }

        let current = self.expanded.get_mut(index)?;
        if current.owner == owner {
            return Some(current);
        }

        let other = std::mem::replace(
            current,
            KeptBinding {
                owner,
                ..KeptBinding::default()
            },
        );
        if is_running(other.owner) {
            while self
                .waiting
                .pop_if(|(_, kept)| !is_running(kept.owner))
                .is_some()
            {}
            self.waiting.push((index, other));
        }

        Some(current)
    }

    /// Only a formula's outermost resolved LET numbers its first binding zero; it opens slots above
    /// any in use. A nested LET's slots follow its enclosing LET's, so it shares the open ones.
    /// Returns what [`LetFrame::close_resolved`] restores.
    pub(crate) const fn open_resolved(&mut self, first_slot: u32) -> ResolvedScope {
        if first_slot != 0 {
            return ResolvedScope::Nested;
        }
        let enclosing = self.resolved_base.replace(self.values.len());
        ResolvedScope::Outermost { enclosing }
    }

    pub(crate) fn close_resolved(&mut self, scope: ResolvedScope) {
        let ResolvedScope::Outermost { enclosing } = scope else {
            return;
        };
        if let Some(base) = std::mem::replace(&mut self.resolved_base, enclosing) {
            self.truncate(base);
        }
    }

    pub(crate) fn bind(&mut self, slot: u32, expression: &Ast) {
        // Outside its outermost LET, a nested one's names give `#NAME?`.
        let Some(base) = self.resolved_base else {
            return;
        };
        let index = base + usize_from_u32(slot);
        if self.values.len() <= index {
            self.values.resize(index + 1, None);
            self.bindings.resize(index + 1, ptr::null());
        }
        self.values[index] = None;
        self.bindings[index] = expression;
    }

    pub(crate) fn resolved_value(&self, slot: u32) -> Option<EvalResult> {
        let index = self.resolved_base? + usize_from_u32(slot);
        self.values.get(index).cloned().flatten()
    }

    /// Keeps the value of the expression that [`Self::binding`] gave for `slot`.
    pub(crate) fn remember_resolved(&mut self, slot: u32, value: EvalResult) {
        let base = self
            .resolved_base
            .expect("the LET that bound this slot is still being evaluated");
        self.values[base + usize_from_u32(slot)] = Some(value);
    }

    /// The binding expression of resolved `slot`.
    ///
    /// # Safety
    ///
    /// The caller must use the reference only while the LET that bound `slot`
    /// is being evaluated; see the type's safety notes.
    #[expect(
        unsafe_code,
        reason = "the pass-wide LET frame outlives each formula's borrow of its tree, so it keeps raw pointers to binding expressions, not references; see the type's safety notes"
    )]
    pub(crate) unsafe fn binding<'tree>(&self, slot: u32) -> Option<&'tree Ast> {
        let index = self.resolved_base? + usize_from_u32(slot);
        let pointer = *self.bindings.get(index)?;
        // SAFETY: a non-null pointer points into the tree of the formula
        // being evaluated, which the caller keeps borrowed (type notes).
        unsafe { pointer.as_ref() }
    }

    fn truncate(&mut self, length: usize) {
        self.values.truncate(length);
        self.bindings.truncate(length);
    }
}

impl CellStore {
    #[inline(never)]
    pub(super) fn eval_let_family(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let Some((result, bindings)) = arguments.split_last() else {
            return Value::Error(FormulaError::Value);
        };
        let first_slot = match bindings.first() {
            Some(Ast::LetName { slot, .. }) => *slot,
            _ => return Value::Error(FormulaError::Value),
        };
        let frame = pass.results.let_frame_mut();
        let opened = frame.open_resolved(first_slot);
        for pair in bindings.chunks(2) {
            if let [Ast::LetName { slot, .. }, expression] = pair {
                frame.bind(*slot, expression);
            }
        }
        let value = self.eval_ast(result, sheet, pass, depth + 1);
        pass.results.let_frame_mut().close_resolved(opened);
        value
    }

    #[inline(never)]
    pub(super) fn eval_let_name_family(
        &self,
        slot: u32,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let Some(frame) = pass.results.let_frame() else {
            return Value::Error(FormulaError::Name);
        };
        if let Some(value) = frame.resolved_value(slot) {
            return value;
        }
        // SAFETY: a resolved name occurs only inside its LET, which binds the
        // slot before evaluating anything in it and is still being evaluated.
        #[expect(unsafe_code, reason = "calls `LetFrame::binding`; see its reason")]
        let Some(expression) = (unsafe { frame.binding(slot) }) else {
            return Value::Error(FormulaError::Name);
        };
        let value = self.eval_ast(expression, sheet, pass, depth);
        pass.results
            .let_frame_mut()
            .remember_resolved(slot, value.clone());
        value
    }

    pub(super) fn eval_expanded_name(
        &self,
        name: LetUse<'_>,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let owner = pass.results.let_owner(name.lambdas);
        let known = pass
            .results
            .let_frame()
            .and_then(|frame| frame.kept(name.slot, owner)?.scalar());
        if let Some(value) = known {
            return value;
        }
        if self.may_choose_reference(name.expression, sheet) {
            let at = EvalAt::new(sheet, depth);
            let argument = self.eval_let_argument(name, at, pass);
            return self
                .argument_matrix(argument, at, pass)
                .map_or_else(Value::Error, EvalMatrix::into_first);
        }

        let value = self.eval_ast(name.expression, sheet, pass, depth);
        if let Some(kept) = pass.results.kept_let_binding_mut(name.slot, owner) {
            kept.keep_scalar(value.clone());
        }
        value
    }

    /// Every use of a binding shares its array, so a volatile one is drawn
    /// once: `LET(r,RANDARRAY(9),SUM(r)-SUM(r))` is 0.
    pub(super) fn eval_let_slot_array<T: ArrayResult>(
        &self,
        name: LetUse<'_>,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<T, FormulaError>> {
        if self.reads_values_in_place(name.expression, sheet) {
            return self.eval_array(name.expression, sheet, pass, depth);
        }
        let shared = self.shared_let_array_family(name, sheet, pass, depth)?;
        Some(shared.and_then(T::shared))
    }

    /// The name as an argument. The first use, whichever it is, decides which cells or
    /// result it gives to all of them: `LET(x,IF(TRUE,RAND(),A1:A3),SUM(x)-x)` is 0.
    pub(super) fn eval_let_argument(
        &self,
        name: LetUse<'_>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        let owner = pass.results.let_owner(name.lambdas);
        let known = pass
            .results
            .let_frame()
            .and_then(|frame| frame.kept(name.slot, owner)?.argument());
        if let Some(argument) = known {
            return argument;
        }

        let returned = self.eval_argument(name.expression, at.deeper(), pass);
        let Some(kept) = pass.results.kept_let_binding_mut(name.slot, owner) else {
            return returned;
        };
        match returned {
            Argument::Reference(reference) => {
                kept.kept = Kept::Cells(reference.clone());
                Argument::Reference(reference)
            }
            Argument::References(list) => {
                kept.kept = Kept::References(list.clone());
                Argument::References(list)
            }
            Argument::Array(array) => {
                let shared = Rc::new(array);
                kept.keep_array(Ok(Rc::clone(&shared)));
                Argument::Array(EvalMatrix::unshared(shared))
            }
            Argument::Value(value) => {
                kept.keep_array(shared_value(value.clone()));
                Argument::Value(value)
            }
        }
    }

    /// Whether only the calculation tells if `expression` gives cells or a result.
    fn may_choose_reference(&self, expression: &Ast, sheet: SheetHandle) -> bool {
        let names = self.name_scope(sheet);
        range_from_ast(expression, names).is_none() && can_be_reference(expression, names)
    }

    /// Whether evaluating `expression` again costs no more than sharing it.
    fn reads_values_in_place(&self, expression: &Ast, sheet: SheetHandle) -> bool {
        matches!(
            expression,
            Ast::LetSlot { .. } | Ast::Array(_) | Ast::Parameter { .. }
        ) || range_from_ast(expression, self.name_scope(sheet)).is_some()
    }

    /// Apart from the generic dispatch, so that each result form does not
    /// carry a copy of it.
    #[inline(never)]
    fn shared_let_array_family(
        &self,
        name: LetUse<'_>,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<SharedArray> {
        let owner = pass.results.let_owner(name.lambdas);
        let known = pass
            .results
            .let_frame()
            .and_then(|frame| frame.kept(name.slot, owner)?.array());
        if let Some(array) = known {
            return Some(array);
        }
        if self.may_choose_reference(name.expression, sheet) {
            let at = EvalAt::new(sheet, depth);
            return Some(match self.eval_let_argument(name, at, pass) {
                Argument::Value(value) => shared_value(value),
                several @ (Argument::Array(_)
                | Argument::Reference(_)
                | Argument::References(_)) => self.argument_matrix(several, at, pass).map(Rc::new),
            });
        }

        let array = self
            .eval_array::<EvalMatrix>(name.expression, sheet, pass, depth)?
            .map(Rc::new);
        if let Some(kept) = pass.results.kept_let_binding_mut(name.slot, owner) {
            kept.keep_array(array.clone());
        }
        Some(array)
    }
}

fn shared_value(value: Value) -> SharedArray {
    match value {
        Value::Error(error) => Err(error),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
            Ok(Rc::new(EvalMatrix::one_value(value)))
        }
    }
}

/// One use of a binding in an expanded tree, [`Ast::LetSlot`].
#[derive(Clone, Copy)]
pub(super) struct LetUse<'a> {
    pub(super) slot: u32,
    pub(super) lambdas: u16,
    pub(super) expression: &'a Ast,
}

#[cfg(test)]
mod tests {
    use super::{let_resolvable, RESOLVE_LET_NAMES};
    use crate::calc::{parse, Ast, Func};
    use crate::sheet_handle::SheetHandle;
    use crate::store::CellStore;

    fn let_args(source: &str) -> Vec<Ast> {
        match parse(source) {
            Ok(Ast::Func(Func::Let, arguments, _)) => arguments.into_vec(),
            other => panic!("{source} is not a LET: {other:?}"),
        }
    }

    #[test]
    fn only_lets_with_scalar_bindings_within_the_limits_resolve() {
        let store = CellStore::new();
        let names = store.name_scope(SheetHandle::from_raw(0));
        for source in [
            "=LET(x,1,x+1)",
            "=LET(x,A1*$C$1,y,x+1,z,y*x,x+y+z)",
            "=LET(x,2,LET(y,3,x*y))",
            "=LET(x,1/0,x+1)",
            "=LET(v,XLOOKUP(2,A1:A3,A1:A3),v*10)",
            "=LET(x,IF(A1>1,A2,A3),x*2+ROUND(x,1))",
            "=LET(x,IF(A1>1,A2,A3),y,IF(x>5,x,0),y+1)",
            "=LET(x,IF(A1>1,A2,A3),x)",
            "=LET(x,1,x,2,x+10)",
            "=LET(x,2,SUM(A1:A3)*x)",
            "=LET(s,SUM(A1:A3),r,ROUND(s/7,2),s+r)",
            "=LET(x,SUM(A1:A3),LET(y,ROUND(x/7,3),x+y))",
        ] {
            assert!(let_resolvable(&let_args(source), names, true), "{source}");
        }
        for source in [
            "=LET(x,A1:A3,SUM(x))",
            "=LET(x,A1,x+1)",
            "=LET(x,XLOOKUP(2,A1:A3,A1:A3),ROW(x))",
            "=LET(x,IF(A1>1,A2,A3),x+SUM(x))",
            "=LET(x,IF(A1>1,A2,A3),y,IF(x>5,x,0),COUNTA(y))",
            "=LET(x,SEQUENCE(3),x)",
            "=LET(x,2,LET(y,A1:A3,SUM(y)*x))",
            "=LET(x,1,OFFSET(A1,1,1)+x)",
        ] {
            assert!(!let_resolvable(&let_args(source), names, true), "{source}");
        }
    }

    #[test]
    fn lets_inside_one_another_are_entered_at_once() {
        // A formula has at most 64 levels of functions.
        for (levels, open, close) in [
            (40, "", ""),
            (30, "SUM(", ")"),
            (30, "ROUND(", ",1)"),
            (30, "IF(TRUE,", ",B2)"),
        ] {
            let mut formula = "IF(A1>0,B1,C1)".to_owned();
            for level in 0..levels {
                formula = format!("LET(n{level}x,{open}{formula}{close},n{level}x*1)");
            }

            let mut store = CellStore::new();
            let sheet = store.add_sheet(4, 4);
            store.set_number(sheet, 0, 0, 1.0, 0);
            store.set_number(sheet, 0, 1, 7.0, 0);
            store.set_formula(sheet, 3, 3, &format!("={formula}"), 0);
            store.commit_sources();
            assert_eq!(store.get_cell(sheet, 3, 3).num(), 7.0, "{open}…{close}");
        }
    }

    /// LET formulas over cells that hold numbers, text, an error and
    /// formulas that use LET themselves.
    const FORMULAS: &[&str] = &[
        "=LET(x,1,x+1)",
        "=LET(x,1,y,x+1,x+y)",
        "=LET(x,A1*$C$1,x+x+x)",
        "=LET(x,A1*$C$1,y,x+1,z,y*x,x+y+z)",
        "=LET(x,2,LET(x,3,x*2))",
        "=LET(x,2,LET(x,3,x)+x)",
        "=LET(x,2,LET(y,3,x*y))",
        "=LET(a,SUM(LET(b,1,b)),a+a)",
        "=LET(x,1,LET(x,x+1,x))+x",
        "=LET(x,x+1,x)+x",
        "=LET(x,2,y,1/0,x+y)",
        "=LET(x,1/0,5)",
        "=LET(x,1/0,x+1)",
        "=LET(x,1,x,2,x+10)",
        "=LET(x,B1&\" \"&B2,LEN(x)+LEN(x))",
        "=LET(x,B1>B2,IF(x,1,2))",
        "=LET(x,A2*2,y,x/0,IFERROR(y,x))",
        "=LET(x,C3+1,x*2)",
        "=LET(x,2,y,x*3,SUM(A1:A3)*y)",
        "=LET(total,A1+A2+A3,total*total)",
        "=LET(s,SUM(A1:A3),a,AVERAGE(A1:A3),c,COUNTIF(A1:A3,\">1\"),s*a+c)",
        "=LET(r,ROUND(A2/3,2),m,MOD(A3,2),r+m)",
        "=LET(x,A1*2,y,ROUND(x/3,2),z,MAX(x,y),x+y+z)",
        "=LET(x,ROUND(A1,0)*2+LEN(B2),x*x)",
        "=LET(x,SUM(A1:A3),LET(y,ROUND(x/7,3),x+y))",
        // Lookups: one cell, a whole row, and the classic lookups.
        "=LET(v,XLOOKUP(2,A1:A3,A1:A3),v*10)",
        "=LET(v,XLOOKUP(2,A1:A3,A1:C3),v)",
        "=LET(v,XLOOKUP(2,A1:A3,A1:C3),SUM(v))",
        "=LET(v,VLOOKUP(3,A1:C3,1,FALSE),m,MATCH(2,A1:A3,0),v+m)",
        "=LET(c,IF(A1>1,A2,A3),e,IFERROR(1/0,7),c+e)",
        "=LET(c,IF(A1>1,A2,E5),d,IF(c>5,c,E4),IFERROR(d,1)&ISBLANK(c)&LEN(d))",
        "=LET(c,IF(A1>1,A2,E5),c)",
        "=LET(n,LEN(B1),t,TEXT(A3,\"0.0\"),j,CONCAT(B1,B2),n&t&j)",
        // A volatile binding is evaluated once per evaluation of its LET.
        "=LET(r,RAND(),r-r)",
        "=LET(e,SQRT(-1),IFERROR(e,5)+ISERROR(e))",
        "=LET(e,1/0,n,ROUND(e,1),IFERROR(n,3))",
        // Bindings used where arrays are evaluated.
        "=LET(k,MAX(A1:A3),SUMPRODUCT((A1:A3<k)*A1:A3))",
        "=LET(k,MIN(A1:A3),FILTER(A1:A3,A1:A3>k))",
        "=LET(k,SUM(A1:A2),SEQUENCE(k))",
        "=LET(k,ROUND(A1,0),A1:A3*k)",
        "=LET(k,COUNT(A1:A3),INDEX(A1:A3,k))",
        "=LET(k,LEN(B1),ROWS(A1:A3)+k)",
    ];

    /// The cells D1:D3 of a small sheet that holds `formula` in D1, before
    /// and after an edit.
    fn evaluate(formula: &str, resolve: bool) -> Vec<String> {
        RESOLVE_LET_NAMES.with(|cell| cell.set(resolve));
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 5);
        for (row, value) in [1.0, 2.0, 3.0].into_iter().enumerate() {
            store.set_number(sheet, row, 0, value, 0);
        }
        store.set_string(sheet, 0, 1, "alpha", 0);
        store.set_string(sheet, 1, 1, "beta", 0);
        store.set_number(sheet, 0, 2, 2.0, 0);
        store.set_formula(sheet, 1, 2, "=LET(y,A1*10,y+1)", 0);
        store.set_formula(sheet, 2, 2, "=LET(z,C2*2,LET(w,z+1,w*z))", 0);
        store.set_formula(sheet, 0, 3, formula, 0);
        store.recompute(sheet);
        let mut seen = Vec::new();
        let mut read = |store: &CellStore| {
            for row in 0..3 {
                let cell = store.get_cell(sheet, row, 3);
                seen.push(format!(
                    "{}:{}:{:?}",
                    cell.kind(),
                    cell.num(),
                    cell.string()
                ));
            }
        };
        read(&store);
        store.set_number(sheet, 0, 0, 7.0, 0);
        store.set_number(sheet, 0, 2, 3.0, 0);
        store.recompute(sheet);
        read(&store);
        assert!(store
            .formula_results
            .as_ref()
            .is_none_or(|results| results.let_frame().is_none()));
        RESOLVE_LET_NAMES.with(|cell| cell.set(true));
        seen
    }

    #[test]
    fn resolved_and_expanded_lets_give_the_same_values() {
        for formula in FORMULAS {
            assert_eq!(
                evaluate(formula, true),
                evaluate(formula, false),
                "{formula}"
            );
        }
    }
}
