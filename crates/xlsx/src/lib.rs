//! A streaming XLSX reader and writer.
//!
//! A workbook is read as a pull stream and written as a push stream, so
//! neither direction holds a sheet in memory: [`WorkbookReader`] inflates one
//! part at a time and gives each sheet as [`SheetEvent`]s, and
//! [`WorkbookWriter`] deflates each sheet while its cells arrive.
//! [`SheetSource`] and [`SheetSink`] are the seam: whatever holds cells
//! implements them to be saved and loaded.

/// Fails the build when a hot type changes size. Every token and every cell
/// passes through these types, so a layout regression costs every cell of
/// every sheet; measure a change, then update the number. The two-target form
/// covers types that hold a pointer, which is 4 bytes on wasm32 and 8 on
/// native targets.
macro_rules! assert_size {
    ($type:ty, $bytes:expr) => {
        const _: () = assert!(
            std::mem::size_of::<$type>() == $bytes,
            concat!(
                stringify!($type),
                " changed size: measure, then update this number"
            )
        );
    };
    ($type:ty, wasm32: $wasm32:expr, native: $native:expr) => {
        #[cfg(target_arch = "wasm32")]
        assert_size!($type, $wasm32);
        #[cfg(not(target_arch = "wasm32"))]
        assert_size!($type, $native);
    };
}

#[macro_use]
mod record;

mod convert;
mod crc32;
mod error;
mod io;
mod limits;
mod number;
mod opc;
mod problem;
mod reference;
mod schema;
mod sheet;
mod strings;
pub mod styles;
mod workbook;
pub mod worksheet;
mod xml;
mod zip;

pub use error::Error;
pub use error::ErrorKind;
pub use error::FormatFault;
pub use error::Limit;
pub use error::Result;
pub use error::XmlFault;
pub use error::ZipFault;
pub use io::Input;
pub use io::Output;
pub use io::RandomAccess;
pub use io::Seekable;
pub use limits::Limits;
pub use number::number_text;
pub use number::NumberText;
pub use problem::Problem;
pub use problem::ProblemCode;
pub use problem::Severity;
pub use record::Namespaces;
pub use record::RawElement;
pub use record::Valued;
pub use reference::CellAddress;
pub use reference::CellRange;
pub use sheet::reader::SheetReader;
pub use sheet::writer::SheetWriter;
pub use sheet::Cell;
pub use sheet::Formula;
pub use sheet::FormulaKind;
pub use sheet::Row;
pub use sheet::SheetEvent;
pub use sheet::SheetSink;
pub use sheet::SheetSource;
pub use sheet::Value;
pub use strings::SharedStrings;
pub use strings::StringTable;
pub use workbook::external::ExternalBook;
pub use workbook::external::ExternalCell;
pub use workbook::external::ExternalSheet;
pub use workbook::external::ExternalValue;
pub use workbook::reader::PartReader;
pub use workbook::reader::PartSheetReader;
pub use workbook::reader::WorkbookReader;
pub use workbook::writer::WorkbookWriter;
pub use workbook::writer::WriteOptions;
pub use workbook::writer::DYNAMIC_ARRAY_CELL_METADATA;
pub use workbook::CopiedPart;
pub use workbook::DefinedName;
pub use workbook::SheetInfo;
pub use workbook::Visibility;
pub use workbook::Workbook;
pub use workbook::WorkbookProperties;
pub use zip::reader::Archive;
pub use zip::reader::Entry;
pub use zip::reader::EntryReader;
pub use zip::reader::Inflation;
pub use zip::reader::StoredEntry;

/// Copies a workbook from `reader` to `output`: every sheet's rows and cells
/// stream from the reader into the writer, and the shared strings, the
/// defined names, the styles and the theme go with them. What this crate
/// does not model yet (merges, tables, drawings and the like) is left out.
pub fn copy_workbook<R: RandomAccess, O: Output>(
    reader: &mut WorkbookReader<R>,
    output: O,
    options: &WriteOptions,
) -> Result<O> {
    let mut writer = WorkbookWriter::new(output, options);
    let workbook = reader.workbook().clone();
    for (index, info) in (0_u32..).zip(workbook.sheets) {
        let mut sink = writer.sheet(info)?;
        if let Some(mut source) = reader.sheet(index)? {
            copy_sheet(&mut source, &mut sink)?;
        }
        sink.finish()?;
    }
    let strings = reader.shared_strings()?;
    if strings.count() > 0 {
        writer.shared_strings(&strings)?;
    }
    if let Some(styles) = reader.styles()? {
        writer.styles(&styles)?;
    }
    if let Some(mut input) = reader.copied_part(CopiedPart::Theme)? {
        writer.copy_part(CopiedPart::Theme, &mut input)?;
    }
    for name in workbook.defined_names {
        writer.defined_name(name);
    }
    writer.properties(workbook.namespaces, workbook.properties);
    writer.finish()
}

/// Copies one sheet: its rows and cells, and what the worksheet says besides them.
fn copy_sheet<I: Input, O: Output>(
    source: &mut SheetReader<I>,
    sink: &mut SheetWriter<'_, O>,
) -> Result<()> {
    let mut described = false;
    while let Some(event) = source.next_event()? {
        match event {
            SheetEvent::Row(row) if !described => {
                described = true;
                sink.describe(source.worksheet().clone());
                sink.event(&SheetEvent::Row(row))?;
            }
            SheetEvent::Dimension(_) | SheetEvent::Row(_) | SheetEvent::Cell(_) => {
                sink.event(&event)?;
            }
        }
    }
    sink.describe(source.worksheet().clone());
    Ok(())
}
