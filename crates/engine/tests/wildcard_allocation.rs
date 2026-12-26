//! A wildcard pattern whose tokens cannot be allocated fails its formula with
//! `#NUM!` instead of aborting the engine. This test binary's allocator refuses
//! every allocation above `MAX_ALLOCATION_BYTES`, standing in for a nearly
//! full WebAssembly memory.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;

use sheetwrite_engine::host::ChosenClock;
use sheetwrite_engine::host::Clock;
use sheetwrite_engine::CellStore;

static STOPPED_CLOCK: Clock = Clock::new(|| 0.0);

/// Below the 131,068 bytes that the four-byte tokens of a 32,767-character
/// pattern need, above every other allocation the test makes.
const MAX_ALLOCATION_BYTES: usize = 100 * 1024;
/// `"*"&A1` cuts this text to Excel's longest text, 32,767 characters, so the
/// pattern is the longest a formula can build. XLOOKUP and XMATCH take it;
/// SEARCH, MATCH and the criteria functions refuse text over 255 characters
/// before building a pattern.
const TEXT_CHARS: usize = 40_000;

struct CappedAllocator;

// SAFETY: every call forwards to `System` unchanged, except that a request
// above the cap returns null, which `GlobalAlloc` allows for any failure.
#[expect(unsafe_code, reason = "the test replaces the global allocator")]
unsafe impl GlobalAlloc for CappedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() > MAX_ALLOCATION_BYTES {
            null_mut()
        } else {
            // SAFETY: the caller's contract for `alloc` is the one `System` needs.
            unsafe { System.alloc(layout) }
        }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CappedAllocator = CappedAllocator;

#[test]
fn unallocatable_wildcard_patterns_give_num_errors() {
    let clock = ChosenClock::choose(&STOPPED_CLOCK).expect("the test chooses one clock");
    let mut store = CellStore::for_host(clock, 0);
    let sheet = store.new_sheet(4, 1).expect("the sheet is small");
    store.set_string(sheet, 0, 0, &"a".repeat(TEXT_CHARS), 0);
    store.set_string(sheet, 0, 1, "b", 0);
    store.set_formula(sheet, 0, 2, "=XMATCH(\"*\"&A1,B1,2)", 0);
    store.set_formula(sheet, 0, 3, "=XLOOKUP(\"*\"&A1,B1,B1,,2)", 0);
    store.recompute(sheet);

    for col in [2, 3] {
        assert_eq!(
            store.get_cell(sheet, 0, col).string().as_deref(),
            Some("#NUM!")
        );
    }
}
