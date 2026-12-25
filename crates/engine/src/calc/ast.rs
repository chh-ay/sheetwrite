//! The parsed formula tree and the reference values it holds.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Add,
    Sub,
    /// The `+` that gives the result of a formula or of a LAMBDA's body. Only
    /// this addition gives 0 when almost nothing is left of its left operand.
    LastAdd,
    /// As [`Self::LastAdd`], for `-`.
    LastSub,
    Mul,
    Div,
    Pow,
    Concat,
}

impl Op {
    /// This operator as the last one of a formula.
    const fn as_last(self) -> Self {
        match self {
            Self::Add | Self::LastAdd => Self::LastAdd,
            Self::Sub | Self::LastSub => Self::LastSub,
            Self::Mul | Self::Div | Self::Pow | Self::Concat => self,
        }
    }

    pub(super) const fn is_last(self) -> bool {
        matches!(self, Self::LastAdd | Self::LastSub)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CmpOp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

/// The `$` markers of a cell reference, and whether its sheet name is
/// written quoted: bit 0 absolute row, bit 1 absolute column, bit 2 quoted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RefFlags(pub(super) u8);

impl RefFlags {
    pub(crate) const ABSOLUTE: Self = Self::new(true, true);

    /// The flags of a reference with the row and column `$` markers the
    /// parser read, unquoted.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "the constructor of the two marker bits: each argument is one `$` the text has or lacks"
    )]
    pub(crate) const fn new(row_abs: bool, col_abs: bool) -> Self {
        Self((row_abs as u8) | ((col_abs as u8) << 1))
    }

    pub(crate) const fn row_abs(self) -> bool {
        self.0 & 1 != 0
    }

    pub(crate) const fn col_abs(self) -> bool {
        self.0 & 2 != 0
    }

    pub(crate) const fn quoted(self) -> bool {
        self.0 & 4 != 0
    }

    pub(crate) const fn with_quoted(self, quoted: bool) -> Self {
        Self((self.0 & !4) | ((quoted as u8) << 2))
    }

    pub(super) fn set_row_abs(&mut self, absolute: bool) {
        self.0 = (self.0 & !1) | u8::from(absolute);
    }

    pub(super) fn set_col_abs(&mut self, absolute: bool) {
        self.0 = (self.0 & !2) | (u8::from(absolute) << 1);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SheetRef {
    pub handle: SheetHandle,
}

/// One end of a 3-D sheet span such as `Jan:Mar!A1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SheetSpanEndpoint {
    /// [`SheetHandle::NONE`] until ingest resolves the endpoint's name.
    pub(crate) handle: SheetHandle,
    /// Present only while this endpoint is detached from a workbook.
    pub(crate) name: Option<Box<str>>,
    pub(crate) quoted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnresolvedSheetRef {
    pub name: String,
    pub quoted: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RangeFlags {
    pub start: RefFlags,
    pub end: RefFlags,
}

impl RangeFlags {
    pub(crate) const ABSOLUTE: Self = Self {
        start: RefFlags::ABSOLUTE,
        end: RefFlags::ABSOLUTE,
    };
}

/// `Sheet1:Sheet3!A1:B2`: one range on every sheet from `first` to `last` in
/// tab order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SheetSpanRef {
    pub first: SheetSpanEndpoint,
    pub last: SheetSpanEndpoint,
    /// The handles from `first` to `last` in tab order when the span was last
    /// placed. Reads and evaluation use them without the tab order, and a
    /// removed endpoint is replaced by its nearest surviving neighbour here.
    /// Empty until ingest resolves the names.
    pub sheets: Vec<SheetHandle>,
    pub row_start: u32,
    pub col_start: u32,
    pub row_end: u32,
    pub col_end: u32,
    pub flags: RangeFlags,
    /// Written as one cell (`A1`) rather than a range.
    pub cell: bool,
}

/// A named range as the store defines it: `name` is the definition's
/// spelling, which formulas that use it write back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NamedRangeRef {
    pub name: String,
    pub scope: Option<SheetHandle>,
    pub sheet: SheetHandle,
    pub row_start: u32,
    pub col_start: u32,
    pub row_end: u32,
    pub col_end: u32,
}

/// A defined name's index in the store's name table, which holds one entry
/// per name without case and that name's definition in each scope. A
/// formula that uses the name holds its id ([`Ast::DefinedName`]) and reads
/// the definition for its own sheet through the table, so a definition
/// change rewrites no formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct NameId(std::num::NonZeroU32);

impl NameId {
    /// The id of the table entry at `index`; `None` past `u32::MAX - 1`.
    pub(crate) fn at(index: usize) -> Option<Self> {
        u32::try_from(index)
            .ok()
            .and_then(|narrow| narrow.checked_add(1))
            .and_then(std::num::NonZeroU32::new)
            .map(Self)
    }

    pub(crate) const fn index(self) -> usize {
        (self.0.get() - 1) as usize
    }
}

/// A use of a defined name, and the sheet that qualifies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NameUse {
    pub(crate) name: NameId,
    /// The sheet of `Sheet2!Rate`, which reads the name as a formula on that
    /// sheet does. [`SheetHandle::NONE`] for `Rate`, read for the formula's
    /// own sheet.
    pub(crate) sheet: SheetHandle,
}

impl NameUse {
    pub(crate) const fn unqualified(name: NameId) -> Self {
        Self {
            name,
            sheet: SheetHandle::NONE,
        }
    }
}

/// A reference to a sheet that is not one of this workbook's: a missing sheet,
/// a linked workbook's, or any sheet in a formula parsed without a workbook.
/// It keeps the written sheet name, so the formula writes back exactly.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DetachedRef {
    pub(crate) sheet: UnresolvedSheetRef,
    /// What it names on that sheet: [`Ast::Cell`], [`Ast::Range`] or
    /// [`Ast::Name`].
    pub(crate) target: Ast,
}

impl DetachedRef {
    /// The name it uses with its sheet, as written (`'Q1 Plan'!Rate`); `None`
    /// for a cell or a range.
    pub(crate) fn written_name(&self) -> Option<String> {
        let Ast::Name(name) = &self.target else {
            return None;
        };

        let mut written = String::new();
        write_sheet_name(&self.sheet.name, self.sheet.quoted, &mut written);
        written.push('!');
        written.push_str(name);
        Some(written)
    }
}

/// The name of the [`UnknownCall`] that runs a LAMBDA value, `f(2)` or
/// `LAMBDA(x,x)(2)`. Its first argument is what it calls. Nobody can type this name.
pub(crate) const LAMBDA_CALL: &str = "()";

/// An uncommon call whose function name is not a built-in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnknownCall {
    pub(crate) name: String,
    pub(crate) args: Box<[Ast]>,
}

/// The row-major values of an array constant.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ArrayLiteral {
    pub(crate) columns: u32,
    /// Shared with the arrays that read the constant, so a read copies none.
    pub(crate) values: Rc<[Value]>,
}

impl ArrayLiteral {
    pub(crate) fn rows(&self) -> usize {
        self.values.len().div_euclid(self.columns())
    }

    pub(crate) const fn columns(&self) -> usize {
        crate::convert::usize_from_u32(self.columns)
    }
}

/// A well-formed LAMBDA after its parameters are numbered
/// (`eval::analysis::lambda::resolve_parameters`). It is shared, so a
/// closure that holds it clones a handle instead of the body.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LambdaDefinition {
    /// The parameter declarations as written ([`Ast::declared_parameter`]),
    /// for writing the formula back.
    pub(crate) parameters: Box<[Ast]>,
    pub(crate) body: Ast,
}

impl LambdaDefinition {
    /// Whether a call may pass `count` arguments: only parameters in
    /// brackets can be left out.
    pub(crate) fn accepts(&self, count: usize) -> bool {
        self.parameters.get(count..).is_some_and(|omitted| {
            omitted
                .iter()
                .all(|parameter| !matches!(parameter, Ast::Name(_)))
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ast {
    Num(f64),
    Str(Rc<str>),
    Bool(bool),
    /// An error constant such as `#N/A`, written in a formula or a defined
    /// name. `#REF!` parses as [`Ast::InvalidRef`] instead.
    Error(FormulaError),
    Missing,
    /// A use of a LAMBDA parameter, numbered when the formula was entered
    /// (`eval::analysis::lambda::resolve_parameters`). `depth` counts the
    /// LAMBDAs between the use and the one that declares the parameter;
    /// `index` is the parameter's position. A call reads the value from the
    /// pass's call frame. The name stays for writing the formula back.
    Parameter {
        depth: u16,
        index: u16,
        name: Box<str>,
    },
    /// A well-formed LAMBDA whose parameter uses are numbered. Calls and the
    /// closures they create share its body.
    Lambda(Rc<LambdaDefinition>),
    /// The literal pattern of a REGEX call, shared by every formula in the
    /// store with the same pattern text. Its compiled programs live as long
    /// as the formulas that hold it.
    RegexPattern(Rc<crate::eval::regex_patterns::SharedPattern>),
    /// A name the store does not bind: as parsed, a LET or LAMBDA name, or
    /// a defined name before binding.
    Name(Box<str>),
    /// A use of a defined name, bound to its id in the store's name table and,
    /// when a sheet qualifies it, to that sheet. It reads the name's
    /// definition through the table (`NameScope::read`), defined yet or not.
    /// The flag records
    /// whether the name evaluates to an array there, so shape checks need no
    /// name table (`store::names::shapes`).
    DefinedName(NameUse, bool),
    /// A table reference that no table of the workbook binds.
    UnresolvedStructured(Box<WrittenTableRef<'static>>),
    Structured(StructuredRef),
    Cell(u32, u32, RefFlags),
    /// Boxed, as few formulas have one.
    Detached(Box<DetachedRef>),
    AbsCell(SheetRef, u32, u32, RefFlags),
    Range(u32, u32, u32, u32, RangeFlags),
    AbsRange(SheetRef, u32, u32, u32, u32, RangeFlags),
    /// Boxed: a span holds two sheet names and its handles, which would
    /// otherwise grow every node of every formula.
    SheetSpan(Box<SheetSpanRef>),
    InvalidRef,
    /// A call of a built-in function. Its [`NodeShape`] is decided once
    /// from the arguments when the call is built ([`Ast::call`]).
    Func(Func, Box<[Self]>, NodeShape),
    UnknownFunc(Box<UnknownCall>),
    /// Operators carry a [`NodeShape`] like calls ([`Ast::bin`] and the
    /// other operator builders).
    Bin(Op, Box<Self>, Box<Self>, NodeShape),
    Cmp(CmpOp, Box<Self>, Box<Self>, NodeShape),
    Neg(Box<Self>, NodeShape),
    Pos(Box<Self>, NodeShape),
    Percent(Box<Self>, NodeShape),
    /// Three or more operators in a row without brackets, such as `1+2-3+4`,
    /// `---1` or `1%%%`. Nested, each operator would be one level of the
    /// tree, and a long formula would overflow the stack of every walk; as
    /// one node the tree is only as deep as the formula's brackets.
    Chain(Box<OperatorChain>, NodeShape),
    /// One use of a LET binding in an expanded tree. `slot` identifies the
    /// binding for the evaluation in progress, so its expression is evaluated
    /// at most once however many uses the expansion has; `expression` stays
    /// in the tree so dependency, volatility and array analysis of the
    /// expansion still see the reads and the arrays.
    LetSlot {
        slot: u32,
        /// The LAMBDAs between the binding and this use.
        lambdas: u16,
        expression: Box<Self>,
    },
    /// A use, or the binding name, of a LET binding resolved when the formula
    /// was entered. The name stays for writing the formula back; `slot`
    /// numbers the binding within the outermost resolved LET, and evaluation
    /// reads the binding's expression from the LET itself instead of a copy
    /// (`eval::let_slots`).
    LetName {
        slot: u32,
        name: Box<str>,
    },
    /// An array constant such as `{1,2;3,4}`: row-major values with `columns`
    /// values in each row.
    Array(Box<ArrayLiteral>),
}

// Every node of every parsed formula is an `Ast`; large or rare variants are
// boxed to keep it at this size on wasm32 and native targets alike.
assert_size!(Ast, 24);
// The node shape lives in the padding of the call and operator variants.
const _: () = assert!(
    size_of::<NodeShape>() == 1,
    "NodeShape must fit in the padding of Ast::Func and the operators"
);

/// Whether a node evaluates to an array, as far as the tree alone decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// One value, wherever and whenever it is evaluated.
    Scalar,
    /// An array, wherever and whenever it is evaluated.
    Array,
    /// Decided by the shape check when it is asked. The node is a LAMBDA
    /// parameter, a defined name, a structured reference, a detached range,
    /// a 3-D reference, a LET name, a bare name that binding can still
    /// change, or an unknown call such as a LAMBDA call. Or it is a call
    /// whose result has no shape of its own (OFFSET, INDIRECT, `A1#`, a
    /// function family with array hooks), or an operator or a call whose
    /// shape follows such an operand.
    Dynamic,
}

impl Shape {
    /// The shape of a node that is an array when any of `parts` is.
    pub(crate) fn any(parts: impl IntoIterator<Item = Self>) -> Self {
        let mut shape = Self::Scalar;
        for part in parts {
            match part {
                Self::Array => return Self::Array,
                Self::Dynamic => shape = Self::Dynamic,
                Self::Scalar => {}
            }
        }
        shape
    }
}

/// A binary operator of either kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinaryOperator {
    Arithmetic(Op),
    Comparison(CmpOp),
}

/// The operators of [`Ast::Chain`], applied to `first` one after another. The
/// parser puts operators of one kind in a chain: binary ones of one
/// precedence level, signs (the sign next to the operand first), or `%`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OperatorChain {
    pub(crate) first: Ast,
    pub(crate) steps: Box<[ChainStep]>,
}

/// One operator of an [`OperatorChain`], with its right operand if it has one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChainStep {
    Binary(BinaryOperator, Ast),
    Neg,
    Pos,
    Percent,
}

impl OperatorChain {
    /// The operands from left to right.
    pub(crate) fn operands(&self) -> impl Iterator<Item = &Ast> {
        let right_operands = self.steps.iter().filter_map(|step| match step {
            ChainStep::Binary(_, operand) => Some(operand),
            ChainStep::Neg | ChainStep::Pos | ChainStep::Percent => None,
        });

        std::iter::once(&self.first).chain(right_operands)
    }

    fn operands_mut(&mut self) -> impl Iterator<Item = &mut Ast> {
        let right_operands = self.steps.iter_mut().filter_map(|step| match step {
            ChainStep::Binary(_, operand) => Some(operand),
            ChainStep::Neg | ChainStep::Pos | ChainStep::Percent => None,
        });

        std::iter::once(&mut self.first).chain(right_operands)
    }

    /// Whether its last step is the marked last operator of a formula.
    pub(super) fn ends_formula(&self) -> bool {
        matches!(
            self.steps.last(),
            Some(ChainStep::Binary(BinaryOperator::Arithmetic(op), _)) if op.is_last()
        )
    }

    /// Whether a run of signs negates its operand, or `None` for a chain of
    /// other operators.
    pub(crate) fn negates(&self) -> Option<bool> {
        self.steps
            .iter()
            .try_fold(false, |negated, step| match step {
                ChainStep::Neg => Some(!negated),
                ChainStep::Pos => Some(negated),
                ChainStep::Percent | ChainStep::Binary(..) => None,
            })
    }

    /// This chain with `change` of each operand in its place.
    pub(crate) fn try_map<'a, E>(
        &'a self,
        mut change: impl FnMut(&'a Ast) -> Result<Ast, E>,
    ) -> Result<Ast, E> {
        let first = change(&self.first)?;
        let mut steps = Vec::with_capacity(self.steps.len());
        for step in &self.steps {
            steps.push(match step {
                ChainStep::Binary(operator, right) => ChainStep::Binary(*operator, change(right)?),
                ChainStep::Neg => ChainStep::Neg,
                ChainStep::Pos => ChainStep::Pos,
                ChainStep::Percent => ChainStep::Percent,
            });
        }

        Ok(Ast::chain(first, steps.into()))
    }

    fn shape(&self) -> NodeShape {
        NodeShape(Shape::any(self.operands().map(Ast::shape)))
    }
}

/// The [`Shape`] of a call or operator node, decided once when the node is
/// built, so the shape check ([`crate::eval::ast_produces_array`]) answers
/// a static node without walking it. Only the builders in this module make
/// one ([`Ast::call`], [`Ast::bin`], [`Ast::cmp`], [`Ast::neg`],
/// [`Ast::pos`], [`Ast::percent`], [`Ast::chain`]), so no builder can leave it out or set
/// it by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NodeShape(Shape);

impl NodeShape {
    pub(crate) const fn get(self) -> Shape {
        self.0
    }
}

impl Ast {
    /// See [`AreaRef::is_one_cell`].
    #[inline(never)]
    pub(crate) fn is_one_cell(&self) -> bool {
        if let Self::Range(first_row, first_column, last_row, last_column, flags)
        | Self::AbsRange(_, first_row, first_column, last_row, last_column, flags) = self
        {
            let area = AreaRef {
                first_row: *first_row,
                first_column: *first_column,
                last_row: *last_row,
                last_column: *last_column,
                flags: *flags,
            };
            area.is_one_cell()
        } else {
            false
        }
    }

    /// The name that this LAMBDA parameter declares: `x`, or `[x]` for one
    /// that a call can leave out, which parses as a column of a table.
    #[inline(never)]
    pub(crate) fn declared_parameter(&self) -> Option<&str> {
        if let Self::Name(name) = self {
            return Some(name);
        }
        let Self::UnresolvedStructured(written) = self else {
            return None;
        };
        let WrittenTableRef {
            table: None,
            brackets:
                TableBrackets {
                    rows: TableRows::Unwritten,
                    columns: TableColumns::One(name),
                },
        } = written.as_ref()
        else {
            return None;
        };
        Some(name)
    }

    pub(crate) fn call(func: Func, arguments: Box<[Self]>) -> Self {
        let shape = NodeShape(crate::eval::call_shape(func, &arguments));
        Self::Func(func, arguments, shape)
    }

    /// `left op right`, an array when either operand is.
    pub(crate) fn bin(op: Op, left: Box<Self>, right: Box<Self>) -> Self {
        let shape = NodeShape(Shape::any([left.shape(), right.shape()]));
        Self::Bin(op, left, right, shape)
    }

    /// `left op right` for a comparison, an array when either operand is.
    pub(crate) fn cmp(op: CmpOp, left: Box<Self>, right: Box<Self>) -> Self {
        let shape = NodeShape(Shape::any([left.shape(), right.shape()]));
        Self::Cmp(op, left, right, shape)
    }

    /// `-inner`, an array when `inner` is.
    pub(crate) fn neg(inner: Box<Self>) -> Self {
        let shape = NodeShape(inner.shape());
        Self::Neg(inner, shape)
    }

    /// `+inner`, an array when `inner` is.
    pub(crate) fn pos(inner: Box<Self>) -> Self {
        let shape = NodeShape(inner.shape());
        Self::Pos(inner, shape)
    }

    /// `inner%`, an array when `inner` is.
    pub(crate) fn percent(inner: Box<Self>) -> Self {
        let shape = NodeShape(inner.shape());
        Self::Percent(inner, shape)
    }

    /// `left operator right`.
    pub(crate) fn binary(operator: BinaryOperator, left: Box<Self>, right: Box<Self>) -> Self {
        match operator {
            BinaryOperator::Arithmetic(op) => Self::bin(op, left, right),
            BinaryOperator::Comparison(op) => Self::cmp(op, left, right),
        }
    }

    /// `steps` applied to `first`, an array when any operand is.
    pub(crate) fn chain(first: Self, steps: Box<[ChainStep]>) -> Self {
        let chain = OperatorChain { first, steps };
        let shape = chain.shape();
        Self::Chain(Box::new(chain), shape)
    }

    /// This tree, whose root is the operator that a formula applies last.
    pub(super) fn with_last_operator(mut self) -> Self {
        let last = if let Self::Bin(op, ..) = &mut self {
            Some(op)
        } else if let Self::Chain(chain, _) = &mut self {
            match chain.steps.last_mut() {
                Some(ChainStep::Binary(BinaryOperator::Arithmetic(op), _)) => Some(op),
                Some(
                    ChainStep::Binary(BinaryOperator::Comparison(_), _)
                    | ChainStep::Neg
                    | ChainStep::Pos
                    | ChainStep::Percent,
                )
                | None => None,
            }
        } else {
            None
        };
        if let Some(op) = last {
            *op = op.as_last();
        }
        self
    }

    /// This node's [`Shape`]: the one a call or operator was built with,
    /// and for any other node the one its kind gives.
    pub(crate) fn shape(&self) -> Shape {
        crate::eval::node_shape(self)
    }

    /// This call or operator node with its [`NodeShape`] decided again from
    /// its children, after a rewrite changed them in place; any other node
    /// is left as it is.
    fn refresh_shape(&mut self) {
        match self {
            Self::Func(func, arguments, shape) => {
                *shape = NodeShape(crate::eval::call_shape(*func, arguments))
            }
            Self::Bin(_, left, right, shape) | Self::Cmp(_, left, right, shape) => {
                *shape = NodeShape(Shape::any([left.shape(), right.shape()]));
            }
            Self::Neg(inner, shape) | Self::Pos(inner, shape) | Self::Percent(inner, shape) => {
                *shape = NodeShape(inner.shape());
            }
            Self::Chain(chain, shape) => *shape = chain.shape(),
            Self::Num(_)
            | Self::Str(_)
            | Self::Bool(_)
            | Self::Error(_)
            | Self::Missing
            | Self::Name(_)
            | Self::DefinedName(..)
            | Self::UnresolvedStructured(_)
            | Self::Structured(_)
            | Self::Cell(..)
            | Self::Detached(_)
            | Self::AbsCell(..)
            | Self::Range(..)
            | Self::AbsRange(..)
            | Self::SheetSpan(_)
            | Self::InvalidRef
            | Self::UnknownFunc(_)
            | Self::LetSlot { .. }
            | Self::LetName { .. }
            | Self::Array(_)
            | Self::Parameter { .. }
            | Self::Lambda(_)
            | Self::RegexPattern(_) => {}
        }
    }
}

pub(crate) type NodeTest<'t> = dyn FnMut(&Ast) -> bool + 't;

/// A visit of one node that may rewrite it, and says whether it did.
pub(crate) type NodeRewrite<'v> = dyn FnMut(&mut Ast) -> bool + 'v;

pub(crate) type NodeVisit<'v> = dyn FnMut(&Ast) + 'v;

impl Ast {
    /// Whether `test` holds for a direct child expression: a function
    /// argument, an operand, or the expression a LET use stands for. A
    /// defined name's formula lives in the store's name table, not in the
    /// tree; a walker that follows names reads it there
    /// (`NameScope::read`). Every node kind is listed, so a new kind
    /// must say whether it has children.
    pub(crate) fn any_child(&self, test: &mut NodeTest<'_>) -> bool {
        match self {
            Self::Func(_, arguments, _) => arguments.iter().any(test),
            Self::UnknownFunc(call) => {
                let arguments = &call.args;
                arguments.iter().any(test)
            }
            Self::Bin(_, left, right, _) | Self::Cmp(_, left, right, _) => {
                test(left) || test(right)
            }
            Self::Neg(inner, _) | Self::Pos(inner, _) | Self::Percent(inner, _) => test(inner),
            Self::Chain(chain, _) => chain.operands().any(test),
            Self::LetSlot { expression, .. } => test(expression),
            Self::Parameter { .. }
            | Self::RegexPattern(_)
            | Self::LetName { .. }
            | Self::Num(_)
            | Self::Str(_)
            | Self::Bool(_)
            | Self::Error(_)
            | Self::Missing
            | Self::Name(_)
            | Self::DefinedName(..)
            | Self::UnresolvedStructured(_)
            | Self::Structured(_)
            | Self::Cell(..)
            | Self::Detached(_)
            | Self::AbsCell(..)
            | Self::Range(..)
            | Self::AbsRange(..)
            | Self::SheetSpan(_)
            | Self::InvalidRef
            | Self::Array(_) => false,
            Self::Lambda(definition) => test(&definition.body),
        }
    }

    /// The most calls of a value (`LAMBDA(x,x)(1)`) that go around one another.
    pub(crate) fn nested_calls(&self) -> usize {
        let mut deepest = 0;
        self.any_child(&mut |child| {
            deepest = deepest.max(child.nested_calls());
            false
        });
        let is_call = matches!(self, Self::UnknownFunc(call) if call.name == LAMBDA_CALL);
        deepest + usize::from(is_call)
    }

    /// Run `visit` on every direct child expression, as [`Ast::any_child`]
    /// finds them, and return whether any visit reported a change. Every
    /// child is visited, so one rewrite does not stop the others. A call or
    /// operator whose children changed decides its [`NodeShape`] again.
    /// Every node kind is listed, so a new kind must say whether it has
    /// children.
    pub(crate) fn fold_children_mut(&mut self, visit: &mut NodeRewrite<'_>) -> bool {
        let changed = match self {
            Self::Func(_, arguments, _) => arguments
                .iter_mut()
                .fold(false, |changed, argument| visit(argument) | changed),
            Self::UnknownFunc(call) => {
                let arguments = &mut call.args;
                arguments
                    .iter_mut()
                    .fold(false, |changed, argument| visit(argument) | changed)
            }
            Self::Bin(_, left, right, _) | Self::Cmp(_, left, right, _) => {
                visit(left) | visit(right)
            }
            Self::Neg(inner, _) | Self::Pos(inner, _) | Self::Percent(inner, _) => visit(inner),
            Self::Chain(chain, _) => chain
                .operands_mut()
                .fold(false, |changed, operand| visit(operand) | changed),
            Self::LetSlot { expression, .. } => visit(expression),
            Self::Parameter { .. }
            | Self::RegexPattern(_)
            | Self::LetName { .. }
            | Self::Num(_)
            | Self::Str(_)
            | Self::Bool(_)
            | Self::Error(_)
            | Self::Missing
            | Self::Name(_)
            | Self::DefinedName(..)
            | Self::UnresolvedStructured(_)
            | Self::Structured(_)
            | Self::Cell(..)
            | Self::Detached(_)
            | Self::AbsCell(..)
            | Self::Range(..)
            | Self::AbsRange(..)
            | Self::SheetSpan(_)
            | Self::InvalidRef
            | Self::Array(_) => false,
            // `make_mut` copies a shared definition; only evaluation shares one.
            Self::Lambda(definition) => visit(&mut Rc::make_mut(definition).body),
        };
        if changed {
            self.refresh_shape();
        }
        changed
    }

    /// Heap payload owned below an inline AST root. The owner of the root
    /// (a formula entry or a defined name) counts the root node itself.
    pub(crate) fn heap_memory_stats(&self, out: &mut MemoryOwnerStats) {
        match self {
            Self::Lambda(definition) => add_lambda_memory(definition, out),
            // The store counts shared patterns and name definitions once.
            Self::RegexPattern(_)
            | Self::DefinedName(..)
            | Self::Structured(_)
            | Self::AbsCell(..)
            | Self::AbsRange(..)
            | Self::Num(_)
            | Self::Bool(_)
            | Self::Error(_)
            | Self::Missing
            | Self::Cell(..)
            | Self::Range(..)
            | Self::InvalidRef => {}
            Self::Str(value) => {
                // The shared string owns its strong and weak counts as well
                // as its UTF-8 bytes; the inline Rc handle is in the AST root.
                let allocated = value.len().saturating_add(2 * size_of::<usize>());
                out.add_payload(value.len(), allocated);
            }
            Self::Name(value) => out.add_payload(value.len(), value.len()),
            Self::Parameter { name, .. } | Self::LetName { name, .. } => {
                out.add_payload(name.len(), name.len())
            }
            Self::UnresolvedStructured(reference) => {
                let bytes = size_of::<WrittenTableRef<'_>>();
                out.add_payload(bytes, bytes);
                reference.heap_memory_stats(out);
            }
            Self::Detached(reference) => {
                let bytes = size_of::<DetachedRef>();
                out.add_payload(bytes, bytes);
                add_string_memory(&reference.sheet.name, out);
                reference.target.heap_memory_stats(out);
            }
            Self::SheetSpan(span) => add_sheet_span_memory(span, out),
            Self::Func(_, arguments, _) => add_ast_slice_memory(arguments, out),
            Self::UnknownFunc(call) => {
                let UnknownCall {
                    name,
                    args: arguments,
                } = &**call;

                let bytes = size_of::<UnknownCall>();
                out.add_payload(bytes, bytes);
                add_string_memory(name, out);
                add_ast_slice_memory(arguments, out);
            }
            Self::Bin(_, left, right, _) | Self::Cmp(_, left, right, _) => {
                add_boxed_ast_memory(left, out);
                add_boxed_ast_memory(right, out);
            }
            Self::Neg(inner, _) | Self::Pos(inner, _) | Self::Percent(inner, _) => {
                add_boxed_ast_memory(inner, out);
            }
            Self::Chain(chain, _) => {
                let bytes = size_of::<OperatorChain>() + size_of_val(&*chain.steps);
                out.add_payload(bytes, bytes);
                for operand in chain.operands() {
                    operand.heap_memory_stats(out);
                }
            }
            Self::LetSlot { expression, .. } => add_boxed_ast_memory(expression, out),
            Self::Array(array) => add_array_memory(array, out),
        }
    }
}

/// Add the shared allocation of a LAMBDA and the trees of its parameters
/// and body.
fn add_lambda_memory(definition: &LambdaDefinition, out: &mut MemoryOwnerStats) {
    // An `Rc` allocation holds its strong and weak counts first.
    const RC_COUNT_BYTES: usize = size_of::<(usize, usize)>();
    let bytes = RC_COUNT_BYTES + size_of::<LambdaDefinition>();
    out.add_payload(bytes, bytes);
    let LambdaDefinition { parameters, body } = definition;
    add_ast_slice_memory(parameters, out);
    body.heap_memory_stats(out);
}

/// Add the boxed payload of a 3-D reference: its endpoint names while
/// detached, and its list of sheet handles.
fn add_sheet_span_memory(span: &SheetSpanRef, out: &mut MemoryOwnerStats) {
    let bytes = size_of::<SheetSpanRef>();
    out.add_payload(bytes, bytes);
    for endpoint in [&span.first, &span.last] {
        if let Some(name) = &endpoint.name {
            out.add_payload(name.len(), name.len());
        }
    }
    out.add_vec::<u32>(span.sheets.len(), span.sheets.capacity());
}

/// Add the boxed payload of an array constant: its values and the text
/// they hold.
fn add_array_memory(array: &ArrayLiteral, out: &mut MemoryOwnerStats) {
    let ArrayLiteral { values, .. } = array;

    let payload = size_of::<ArrayLiteral>();
    out.add_payload(payload, payload);
    let bytes = size_of::<Value>();
    let values_bytes = values.len().saturating_mul(bytes);
    out.add_payload(values_bytes, values_bytes);
    for value in &**values {
        if let Value::Text(text) = value {
            out.add_payload(text.len(), text.len());
        }
    }
}

const fn add_string_memory(value: &String, out: &mut MemoryOwnerStats) {
    out.add_payload(value.len(), value.capacity());
}

fn add_ast_slice_memory(values: &[Ast], out: &mut MemoryOwnerStats) {
    out.add_payload(
        values.len().saturating_mul(size_of::<Ast>()),
        values.len().saturating_mul(size_of::<Ast>()),
    );
    for value in values {
        value.heap_memory_stats(out);
    }
}

fn add_boxed_ast_memory(value: &Ast, out: &mut MemoryOwnerStats) {
    out.add_payload(size_of::<Ast>(), size_of::<Ast>());
    value.heap_memory_stats(out);
}
