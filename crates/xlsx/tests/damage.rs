//! Damaged files: a cut or altered workbook gives an error or a workbook,
//! and never a panic or a hang.

use std::path::Path;

use sheetwrite_xlsx::{copy_workbook, Limits, Result, SheetSource, WorkbookReader, WriteOptions};

/// A multiplier and an increment of a 64-bit linear congruential generator:
/// the same damage on every run, with no dependency.
const STEP_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const STEP_INCREMENT: u64 = 1_442_695_040_888_963_407;
const ALTERED_FILES: usize = 4_000;

/// Reads everything the crate reads of `package`.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a sheet index always fits in `u32` here"
)]
fn read_everything(package: &[u8]) -> Result<u64> {
    let mut reader = WorkbookReader::open(package, Limits::DEFAULT)?;
    let mut events = u64::from(reader.shared_strings()?.count());
    for index in 0..reader.workbook().sheets.len() {
        let Some(mut sheet) = reader.sheet(u32::try_from(index).unwrap())? else {
            continue;
        };
        while sheet.next_event()?.is_some() {
            events += 1;
        }
    }
    Ok(events)
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a missing fixture fails the test"
)]
fn fixture(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/xlsx/test/fixtures");
    std::fs::read(folder.join(name)).unwrap()
}

/// Every prefix of a workbook, and thousands of copies with one byte
/// changed, are read to the end without a panic; the undamaged file reads,
/// and no prefix does, because the archive's directory is at its end.
/// Covers a file Excel wrote and the same file as this crate writes it.
#[test]
fn cut_and_altered_workbooks_never_panic() {
    let original = fixture("shared-formula.xlsx");
    let mut reader = WorkbookReader::open(original.as_slice(), Limits::DEFAULT).unwrap();
    let rewritten = copy_workbook(&mut reader, Vec::new(), &WriteOptions::DEFAULT).unwrap();

    for package in [original, rewritten] {
        let events = read_everything(&package).unwrap();
        assert!(events > 0, "the undamaged workbook has cells");
        for length in 0..package.len() {
            assert!(
                read_everything(&package[..length]).is_err(),
                "prefix of {length} bytes"
            );
        }

        let mut state = STEP_INCREMENT;
        let mut altered = package.clone();
        let length = u64::try_from(package.len()).unwrap();
        for _ in 0..ALTERED_FILES {
            state = state
                .wrapping_mul(STEP_MULTIPLIER)
                .wrapping_add(STEP_INCREMENT);
            // The high bits of the generator are its best ones.
            let index = usize::try_from((state >> 24) % length).unwrap();
            let kept = altered[index];
            altered[index] = state.to_be_bytes()[0];
            // Either outcome is fine; the read must only return.
            let _outcome = read_everything(&altered);
            altered[index] = kept;
        }
    }
}
