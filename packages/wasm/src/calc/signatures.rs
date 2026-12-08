//! The argument counts Excel takes for each built-in function, and the
//! arguments where it refuses a value. Excel refuses such a formula when it
//! is entered and removes it from a workbook it opens, so the parser refuses
//! it too: a call with too few or too many arguments, an incomplete pair
//! (`=COUNTIFS(A1:A9)`), or a value where a reference must be
//! (`=COUNTIF(1,1)`, `=ROW({1})`). The table comes from the formula contract
//! inventory, which formula help reads for typed entry:
//! `bun scripts/formula-signatures.ts` writes `signature_table.rs`, and lint
//! fails when it is stale.

use super::*;
use crate::convert::rem_floor;

/// No index: no repeating argument.
const NO_INDEX: u8 = u8::MAX;
/// `max` of a function whose arguments repeat without a limit of their own.
const UNBOUNDED: u8 = u8::MAX;
/// Nesting of operators on constants past which an argument is not checked.
const VALUE_DEPTH_LIMIT: usize = 64;

/// The arguments one built-in function takes, as Excel checks them at entry.
#[derive(Clone, Copy, Debug)]
pub(super) struct Signature {
    /// Fewest arguments.
    min: u8,
    /// Most arguments, or [`UNBOUNDED`].
    max: u8,
    /// For arguments that come in complete pairs: the count of the other
    /// arguments, which the argument count minus it must leave even.
    pairs_offset: Option<u8>,
    /// Bit `i` set: argument `i`, before the repeating one, refuses a value.
    fixed_references: u32,
    /// Index of the repeating argument, or [`NO_INDEX`].
    repeat_from: u8,
    /// Arguments in one repetition: 2 for a pair, else 1.
    repeat_width: u8,
    /// Bit `j` set: argument `j` of each repetition refuses a value.
    repeat_references: u8,
}

include!("signature_table.rs");

/// How the registered upper-case name `registered` sorts against the
/// upper-case `name`, as `registered_name_cmp` sorts them, at compile time.
const fn name_order(registered: &[u8], name: &[u8]) -> Ordering {
    if registered.len() != name.len() {
        return if registered.len() < name.len() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    let mut at = 0;
    while at < registered.len() {
        if registered[at] != name[at] {
            return if registered[at] < name[at] {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        at += 1;
    }
    Ordering::Equal
}

/// The index in `PROFILES` of the shape of the function spelled `name`, upper
/// case; 0, which checks nothing, for a name the inventory does not list.
/// Only constants call it, so the names never ship.
pub(crate) const fn profile_of(name: &str) -> u8 {
    let mut low = 0;
    let mut high = PROFILE_BY_NAME.len();
    while low < high {
        let middle = low + ((high - low) >> 1);
        let (registered, profile) = PROFILE_BY_NAME[middle];
        match name_order(registered.as_bytes(), name.as_bytes()) {
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
            Ordering::Equal => return profile,
        }
    }
    0
}

impl Signature {
    /// Whether argument `index` must be a reference.
    fn refuses_value(self, index: usize) -> bool {
        let repeat_from = usize::from(self.repeat_from);
        if self.repeat_from == NO_INDEX || index < repeat_from {
            return index < 32 && self.fixed_references & (1 << index) != 0;
        }
        let offset = rem_floor(index - repeat_from, usize::from(self.repeat_width.max(1)));
        self.repeat_references & (1 << offset) != 0
    }
}

/// Whether `ast` is a value written in the formula: a constant, an array
/// constant, or an operator on them, with no reference, name or call.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is or holds a reference, a name or a call"
)]
fn is_written_value(ast: &Ast, depth: usize) -> bool {
    if depth > VALUE_DEPTH_LIMIT {
        return false;
    }
    match ast {
        Ast::Num(_) | Ast::Str(_) | Ast::Bool(_) | Ast::Error(_) | Ast::Array(_) => true,
        Ast::Neg(operand, _) | Ast::Pos(operand, _) | Ast::Percent(operand, _) => {
            is_written_value(operand, depth + 1)
        }
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            is_written_value(left, depth + 1) && is_written_value(right, depth + 1)
        }
        _ => false,
    }
}

/// Why Excel refuses a call of the built-in function `func` with
/// `arguments` when it is entered; `None` when it takes the call or `func`
/// has no shape.
pub(super) fn entry_refusal(func: Func, arguments: &[Ast]) -> Option<String> {
    let profile = func_profile(func);
    if profile == 0 {
        return None;
    }
    let signature = PROFILES.get(usize::from(profile))?;
    let count = arguments.len();
    let pairs_broken = signature.pairs_offset.is_some_and(|offset| {
        count >= usize::from(offset) && rem_floor(count - usize::from(offset), 2) != 0
    });
    let too_many = signature.max != UNBOUNDED && count > usize::from(signature.max);
    let value_at = arguments
        .iter()
        .enumerate()
        .position(|(position, argument)| {
            signature.refuses_value(position) && is_written_value(argument, 0)
        });
    if count >= usize::from(signature.min) && !too_many && !pairs_broken && value_at.is_none() {
        return None;
    }
    Some(refusal_message(
        func_name(func),
        *signature,
        count,
        value_at,
    ))
}

/// The message of a refused call, built only once the call is refused.
#[cold]
#[inline(never)]
fn refusal_message(
    name: &str,
    signature: Signature,
    count: usize,
    value_at: Option<usize>,
) -> String {
    let plural = |count: u8| if count == 1 { "argument" } else { "arguments" };
    if count < usize::from(signature.min) {
        format!(
            "{name} needs at least {} {}.",
            signature.min,
            plural(signature.min)
        )
    } else if signature.max != UNBOUNDED && count > usize::from(signature.max) {
        format!(
            "{name} takes at most {} {}.",
            signature.max,
            plural(signature.max)
        )
    } else if value_at.is_some() {
        format!("{name} needs a reference here, such as A1:A10, not a value.")
    } else {
        format!("{name} takes its last arguments in pairs.")
    }
}
