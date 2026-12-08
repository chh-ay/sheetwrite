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

/// Why Excel refuses a call of the built-in function `name` with
/// `arguments` when it is entered; `None` when it takes the call or `name`
/// has no signature.
pub(super) fn entry_refusal(name: &str, arguments: &[Ast]) -> Option<String> {
    let index = SIGNATURES
        .binary_search_by(|(registered, _)| registered_name_cmp(registered, name))
        .ok()?;
    let (canonical, signature) = SIGNATURES.get(index)?;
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
    Some(refusal_message(canonical, *signature, count, value_at))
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
