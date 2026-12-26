//! A literal REGEX pattern compiles once for the formulas that hold it, not
//! once per recalculation, and its program is freed with the last of them.
//! This test binary's allocator counts allocated and live heap bytes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use sheetwrite_engine::host::ChosenClock;
use sheetwrite_engine::host::Clock;
use sheetwrite_engine::CellStore;

static STOPPED_CLOCK: Clock = Clock::new(|| 0.0);

/// Compiles to a program of tens of kilobytes, far above anything else one
/// recalculation of these formulas allocates.
const LARGE_PATTERN: &str = "(alpha|beta){40}";
/// Below the compiled size of `LARGE_PATTERN` by a wide margin.
const RECOMPILE_BYTES: usize = 16 * 1024;
const FORMULAS: usize = 4;

struct CountingAllocator;

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call forwards to `System` unchanged and only adjusts counters.
#[expect(unsafe_code, reason = "the test replaces the global allocator")]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc` is the one `System` needs.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
            ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `pointer` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn set_regex_formulas(store: &mut CellStore, sheet: u32, pattern: &str) {
    for row in 0..FORMULAS {
        store.set_formula(
            sheet,
            row,
            1,
            &format!("=VALUETOTEXT(REGEXTEST($A$1,\"{pattern}\"))"),
            0,
        );
    }
}

fn clear_formulas(store: &mut CellStore, sheet: u32) {
    for row in 0..FORMULAS {
        store.set_number(sheet, row, 1, 0.0, 0);
    }
    store.recompute(sheet);
}

#[test]
fn literal_patterns_compile_once_and_leave_with_their_formulas() {
    let clock = ChosenClock::choose(&STOPPED_CLOCK).expect("the test chooses one clock");
    let mut store = CellStore::for_host(clock, 0);
    let sheet = store.new_sheet(2, FORMULAS).expect("the sheet is small");
    store.set_string(sheet, 0, 0, "alpha", 0);

    // Warm the store's own buffers with a pattern this test does not reuse.
    set_regex_formulas(&mut store, sheet, "warm");
    store.recompute(sheet);
    clear_formulas(&mut store, sheet);
    let before_formulas = LIVE_BYTES.load(Ordering::Relaxed);

    set_regex_formulas(&mut store, sheet, LARGE_PATTERN);
    store.recompute(sheet);
    store.set_string(sheet, 0, 0, "beta", 0);
    let allocated_before_edit = ALLOCATED_BYTES.load(Ordering::Relaxed);
    store.recompute(sheet);
    let edit_allocations = ALLOCATED_BYTES.load(Ordering::Relaxed) - allocated_before_edit;

    assert_eq!(
        store.get_cell(sheet, 0, 1).string().as_deref(),
        Some("FALSE")
    );
    assert!(
        edit_allocations < RECOMPILE_BYTES,
        "the recalculation after an edit allocated {edit_allocations} B"
    );

    clear_formulas(&mut store, sheet);
    let after_formulas = LIVE_BYTES.load(Ordering::Relaxed);
    assert!(
        after_formulas < before_formulas + RECOMPILE_BYTES,
        "{} B stay live after the formulas are gone",
        after_formulas - before_formulas
    );
}
