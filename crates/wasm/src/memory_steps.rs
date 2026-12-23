//! JavaScriptCore can copy the whole WebAssembly memory each time it grows. It does so once a page
//! or process has many of them, and hundreds of small steps then take a minute. So the memory
//! grows in steps that are a share of its size.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

use core::arch::wasm32::memory_size;
use wasm_bindgen::prelude::*;

const MEBIBYTE: usize = 1_048_576;
const PAGE_BYTES: usize = 65_536;
const STEP_SHARE: usize = 8;
const STEP_PAGES_MAX: usize = 1_024;

/// The memory's size after its last step.
static PAGES: AtomicUsize = AtomicUsize::new(0);

const PAGES_MAX: usize = 65_536;

/// Whether the memory has room for so many mebibytes more, in blocks of one each. The engine keeps
/// the memory that this makes it take, so ask only when the space is needed next. A no takes at
/// most one step.
#[wasm_bindgen(js_name = hasRoomFor)]
#[must_use]
pub fn has_room_for(mebibytes: usize) -> bool {
    let mut blocks = Vec::new();
    if blocks.try_reserve_exact(mebibytes).is_err() {
        return false;
    }

    (0..mebibytes).all(|taken| {
        let pages = memory_size::<0>();
        let mut block = Vec::<u8>::new();
        let fits = block.try_reserve_exact(MEBIBYTE).is_ok();
        // Without it the compiler may leave the unused blocks out.
        blocks.push(black_box(block));
        // Once the memory grows, no free block is left in it: the rest has to be new.
        let is_free_space_used = memory_size::<0>() != pages;
        let pages_to_come = (mebibytes - taken) * MEBIBYTE.div_euclid(PAGE_BYTES);
        fits && !(is_free_space_used && pages_to_come > PAGES_MAX - pages)
    })
}

struct SteppedAllocator;

#[global_allocator]
static ALLOCATOR: SteppedAllocator = SteppedAllocator;

// SAFETY: every call goes to `System` unchanged. `grow_ahead` only allocates and frees a block of
// its own in between.
#[expect(unsafe_code, reason = "replaces the global allocator")]
unsafe impl GlobalAlloc for SteppedAllocator {
    // Copied into each place that allocates or frees, these made the first module 25 KB larger.
    #[inline(never)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps the contract of `alloc`.
        let block = unsafe { System.alloc(layout) };
        grow_ahead();
        block
    }

    #[inline(never)]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps the contract of `alloc_zeroed`.
        let block = unsafe { System.alloc_zeroed(layout) };
        grow_ahead();
        block
    }

    #[inline(never)]
    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller keeps the contract of `realloc`.
        let moved = unsafe { System.realloc(block, layout, size) };
        grow_ahead();
        moved
    }

    #[inline(never)]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps the contract of `dealloc`.
        unsafe { System.dealloc(block, layout) }
    }
}

#[inline]
fn grow_ahead() {
    if memory_size::<0>() != PAGES.load(Ordering::Relaxed) {
        take_step();
    }
}

/// `System` keeps a freed block for later allocations, so taking and freeing one makes the memory
/// larger at once.
#[cold]
#[inline(never)]
#[expect(
    unsafe_code,
    reason = "allocates through `System`; see the safety comment"
)]
fn take_step() {
    let is_first = PAGES.load(Ordering::Relaxed) == 0;
    let pages = memory_size::<0>()
        .div_euclid(STEP_SHARE)
        .min(STEP_PAGES_MAX);
    if let (false, Ok(layout)) = (is_first, Layout::from_size_align(pages * PAGE_BYTES, 16)) {
        if layout.size() > 0 {
            // SAFETY: the size isn't zero, and the block is freed with the layout it was taken with.
            unsafe {
                let block = System.alloc(layout);
                if !block.is_null() {
                    System.dealloc(block, layout);
                }
            }
        }
    }

    PAGES.store(memory_size::<0>(), Ordering::Relaxed);
}
