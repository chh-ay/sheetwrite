//! How much stack is left to the code that asks.
//!
//! A split engine runs each family's code on a shadow stack of its own,
//! which the loader allocates in the engine's memory and registers here; the
//! primary module's stack sits below the engine's data and grows down to
//! address 0. A family's stack check traps when that stack runs out, and the
//! host's own stack throws, so deep evaluation asks first and returns
//! `#NUM!`.

use std::cell::Cell;

use crate::convert::usize_from_u32;

/// Stack bytes the evaluator needs left to go deeper: what the levels between
/// two checks take, four of the evaluator's at most. It runs on a stack of
/// 1 MiB, its module's or the engine's.
const EVALUATOR_RESERVE: usize = 128 << 10;
const EVALUATOR_STACK: usize = 1 << 20;
/// The same for another family's code, whose stack is 64 KiB or more and whose
/// largest frame is about 4 KiB.
const FAMILY_RESERVE: usize = 16 << 10;
/// One slot per family bit.
const FAMILY_SLOTS: usize = 32;

/// The bottom and top of one stack.
type Bounds = Cell<(usize, usize)>;

thread_local! {
    /// The bottom and top of each family's stack, by family bit; empty in an
    /// engine that was not split.
    static FAMILY_STACKS: [Bounds; FAMILY_SLOTS] =
        const { [const { Cell::new((0, 0)) }; FAMILY_SLOTS] };
    /// The lowest bottom and highest top of the family stacks, so an address
    /// on the primary module's stack skips the scan of every family. The
    /// scan on every evaluator check cost the LAMBDA gate rows 15–20%.
    static FAMILY_SPAN: Bounds = const { Cell::new((usize::MAX, 0)) };
    /// The family stack that the last check found, so the checks of one
    /// evaluation, which runs on one stack, don't scan every family.
    static LAST_FOUND: Bounds = const { Cell::new((0, 0)) };
}

pub fn set_family_stack(bit: u32, bottom: u32, top: u32) {
    FAMILY_STACKS.with(|stacks| {
        if let Some(slot) = stacks.get(usize_from_u32(bit)) {
            slot.set((usize_from_u32(bottom), usize_from_u32(top)));
        }
    });
    FAMILY_SPAN.with(|span| {
        let (lowest, highest) = span.get();
        span.set((
            lowest.min(usize_from_u32(bottom)),
            highest.max(usize_from_u32(top)),
        ));
    });
}

/// The address of the caller's stack top. Inlined, so the address is on the
/// stack of the module the caller's code runs in.
#[inline(always)]
pub(crate) fn address() -> usize {
    let marker = 0_u8;
    std::ptr::from_ref(std::hint::black_box(&marker)).addr()
}

/// Whether the caller's stack has too little left for one more level.
/// `base` is the address where the outermost guarded evaluation began: a
/// native stack is counted from there as if it were wasm's 1 MiB.
#[inline(always)]
pub(crate) fn low(base: usize) -> bool {
    let here = address();
    let (lowest, highest) = FAMILY_SPAN.with(Cell::get);
    let family = if (lowest..highest).contains(&here) {
        family_stack_low(here)
    } else {
        None
    };
    family.unwrap_or_else(|| primary_left(here, base) < EVALUATOR_RESERVE)
}

/// Whether the caller runs in a family whose stack has too little left for one
/// more level; `false` in the primary module's code.
#[inline(always)]
pub(crate) fn family_low() -> bool {
    let here = address();
    let (lowest, highest) = FAMILY_SPAN.with(Cell::get);
    (lowest..highest).contains(&here) && family_stack_low(here).unwrap_or(false)
}

/// Whether the family stack that holds `here` has too little left below it;
/// `None` when no family stack holds it.
#[inline(always)]
fn family_stack_low(here: usize) -> Option<bool> {
    let last = LAST_FOUND.with(Cell::get);
    let (bottom, top) = if (last.0..last.1).contains(&here) {
        last
    } else {
        find_family_stack(here)?
    };
    let reserve = if top - bottom >= EVALUATOR_STACK {
        EVALUATOR_RESERVE
    } else {
        FAMILY_RESERVE
    };

    Some(here - bottom < reserve)
}

#[cold]
#[inline(never)]
fn find_family_stack(here: usize) -> Option<(usize, usize)> {
    let found = FAMILY_STACKS.with(|stacks| {
        stacks
            .iter()
            .map(Cell::get)
            .find(|&(bottom, top)| (bottom..top).contains(&here))
    })?;
    LAST_FOUND.with(|last| last.set(found));

    Some(found)
}

#[cfg(target_arch = "wasm32")]
const fn primary_left(here: usize, _base: usize) -> usize {
    here
}

#[cfg(not(target_arch = "wasm32"))]
const fn primary_left(here: usize, base: usize) -> usize {
    /// The stack wasm gives the engine.
    const STACK_BYTES: usize = 1 << 20;
    STACK_BYTES.saturating_sub(base.abs_diff(here))
}
