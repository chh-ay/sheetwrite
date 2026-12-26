//! The words of a table's store: objects with a class, whose properties have a type each, and what
//! the store says of segments, statistics and packings ([MS-XLDM] 2.5).

use super::packing::{id_of, BLANK_ID};
use crate::error::Result;
use crate::xml::writer::{Element, OpenTag, XmlValue};

const NAMESPACES: &str = concat!(
    r#" xmlns="http://schemas.microsoft.com/analysisservices/imbi""#,
    r#" xmlns:xsd="http://www.w3.org/2001/XMLSchema""#,
    r#" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#,
);

pub(super) const LONG: &str = "xsd:long";
pub(super) const INT: &str = "xsd:int";
pub(super) const BOOLEAN: &str = "xsd:boolean";

/// What a store says about the ids of a column or a segment.
pub(super) struct Statistics {
    pub(super) distinct: usize,
    pub(super) lowest_id: i32,
    pub(super) highest_id: i32,
    pub(super) original_lowest_id: i32,
    pub(super) row_count: usize,
    pub(super) has_blanks: bool,
    pub(super) run_count: u8,
}

pub(super) struct Segment<'a> {
    pub(super) row_count: usize,
    pub(super) is_blank: bool,
    pub(super) packing: &'a str,
    /// What a packed 0 stands for.
    pub(super) first: i32,
    pub(super) bookmark_bits: u8,
    pub(super) used_words: u8,
    pub(super) statistics: Statistics,
}

/// How the records of a store are cut into segments of one size.
#[derive(Clone, Copy)]
pub(super) struct SegmentSizes {
    pub(super) segment_count: usize,
    pub(super) record_count: usize,
    pub(super) records_per_segment: usize,
}

impl Statistics {
    /// Excel counts nothing in a column that nobody sees.
    pub(super) const NONE: Self = Self {
        distinct: 0,
        lowest_id: BLANK_ID,
        highest_id: BLANK_ID,
        original_lowest_id: BLANK_ID,
        row_count: 0,
        has_blanks: false,
        run_count: 0,
    };

    pub(super) fn of_row_numbers(first_row: usize, row_count: usize) -> Self {
        Self {
            lowest_id: id_of(first_row),
            highest_id: id_of(first_row + row_count) - 1,
            row_count,
            ..Self::NONE
        }
    }

    pub(super) fn write_into(&self, properties: &mut Element<'_>, distinct_type: &str) {
        property(properties, "DistinctStates", distinct_type, self.distinct);
        property(properties, "MinDataID", INT, self.lowest_id);
        property(properties, "MaxDataID", INT, self.highest_id);
        let original = self.original_lowest_id;
        property(properties, "OriginalMinSegmentDataID", INT, original);
        property(properties, "RLESortOrder", LONG, -1_i8);
        property(properties, "RowCount", LONG, self.row_count);
        property(properties, "HasNulls", BOOLEAN, truth(self.has_blanks));
        property(properties, "RLERuns", LONG, 0_u8);
        property(properties, "OthersRLERuns", LONG, self.run_count);
    }
}

impl Segment<'_> {
    pub(super) fn write_into(&self, segments: &mut Element<'_>) {
        let mut segment = plain_object(segments, "XMColumnSegment");
        properties(&mut segment, |properties| {
            property(properties, "Records", LONG, self.row_count);
            property(properties, "Mask", LONG, u8::from(self.is_blank));
        });

        let mut members = segment.child("Members").content();
        named(&mut members, "Member", "SubSegment", |member| {
            write_packed_rows(member, self.row_count, self.packing, self.first);
        });
        named(&mut members, "Member", "CompressionInfo", |member| {
            self.write_runs_and_packing(member);
        });
        write_segment_statistics(&mut members, &self.statistics);
    }

    fn write_runs_and_packing(&self, member: &mut Element<'_>) {
        let class = format!("XMHybridRLECompressionInfo<class {}>", self.packing);
        let mut hybrid = plain_object(member, &class);
        let mut parts = hybrid.child("Members").content();
        named(&mut parts, "Member", "RLECompression", |part| {
            let mut runs = plain_object(part, "XMRLECompressionInfo");
            properties(&mut runs, |properties| {
                property(properties, "BookmarkBits", LONG, self.bookmark_bits);
                property(properties, "StorageAllocSize", LONG, 32_u8);
                property(properties, "StorageUsedSize", LONG, self.used_words);
                property(properties, "SegmentNeedsResizing", BOOLEAN, "false");
            });
        });
        write_packing(&mut parts, "SubCompression", self.packing, self.first);
    }
}

/// A segment whose rows are only packed, without runs.
pub(super) fn write_packed_rows(
    parent: &mut Element<'_>,
    row_count: usize,
    packing: &str,
    first: i32,
) {
    let mut segment = plain_object(parent, "XMColumnSegment");
    properties(&mut segment, |properties| {
        property(properties, "Records", LONG, row_count);
        property(properties, "Mask", LONG, 0_u8);
    });

    let mut members = segment.child("Members").content();
    write_packing(&mut members, "CompressionInfo", packing, first);
    write_segment_statistics(&mut members, &Statistics::NONE);
}

pub(super) fn write_packing(
    members: &mut Element<'_>,
    name: &'static str,
    packing: &str,
    first: i32,
) {
    named(members, "Member", name, |member| {
        properties(&mut plain_object(member, packing), |properties| {
            property(properties, "Min", INT, first);
        });
    });
}

pub(super) fn write_segment_statistics(members: &mut Element<'_>, statistics: &Statistics) {
    named(members, "Member", "ColumnSegmentStats", |member| {
        let mut object = plain_object(member, "XMColumnSegmentStats");
        properties(&mut object, |properties| {
            statistics.write_into(properties, LONG)
        });
    });
}

pub(super) fn write_table_statistics(members: &mut Element<'_>) {
    named(members, "Member", "TableStats", |member| {
        properties(&mut plain_object(member, "XMTableStats"), |properties| {
            property(properties, "SegmentSize", LONG, 0_u8);
            property(properties, "Usage", INT, 0_u8);
        });
    });
}

pub(super) fn write_map_of_one(parent: &mut Element<'_>, record_count: usize) {
    properties(&mut plain_object(parent, "XMSegment1Map"), |properties| {
        property(properties, "Records", LONG, record_count);
    });
}

pub(super) fn write_equal_map(parent: &mut Element<'_>, class: &str, sizes: SegmentSizes) {
    properties(&mut plain_object(parent, class), |properties| {
        property(properties, "Segments", LONG, sizes.segment_count);
        property(properties, "Records", LONG, sizes.record_count);
        property(
            properties,
            "RecordsPerSegment",
            LONG,
            sizes.records_per_segment,
        );
    });
}

pub(super) fn store_xml(
    name: &str,
    settings: u32,
    write_content: impl FnOnce(&mut Element<'_>) -> Result<()>,
) -> Result<String> {
    let mut xml = String::new();
    let tag = OpenTag::new(&mut xml, "XMObject")
        .attribute_piece(NAMESPACES)
        .attribute("class", "XMSimpleTable")
        .attribute("name", name);
    let mut store = first_version(tag);
    properties(&mut store, |properties| {
        property(properties, "Version", INT, 0_u8);
        property(properties, "Settings", LONG, settings);
        property(properties, "RIViolationCount", LONG, 0_u8);
    });
    write_content(&mut store)?;

    store.end();
    Ok(xml)
}

pub(super) fn object<'e>(parent: &'e mut Element<'_>, class: &str) -> OpenTag<'e> {
    parent.child("XMObject").attribute("class", class)
}

pub(super) fn first_version(tag: OpenTag<'_>) -> Element<'_> {
    tag.attribute("ProviderVersion", 0_u8).content()
}

/// An object without a name.
pub(super) fn plain_object<'e>(parent: &'e mut Element<'_>, class: &str) -> Element<'e> {
    first_version(object(parent, class))
}

pub(super) fn properties(object: &mut Element<'_>, write: impl FnOnce(&mut Element<'_>)) {
    write(&mut object.child("Properties").content());
}

/// A `Member` or a `Collection`, whose name is an element of its own.
pub(super) fn named<T>(
    parent: &mut Element<'_>,
    kind: &'static str,
    name: &str,
    write: impl FnOnce(&mut Element<'_>) -> T,
) -> T {
    let mut element = parent.child(kind).content();
    element.child("Name").text(name);
    write(&mut element)
}

pub(super) fn property(
    properties: &mut Element<'_>,
    name: &'static str,
    value_type: &str,
    value: impl XmlValue,
) {
    let tag = properties.child(name);
    tag.attribute("xsi:type", value_type).text(value);
}

pub(super) fn packing_class(bits_per_row: u32) -> String {
    format!("XMRENoSplitCompressionInfo<{bits_per_row}>")
}

pub(super) const fn truth(is_true: bool) -> &'static str {
    if is_true {
        "true"
    } else {
        "false"
    }
}
