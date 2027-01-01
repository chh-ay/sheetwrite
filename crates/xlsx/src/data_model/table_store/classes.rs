//! The classes of the objects in a table's store ([MS-XLDM] 2.5), for reading and writing.

pub(in crate::data_model) const COLUMN: &str = "XMRawColumn";
pub(in crate::data_model) const COLUMN_STATISTICS: &str = "XMColumnStats";
pub(in crate::data_model) const SEGMENT: &str = "XMColumnSegment";
pub(in crate::data_model) const ROWS_FILE: &str = "XMRawColumnPartitionDataObject";
/// The ids of a column are its values, scaled. The type of the values follows in `<>`.
pub(in crate::data_model) const SCALE: &str = "XMValueDataDictionary";
/// The distinct values are in a file. Their type follows in `<>`.
pub(in crate::data_model) const DICTIONARY: &str = "XMHashDataDictionary";

/// Runs, and one of several packings for the rows between them.
const HYBRID: &str = "XMHybridRLECompressionInfo";
pub(in crate::data_model) const RUNS: &str = "XMRLECompressionInfo";
/// The packing of the column that numbers the rows: nothing is stored.
pub(in crate::data_model) const ROW_NUMBERS: &str = "XM123CompressionInfo";
/// The bits of a row follow in `<>`.
const BITS_PER_ROW: &str = "XMRENoSplitCompressionInfo";

/// `XMRENoSplitCompressionInfo<12>`
pub(in crate::data_model) fn bits_per_row(bits: u32) -> String {
    format!("{BITS_PER_ROW}<{bits}>")
}

/// The reverse of [`bits_per_row`].
pub(in crate::data_model) fn bits_of(packing: &str) -> Option<u32> {
    let bits = packing.strip_prefix(BITS_PER_ROW)?.strip_prefix('<')?;
    bits.strip_suffix('>')?.parse().ok()
}

/// `XMHybridRLECompressionInfo<class XMRENoSplitCompressionInfo<12>>`
pub(in crate::data_model) fn hybrid(packing: &str) -> String {
    format!("{HYBRID}<class {packing}>")
}

/// The packing in a class as [`hybrid`] writes it, and empty if it can't be read. `None` for
/// another class.
pub(in crate::data_model) fn packing_in(class: &str) -> Option<&str> {
    let inner = class.strip_prefix(HYBRID)?;
    let packing = inner.strip_prefix("<class ");
    Some(
        packing
            .and_then(|text| text.strip_suffix('>'))
            .unwrap_or_default(),
    )
}
