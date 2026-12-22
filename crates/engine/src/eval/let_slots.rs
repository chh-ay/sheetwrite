//! LET names resolved to slots when a formula is entered, and the slot frame
//! a pass keeps for their values.
//!
//! A LET whose bindings are all plain scalar computations has every use of a
//! binding name rewritten in place to [`Ast::LetName`]: the name stays, so the
//! formula writes back unchanged, and the slot says which binding it reads.
//! Evaluation then reads the original tree. A use evaluates its binding's
//! expression the first time and keeps the value in the slot; it never copies
//! the binding into the use, as the expansion of any other LET does.
//!
//! Every shape check (`range_from_ast`, array bounds and shapes) treats a
//! scalar binding's use as a scalar, which is what it sees through the
//! expansion too: such a binding is never a range, a reference or an array.
//! A function call qualifies only when no shape check looks inside it
//! ([`call_has_scalar_result`]). So results do not depend on which path a LET
//! takes.

use std::ptr;
use std::rc::Rc;

use crate::calc::{Ast, Func};
use crate::convert::usize_from_u32;
use crate::memory::MemoryOwnerStats;
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value};

use super::array::ArrayResult;
use super::matrix::range_from_ast;
use super::operators::Operand;
use super::past_end::PastEnd;
use super::reference::ast_contains_runtime_ref;
use super::shape::Extent;
use super::{ast_produces_array, expand_let_ast, valid_let_name, EvalPass};

/// Rewrites, in place, the uses of the bindings of every LET in `ast` that
/// [`let_resolvable`] accepts. Each outermost such LET numbers its slots from
/// zero in tree order, nested LETs included. The formula's defined names
/// are read through `names`.
pub(crate) fn resolve_let_names(ast: &mut Ast, names: NameScope<'_>) {
    #[cfg(test)]
    if !RESOLVE_LET_NAMES.with(std::cell::Cell::get) {
        return;
    }

    // A LET resolves its own nested LETs, or none of them when it is not
    // resolvable.
    if let Ast::Func(Func::Let, arguments, _) = ast {
        if let_resolvable(arguments, names) {
            let mut bindings = Vec::new();
            let mut next = 0;
            resolve_scope(arguments, &mut bindings, &mut next);
        }
        return;
    }
    ast.fold_children_mut(&mut |child| {
        resolve_let_names(child, names);
        false
    });
}

#[cfg(test)]
thread_local! {
    /// Tests turn resolution off to compare the resolved path with the
    /// expanding path on the same formulas.
    pub(crate) static RESOLVE_LET_NAMES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether the LET with `args`, and every LET inside it, can read its
/// bindings through slots:
/// - its expansion succeeds, so the binding count, name and expanded-size
///   limits are the expansion's own;
/// - every binding of every LET in it is a scalar computation
///   ([`scalar_binding`]);
/// - nothing in it resolves references at run time (`OFFSET`, `INDIRECT`),
///   and it calls no analysis function, `LAMBDA` included.
pub(crate) fn let_resolvable(arguments: &[Ast], names: NameScope<'_>) -> bool {
    expand_let_ast(arguments).is_ok()
        && arguments
            .iter()
            .all(|argument| !ast_contains_runtime_ref(argument, names))
        && lets_have_scalar_bindings(arguments, names)
}

/// Whether each LET call in `args` (the arguments of a LET) has only scalar
/// bindings, and nothing outside the core function set is called.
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

/// Whether a binding expression is a scalar computation: a constant, another
/// binding's name, a call with a scalar result ([`call_has_scalar_result`]),
/// or an operator over constants, single cells, names and such calls. A bare
/// cell is not one, because a function reads it as a one-cell range.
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
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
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
        | Ast::AbsCell(..)
        | Ast::SheetCell(..) => true,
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
        | Ast::SheetRange(..)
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

/// Whether `call` is a scalar to every shape check, so a
/// name bound to it reads like the call itself. Excluded:
/// - calls that can return a reference or that shape checks see through:
///   `INTERSECT`, `UNION`, `INDEX`, `CHOOSE`, `OFFSET`, `INDIRECT`,
///   `ANCHORARRAY` (spill references) and `LET`;
/// - calls that produce an array ([`ast_produces_array`]): the array
///   functions and anything over them;
/// - analysis functions, whose array hooks decide their shape;
/// - calls whose arguments hold a LET that cannot resolve.
fn call_has_scalar_result(call: &Ast, names: NameScope<'_>) -> bool {
    let Ast::Func(func, arguments, _) = call else {
        return false;
    };
    if matches!(func, Func::Analysis(_)) {
        return false;
    }
    if matches!(
        func,
        Func::Intersect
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

/// One visible binding while resolving: its name and slot.
type Binding = (String, u32);

/// Resolves the LET with `args`: each binding's expression sees the bindings
/// before it, the result expression sees all of them.
fn resolve_scope(arguments: &mut [Ast], bindings: &mut Vec<Binding>, next: &mut u32) {
    let outer = bindings.len();
    let last = arguments.len() - 1;
    for pair in arguments[..last].chunks_mut(2) {
        let [name, expression] = pair else {
            continue;
        };
        resolve_uses(expression, bindings, next);
        let Ast::Name(text) = name else {
            continue;
        };
        debug_assert!(
            valid_let_name(text),
            "LET names reach slot assignment only after validation"
        );
        let slot = *next;
        *next += 1;
        bindings.push((text.to_string(), slot));
        *name = Ast::LetName {
            slot,
            name: std::mem::take(text),
        };
    }
    resolve_uses(&mut arguments[last], bindings, next);
    bindings.truncate(outer);
}

fn resolve_uses(ast: &mut Ast, bindings: &mut Vec<Binding>, next: &mut u32) {
    if let Ast::Name(name) = ast {
        if let Some(&(_, slot)) = bindings
            .iter()
            .rev()
            .find(|(binding, _)| binding.eq_ignore_ascii_case(name))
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
    /// Where the slots of the expanded LET being evaluated start.
    expanded_base: usize,
    /// Slots of calls that wait for a recursive call to end.
    waiting: Vec<(usize, KeptBinding)>,
}

/// What an expanded LET binding evaluated to in the call `owner`.
#[derive(Default)]
pub(crate) struct KeptBinding {
    owner: CallId,
    pub(crate) scalar: Option<EvalResult>,
    pub(crate) array: Option<Result<SharedArray, FormulaError>>,
}

/// An array a LET binding evaluated to, shared by each use of the binding.
#[derive(Clone)]
pub(crate) struct SharedArray {
    pub(crate) rows: usize,
    pub(crate) columns: usize,
    pub(crate) values: Rc<[Value]>,
    past_end: Option<Rc<PastEnd>>,
}

/// Which resolved slots a LET opened: its own, above those of the formula
/// that was being evaluated, or none because it shares its enclosing LET's.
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
            return self.waiting.get_mut(position).map(|(_, kept)| kept);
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

    /// Opens the resolved slots of a LET whose first binding has
    /// `first_slot`. Only a formula's outermost resolved LET numbers its
    /// first binding zero; it opens slots above any in use. A nested LET's
    /// slots follow its enclosing LET's, so it shares the open ones. Returns
    /// what [`LetFrame::close_resolved`] restores.
    pub(crate) const fn open_resolved(&mut self, first_slot: u32) -> ResolvedScope {
        if first_slot != 0 {
            return ResolvedScope::Nested;
        }
        let enclosing = self.resolved_base.replace(self.values.len());
        ResolvedScope::Outermost { enclosing }
    }

    /// Drops the formula's resolved slots when the LET that opened them ends,
    /// and returns to the slots of the formula that was being evaluated.
    pub(crate) fn close_resolved(&mut self, scope: ResolvedScope) {
        let ResolvedScope::Outermost { enclosing } = scope else {
            return;
        };
        if let Some(base) = std::mem::replace(&mut self.resolved_base, enclosing) {
            self.truncate(base);
        }
    }

    /// Points resolved `slot` at its binding expression and forgets any value
    /// it held, so the LET evaluates its bindings afresh.
    pub(crate) fn bind(&mut self, slot: u32, expression: &Ast) {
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

    /// The value of resolved `slot`, once its binding has been evaluated.
    pub(crate) fn resolved_value(&self, slot: u32) -> Option<EvalResult> {
        let index = self.resolved_base? + usize_from_u32(slot);
        self.values.get(index).cloned().flatten()
    }

    /// Keeps the value of resolved `slot`.
    pub(crate) fn remember_resolved(&mut self, slot: u32, value: EvalResult) {
        let Some(base) = self.resolved_base else {
            return;
        };
        if let Some(entry) = self.values.get_mut(base + usize_from_u32(slot)) {
            *entry = Some(value);
        }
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

    pub(crate) const fn add_memory_stats(&self, stats: &mut MemoryOwnerStats) {
        stats.add_vec::<Option<EvalResult>>(self.values.len(), self.values.capacity());
        stats.add_vec::<KeptBinding>(self.expanded.len(), self.expanded.capacity());
        stats.add_vec::<(usize, KeptBinding)>(self.waiting.len(), self.waiting.capacity());
        stats.add_vec::<*const Ast>(self.bindings.len(), self.bindings.capacity());
    }
}

impl CellStore {
    /// Evaluates a LET whose names were resolved to slots when the formula
    /// was entered: binds each slot to its expression in the original tree,
    /// then evaluates the result expression.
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

    /// The value of a resolved LET name: its slot's value, or its binding's
    /// value on first use, kept in the slot.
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
        if let Some(frame) = pass.results.existing_let_frame_mut() {
            frame.remember_resolved(slot, value.clone());
        }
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
            .and_then(|frame| frame.kept(name.slot, owner)?.scalar.clone());
        if let Some(value) = known {
            return value;
        }
        let value = self.eval_ast(name.expression, sheet, pass, depth);
        if let Some(kept) = pass.results.kept_let_binding_mut(name.slot, owner) {
            kept.scalar = Some(value.clone());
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
        let shared = self.shared_let_array(name, sheet, pass, depth)?;
        Some(shared.and_then(|array| {
            let extent = Extent {
                rows: array.rows,
                columns: array.columns,
            };
            T::shared(extent, &array.values, array.past_end.as_ref())
        }))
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
    fn shared_let_array(
        &self,
        name: LetUse<'_>,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<SharedArray, FormulaError>> {
        let owner = pass.results.let_owner(name.lambdas);
        let known = pass
            .results
            .let_frame()
            .and_then(|frame| frame.kept(name.slot, owner)?.array.clone());
        if let Some(array) = known {
            return Some(array);
        }
        let array = self
            .eval_array::<Operand>(name.expression, sheet, pass, depth)?
            .map(|operand| {
                let mut matrix = operand.into_matrix();
                SharedArray {
                    rows: matrix.rows,
                    columns: matrix.columns,
                    values: std::mem::take(&mut matrix.values).into(),
                    past_end: matrix.past_end.take(),
                }
            });
        if let Some(kept) = pass.results.kept_let_binding_mut(name.slot, owner) {
            kept.array = Some(array.clone());
        }
        Some(array)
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
            "=LET(x,1,x,2,x+10)",
            "=LET(x,2,SUM(A1:A3)*x)",
            "=LET(s,SUM(A1:A3),r,ROUND(s/7,2),s+r)",
            "=LET(x,SUM(A1:A3),LET(y,ROUND(x/7,3),x+y))",
            "=LET(v,XLOOKUP(2,A1:A3,A1:A3),v*10)",
        ] {
            assert!(let_resolvable(&let_args(source), names), "{source}");
        }
        for source in [
            "=LET(x,A1:A3,SUM(x))",
            "=LET(x,A1,x+1)",
            "=LET(x,SEQUENCE(3),x)",
            "=LET(x,2,LET(y,A1:A3,SUM(y)*x))",
            "=LET(x,1,OFFSET(A1,1,1)+x)",
        ] {
            assert!(!let_resolvable(&let_args(source), names), "{source}");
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
