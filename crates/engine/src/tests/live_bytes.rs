//! Heap bytes that the running test holds, to show that repeated edits keep none, and
//! the most that a step needed meanwhile.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct CountingAllocator;

thread_local! {
    /// Each test has a thread of its own, so other tests don't count here.
    static LIVE_BYTES: Cell<usize> = const { Cell::new(0) };
    static MOST_BYTES: Cell<usize> = const { Cell::new(0) };
}

/// Heap bytes that this thread has allocated and not freed.
pub(crate) fn live_bytes() -> usize {
    LIVE_BYTES.get()
}

/// The most heap bytes that `work` held at one time, beyond those from before it.
pub(crate) fn most_bytes(work: impl FnOnce()) -> usize {
    let before = live_bytes();
    MOST_BYTES.set(before);
    work();
    MOST_BYTES.get() - before
}

// SAFETY: every call forwards to `System` unchanged and only adjusts a counter
// that needs no allocation itself.
#[expect(unsafe_code, reason = "the tests replace the global allocator")]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE_BYTES.get().wrapping_add(layout.size());
        LIVE_BYTES.set(live);
        MOST_BYTES.set(MOST_BYTES.get().max(live));
        // SAFETY: the caller's contract for `alloc` is the one `System` needs.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE_BYTES.set(LIVE_BYTES.get().wrapping_sub(layout.size()));
        // SAFETY: `pointer` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;
