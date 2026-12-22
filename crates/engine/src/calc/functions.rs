//! What the engine knows about a worksheet function before it runs one.
//! `functions/table.rs` has one row per function; everything else about a
//! function is made from its row.

use crate::loadable_module::Module;

mod table;
pub(crate) use table::*;

/// How a function reads one of its arguments.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Argument {
    /// One value: an array or a range runs the call once for each element.
    Value,
    /// As `Value`, but a range of several cells makes the call `#VALUE!`, as
    /// in the functions that came from the Analysis ToolPak.
    ToolPak,
    /// One value that picks what the call gives. The function itself runs
    /// once for each element.
    Selector,
    /// What the call can give, as IF's second argument.
    Branch,
    /// One value: an array gives only its first element.
    First,
    /// As `First`, but a range here gets no `@` in a file without dynamic
    /// arrays.
    FirstUnmarked,
    /// A range or an array as a whole.
    Range,
    /// As `Range`, but gets an `@` in a file without dynamic arrays.
    MarkedRange,
    /// As `Range`, and evaluated as an array even in such a file.
    Array,
    /// A reference; Excel refuses a value here when the formula is entered.
    Reference,
    /// `Reference` and `Array` at once.
    ReferenceArray,
}

impl Argument {
    pub(crate) const fn runs_once_for_each(self) -> bool {
        matches!(self, Self::Value | Self::ToolPak)
    }

    pub(super) const fn refuses_value(self) -> bool {
        matches!(self, Self::Reference | Self::ReferenceArray)
    }
}

/// The arguments after the required and the optional ones.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Repeated {
    Never,
    /// The list again and again; the last time may stop anywhere.
    InPart(&'static [Argument]),
    /// The whole list again and again: COUNTIFS refuses a range without its
    /// criterion.
    Complete(&'static [Argument]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Arguments {
    pub(crate) required: &'static [Argument],
    pub(crate) optional: &'static [Argument],
    pub(crate) repeated: Repeated,
}

impl Arguments {
    /// How the argument at `index` is read. Only a call that the engine built
    /// itself can have one past the last; it is read as the last.
    pub(crate) const fn at(&self, index: usize) -> Argument {
        if index < self.required.len() {
            return self.required[index];
        }

        let fixed = self.required.len() + self.optional.len();
        if index < fixed {
            return self.optional[index - self.required.len()];
        }

        match self.repeated {
            Repeated::InPart(list) | Repeated::Complete(list) => {
                list[(index - fixed).rem_euclid(list.len())]
            }
            Repeated::Never if fixed == 0 => Argument::Range,
            Repeated::Never => self.at(fixed - 1),
        }
    }
}

/// What a call gives when no argument runs it once for each element.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Gives {
    OneValue,
    Array,
    /// An array when one of the arguments is.
    WhatArgumentsGive,
    /// What INDEX selects: one value, or a whole row or column.
    Selection,
    /// One value for each cell of the first argument's reference.
    OneForEachCell,
    /// A range known only once the call has run.
    RangeAtRun,
    /// What REDUCE's start value and LAMBDA give.
    LambdaResult,
}

/// The references with several areas that a function reads as one list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Areas {
    One,
    /// `(A1:A3,C1)`
    Union,
    /// `(A1:A3,C1)` and `Jan:Mar!A1`
    UnionAndSheets,
}

/// When a call is calculated again though nothing it reads has changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Again {
    Never,
    EveryTime,
    /// Draws from the store's generator, so the call is never previewed.
    EveryTimeAtRandom,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Behaviour {
    pub(crate) gives: Gives,
    /// Whether Excel takes a call where an argument must be a reference.
    pub(crate) may_be_reference: bool,
    /// Whether one cell is read as a range is: `SUM(A1)` skips text in A1.
    pub(crate) cell_is_range: bool,
    pub(crate) areas: Areas,
    pub(crate) again: Again,
}

/// How a formula calls the function, typed and in an XLSX file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Spelling {
    Name,
    /// `_xlfn.` before the name in a file, which is older than the function.
    Future,
    /// `_xlfn._xlws.` before the name in a file.
    FutureWorksheet,
    /// An operator such as `A1#`; typing the name calls nothing.
    Operator,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Declaration {
    pub(crate) name: &'static str,
    pub(crate) spelling: Spelling,
    pub(crate) arguments: Arguments,
    pub(crate) behaviour: Behaviour,
    /// The module `wasm-split` moves the function's code into; `None` when
    /// every page downloads it.
    pub(crate) module: Option<Module>,
}

impl Func {
    #[inline]
    pub(crate) const fn declaration(self) -> &'static Declaration {
        &DECLARATIONS[self.index()]
    }

    #[expect(
        clippy::as_conversions,
        reason = "a fieldless enum's discriminant needs `as`"
    )]
    const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn name(self) -> &'static str {
        self.declaration().name
    }

    #[inline]
    pub(crate) const fn behaviour(self) -> &'static Behaviour {
        &self.declaration().behaviour
    }

    #[inline]
    pub(crate) const fn argument(self, index: usize) -> Argument {
        self.declaration().arguments.at(index)
    }

    /// The analysis family that evaluates the function; `None` for a function
    /// of the evaluator itself. Built-in calls ask this on every evaluation,
    /// so it answers them with one comparison.
    #[inline]
    pub(crate) const fn family(self) -> Option<Family> {
        if self.index() < CORE_COUNT {
            return None;
        }

        Some(FAMILY_OF[self.index() - CORE_COUNT])
    }

    pub(crate) const fn draws_random(self) -> bool {
        matches!(self.behaviour().again, Again::EveryTimeAtRandom)
    }

    /// The function a name calls, in any letter case.
    pub(crate) fn named(name: &str) -> Option<Self> {
        BY_NAME
            .binary_search_by(|function| {
                let registered = function.name();
                registered.len().cmp(&name.len()).then_with(|| {
                    registered
                        .bytes()
                        .cmp(name.bytes().map(|byte| byte.to_ascii_uppercase()))
                })
            })
            .ok()
            .map(|at| BY_NAME[at])
    }

    pub(crate) const fn trim_edges(self) -> Option<TrimEdges> {
        if matches!(self, Self::TrimLeading) {
            Some(TrimEdges::Leading)
        } else if matches!(self, Self::TrimTrailing) {
            Some(TrimEdges::Trailing)
        } else if matches!(self, Self::TrimBoth) {
            Some(TrimEdges::Both)
        } else {
            None
        }
    }
}

/// Which blank edges a trim reference leaves out of its range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrimEdges {
    Leading,
    Trailing,
    Both,
}

impl TrimEdges {
    pub(crate) const ALL: [Self; 3] = [Self::Leading, Self::Trailing, Self::Both];

    pub(crate) const fn leading(self) -> bool {
        matches!(self, Self::Leading | Self::Both)
    }

    pub(crate) const fn trailing(self) -> bool {
        matches!(self, Self::Trailing | Self::Both)
    }

    /// The operator between the range's two ends.
    pub(crate) const fn operator(self) -> &'static str {
        match self {
            Self::Leading => ".:",
            Self::Trailing => ":.",
            Self::Both => ".:.",
        }
    }

    pub(crate) const fn function(self) -> Func {
        match self {
            Self::Leading => Func::TrimLeading,
            Self::Trailing => Func::TrimTrailing,
            Self::Both => Func::TrimBoth,
        }
    }
}

/// How two names sort: the shorter first, then byte by byte. Comparing
/// lengths first decides most steps of a lookup without reading a name.
const fn name_is_before(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return left.len() < right.len();
    }

    let mut at = 0;
    while at < left.len() {
        if left[at] != right[at] {
            return left[at] < right[at];
        }
        at += 1;
    }
    false
}

const fn is_typed_by_name(function: Func) -> bool {
    !matches!(function.declaration().spelling, Spelling::Operator)
}

const NAME_COUNT: usize = {
    let mut count = 0;
    let mut at = 0;
    while at < Func::ALL.len() {
        if is_typed_by_name(Func::ALL[at]) {
            count += 1;
        }
        at += 1;
    }
    count
};

/// The functions that a typed name calls, sorted while compiling. Two
/// functions of one name fail the build.
static BY_NAME: [Func; NAME_COUNT] = {
    let mut sorted = [Func::ALL[0]; NAME_COUNT];
    let mut count = 0;
    let mut next = 0;
    while next < Func::ALL.len() {
        let function = Func::ALL[next];
        next += 1;
        if !is_typed_by_name(function) {
            continue;
        }
        let name = function.name().as_bytes();
        let mut at = count;
        while at > 0 && name_is_before(name, sorted[at - 1].name().as_bytes()) {
            sorted[at] = sorted[at - 1];
            at -= 1;
        }
        assert!(
            at == 0 || name_is_before(sorted[at - 1].name().as_bytes(), name),
            "two functions have the same name"
        );
        sorted[at] = function;
        count += 1;
    }

    sorted
};

pub(crate) fn function_names() -> Vec<String> {
    use crate::convert::{u32_from_usize, usize_from_u32};

    // The shared index sort: a sort of `String`s would compile its own copy.
    let mut order: Vec<u32> = (0..u32_from_usize(BY_NAME.len())).collect();
    crate::sorting::sort_indices_by(&mut order, &mut |left, right| {
        let name = |index| BY_NAME[usize_from_u32(index)].name();
        name(left).cmp(name(right))
    });
    order
        .iter()
        .map(|&index| BY_NAME[usize_from_u32(index)].name().to_owned())
        .collect()
}
