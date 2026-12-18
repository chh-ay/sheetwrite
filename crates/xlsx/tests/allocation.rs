//! The cell path allocates nothing per cell: reading or writing a sheet
//! takes the same number of allocations whether it has a thousand cells or
//! a hundred thousand. This test binary's allocator counts every allocation,
//! so it holds one test: a second one would allocate beside it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering};

use sheetwrite_xlsx::{
    Limits, SheetInfo, SheetReader, SheetSource, Visibility, WorkbookWriter, WriteOptions,
};

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call forwards to `System` unchanged; the counter is the only addition.
#[expect(unsafe_code, reason = "the test replaces the global allocator")]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller's contract for `alloc` is the one `System` needs.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `pointer` came from `System.alloc` with this `layout`.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const SMALL_ROWS: u32 = 200;
const LARGE_ROWS: u32 = 20_000;

/// A worksheet of `rows` rows with the five kinds of cell a data sheet has.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: writing to a `String` cannot fail"
)]
fn worksheet(rows: u32) -> String {
    let mut xml = format!("<worksheet xmlns=\"{MAIN}\"><sheetData>");
    for row in 1..=rows {
        write!(
            xml,
            concat!(
                "<row r=\"{0}\"><c r=\"A{0}\"><v>{0}.25</v></c><c r=\"B{0}\" t=\"s\"><v>{0}</v></c>",
                "<c r=\"C{0}\" t=\"inlineStr\"><is><t>text &amp; {0}</t></is></c>",
                "<c r=\"D{0}\" s=\"1\"><f>A{0}*2</f><v>{0}</v></c>",
                "<c r=\"E{0}\" t=\"b\"><v>1</v></c></row>"
            ),
            row
        )
        .unwrap();
    }
    xml + "</sheetData></worksheet>"
}

/// The allocations `work` makes.
fn allocations(work: impl FnOnce()) -> u64 {
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    work();
    ALLOCATIONS.load(Ordering::Relaxed) - before
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a read error fails the test"
)]
fn read(xml: &str) -> u64 {
    let mut reader = SheetReader::new(xml.as_bytes(), "sheet1.xml", &Limits::DEFAULT);
    let mut cells = 0;
    while reader.next_event().unwrap().is_some() {
        cells += 1;
    }
    cells
}

/// Streams the worksheet `xml` from a reader into a workbook writer whose
/// output buffer is large enough from the start.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a read or write error fails the test"
)]
fn copy(xml: &str) {
    let mut output = Vec::with_capacity(xml.len());
    let mut reader = SheetReader::new(xml.as_bytes(), "sheet1.xml", &Limits::DEFAULT);
    let mut writer = WorkbookWriter::new(&mut output, &WriteOptions::DEFAULT);
    let info = SheetInfo {
        name: "Data".to_owned(),
        visibility: Visibility::Visible,
    };
    let mut sink = writer.sheet(info).unwrap();
    reader.copy_to(&mut sink).unwrap();
    sink.finish().unwrap();
    writer.finish().unwrap();
}

/// Reading a hundred times the cells takes not one allocation more, and
/// neither does writing them: the reader's and the writer's buffers reach
/// their size in the first rows and are reused.
#[test]
fn reading_and_writing_allocate_nothing_per_cell() {
    let (small, large) = (worksheet(SMALL_ROWS), worksheet(LARGE_ROWS));
    let small_read = allocations(|| assert!(read(&small) > 0));
    let large_read = allocations(|| assert!(read(&large) > 0));
    assert_eq!(
        large_read, small_read,
        "reading allocated more for a longer sheet"
    );

    let small_copy = allocations(|| copy(&small));
    let large_copy = allocations(|| copy(&large));
    assert_eq!(
        large_copy, small_copy,
        "writing allocated more for a longer sheet"
    );
}
