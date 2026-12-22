//! The REGEX functions keep no compiled pattern after their formula is gone.
//! Count only the engine's test thread: libtest allocates on its runner thread
//! concurrently, even when this binary has only one test. The exact live-byte
//! comparison must not include that unrelated work.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use sheetwrite_engine::{CellStore, ChosenClock, Clock};

static STOPPED_CLOCK: Clock = Clock::new(|| 0.0);

/// Patterns that each compile to a distinct program of about 33 KB.
const PATTERNS: [&str; 3] = ["(alpha|beta){40}", "(gamma|delta){40}", "(kappa|sigma){40}"];

struct CountingAllocator;

thread_local! {
    /// Live bytes this thread allocated. Wrapping, because one thread can free
    /// what another allocated; only the test thread's difference is compared.
    static LIVE_BYTES: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call forwards to `System` unchanged and only adjusts a counter.
#[expect(unsafe_code, reason = "the test replaces the global allocator")]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc` is the one `System` needs.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            LIVE_BYTES.with(|bytes| bytes.set(bytes.get().wrapping_add(layout.size())));
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE_BYTES.with(|bytes| bytes.set(bytes.get().wrapping_sub(layout.size())));
        // SAFETY: `pointer` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Builds a workbook with one formula per REGEX function, all using
/// `pattern`, recalculates it, checks its results and drops it.
#[expect(
    clippy::expect_used,
    reason = "a failure here is a failure of the test"
)]
fn evaluate_and_drop(pattern: &str) {
    let clock = ChosenClock::choose(&STOPPED_CLOCK).expect("the test chooses one clock");
    let mut store = CellStore::for_host(clock, 0);
    let sheet = store.new_sheet(1, 3).expect("the sheet is small");
    store.set_formula(
        sheet,
        0,
        0,
        &format!("=VALUETOTEXT(REGEXTEST(\"x\",\"{pattern}\"))"),
        0,
    );
    store.set_formula(
        sheet,
        1,
        0,
        &format!("=REGEXREPLACE(\"x\",\"{pattern}\",\"y\")"),
        0,
    );
    store.set_formula(
        sheet,
        2,
        0,
        &format!("=IFNA(REGEXEXTRACT(\"x\",\"{pattern}\"),\"none\")"),
        0,
    );

    store.recompute(sheet);

    assert_eq!(
        store.get_cell(sheet, 0, 0).string().as_deref(),
        Some("FALSE"),
        "the REGEXTEST result"
    );
    assert_eq!(
        store.get_cell(sheet, 1, 0).string().as_deref(),
        Some("x"),
        "the REGEXREPLACE result"
    );
    assert_eq!(
        store.get_cell(sheet, 2, 0).string().as_deref(),
        Some("none"),
        "the REGEXEXTRACT result"
    );
}

#[test]
fn regex_memory_is_released_with_the_formula() {
    evaluate_and_drop(PATTERNS[0]);
    let settled = LIVE_BYTES.with(Cell::get);

    for pattern in &PATTERNS[1..] {
        evaluate_and_drop(pattern);
    }

    assert_eq!(LIVE_BYTES.with(Cell::get), settled);
}
