//! Conditional-format formulas evaluate at each visible cell without copying
//! their parsed formula or allocating for their function calls, so a window
//! read allocates the same number of times however many cells its rules
//! cover. This test binary's allocator counts allocations.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use sheetwrite_engine::{CellStore, ChosenClock, Clock, MadeBy};

static STOPPED_CLOCK: Clock = Clock::new(|| 0.0);

const COLS: u32 = 100;
const ROWS: u32 = 1_000;
/// Relative, mixed and absolute cells, a range, and calls of `AND` and
/// `MOD`, whose argument lists the window's evaluation reuses from cell to
/// cell.
const FORMULAS: [&str; 4] = [
    "=A1>$A$2",
    "=$A1+B$1>C2",
    "=SUM($A1:$C1)>12",
    "=AND(A1>B1,MOD(ROW(),2)=1)",
];

struct CountingAllocator;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call forwards to `System` unchanged and only counts.
#[expect(unsafe_code, reason = "the test replaces the global allocator")]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller's `layout` contract passes on to `System` unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `alloc` above, so from `System`, with `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: the sheet's size always fits in usize, and a failure fails the test"
)]
fn store_with_rules() -> (CellStore, u32) {
    let clock = ChosenClock::choose(&STOPPED_CLOCK).unwrap();
    let mut store = CellStore::for_host(clock, 0);
    let sheet = store
        .new_sheet(
            usize::try_from(COLS).unwrap(),
            usize::try_from(ROWS).unwrap(),
        )
        .unwrap();
    for row in 0..ROWS {
        for column in 0..COLS {
            store.set_number(
                sheet,
                usize::try_from(row).unwrap(),
                usize::try_from(column).unwrap(),
                f64::from((row * 7 + column * 3) % 10),
                0,
            );
        }
    }
    store.set_sheet_name(sheet, "s1", "Data");
    let formulas = FORMULAS
        .iter()
        .map(|source| format!(r#"{{"formula":"{source}"}}"#));
    let greater = std::iter::once(r#"{"cellValue":{"greater":4}}"#.to_owned());
    let formats: Vec<_> = (1..)
        .zip(formulas.chain(greater))
        .map(|(priority, condition)| {
            format!(
                r#"{{"type":"conditionalFormat","sheetId":"s1","put":{{"id":"c{priority}","areas":["A1:CV{ROWS}"],"priority":{priority},"condition":{condition},"style":{{}}}}}}"#
            )
        })
        .collect();
    let answer = store.change_objects_made_by(&format!("[{}]", formats.join(",")), MadeBy::Peer);
    assert!(!answer.contains("refused"), "{answer}");
    (store, sheet)
}

/// Allocations of one window read over `rows` rows, and its packed bytes.
fn window_allocations(
    store: &CellStore,
    sheet: u32,
    rows: usize,
    columns: &[u32],
) -> (usize, Vec<u8>) {
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    let mut view = store.get_window(sheet, 0, rows, columns);
    let allocations = ALLOCATIONS.load(Ordering::Relaxed) - before;
    (allocations, view.take_packed())
}

#[test]
fn window_reads_allocate_independently_of_covered_cells() {
    let (store, sheet) = store_with_rules();
    let cols: Vec<u32> = (0..COLS).collect();
    // Warm any buffer the first evaluation sizes.
    let _ = window_allocations(&store, sheet, 10, &cols);

    let (small, small_packed) = window_allocations(&store, sheet, 10, &cols);
    let (large, large_packed) =
        window_allocations(&store, sheet, usize::try_from(ROWS).unwrap(), &cols);
    assert!(
        small_packed.len() < large_packed.len(),
        "both reads return their windows"
    );
    assert_eq!(
        small, large,
        "a 1,000-cell read allocated {small} times, a 100,000-cell read {large} times"
    );
}
