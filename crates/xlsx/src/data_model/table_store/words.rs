//! The words of a table's store: objects with a class, whose properties have a type each, and what
//! the store says of segments, statistics and packings ([MS-XLDM] 2.5).

use super::classes as class;
use crate::data_model::column_files::packing::{id_of, BLANK_ID};
use crate::error::Result;
use crate::xml::writer::{Element, OpenTag, XmlValue};

const NAMESPACES: &str = concat!(
    r#" xmlns="http://schemas.microsoft.com/analysisservices/imbi""#,
    r#" xmlns:xsd="http://www.w3.org/2001/XMLSchema""#,
    r#" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#,
);

pub(super) const LONG: &str = "xsd:long";
pub(super) const INT: &str = "xsd:int";

/// The properties of an object. Each says the type of its value.
pub(super) struct Properties<'e>(Element<'e>);

impl Properties<'_> {
    pub(super) fn long(&mut self, name: &'static str, value: impl XmlValue) -> &mut Self {
        self.typed(name, LONG, value)
    }

    pub(super) fn int(&mut self, name: &'static str, value: impl XmlValue) -> &mut Self {
        self.typed(name, INT, value)
    }

    pub(super) fn boolean(&mut self, name: &'static str, is_true: bool) -> &mut Self {
        self.typed(name, "xsd:boolean", if is_true { "true" } else { "false" })
    }

    pub(super) fn typed(
        &mut self,
        name: &'static str,
        value_type: &str,
        value: impl XmlValue,
    ) -> &mut Self {
        let tag = self.0.child(name);
        tag.attribute("xsi:type", value_type).text(value);
        self
    }

    pub(super) fn text(&mut self, name: &'static str, value: &str) -> &mut Self {
        self.0.field(name, value);
        self
    }

    pub(super) fn fixed(&mut self, xml: &'static str) -> &mut Self {
        self.0.fixed(xml);
        self
    }
}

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

    /// `distinct_type` is [`INT`] for a column and [`LONG`] for a segment.
    pub(super) fn write_into(&self, properties: &mut Properties<'_>, distinct_type: &str) {
        properties
            .typed("DistinctStates", distinct_type, self.distinct)
            .int("MinDataID", self.lowest_id)
            .int("MaxDataID", self.highest_id)
            .int("OriginalMinSegmentDataID", self.original_lowest_id)
            .long("RLESortOrder", -1_i8)
            .long("RowCount", self.row_count)
            .boolean("HasNulls", self.has_blanks)
            .long("RLERuns", 0_u8)
            .long("OthersRLERuns", self.run_count);
    }
}

impl Segment<'_> {
    pub(super) fn write_into(&self, segments: &mut Element<'_>) {
        let mut segment = plain_object(segments, class::SEGMENT);
        properties(&mut segment)
            .long("Records", self.row_count)
            .long("Mask", u8::from(self.is_blank));

        let mut members = segment.child("Members").content();
        member(&mut members, "SubSegment", |part| {
            write_packed_rows(part, self.row_count, self.packing, self.first);
        });
        member(&mut members, "CompressionInfo", |part| {
            self.write_runs_and_packing(part);
        });
        write_segment_statistics(&mut members, &self.statistics);
    }

    fn write_runs_and_packing(&self, parent: &mut Element<'_>) {
        let mut hybrid = plain_object(parent, &class::hybrid(self.packing));
        let mut parts = hybrid.child("Members").content();
        member(&mut parts, "RLECompression", |part| {
            properties(&mut plain_object(part, class::RUNS))
                .long("BookmarkBits", self.bookmark_bits)
                .long("StorageAllocSize", 32_u8)
                .long("StorageUsedSize", self.used_words)
                .boolean("SegmentNeedsResizing", false);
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
    let mut segment = plain_object(parent, class::SEGMENT);
    properties(&mut segment)
        .long("Records", row_count)
        .long("Mask", 0_u8);

    let mut members = segment.child("Members").content();
    write_packing(&mut members, "CompressionInfo", packing, first);
    write_segment_statistics(&mut members, &Statistics::NONE);
}

fn write_packing(members: &mut Element<'_>, name: &str, packing: &str, first: i32) {
    member(members, name, |part| {
        properties(&mut plain_object(part, packing)).int("Min", first);
    });
}

fn write_segment_statistics(members: &mut Element<'_>, statistics: &Statistics) {
    member(members, "ColumnSegmentStats", |part| {
        let mut object = plain_object(part, "XMColumnSegmentStats");
        statistics.write_into(&mut properties(&mut object), LONG);
    });
}

pub(super) fn write_table_statistics(members: &mut Element<'_>) {
    member(members, "TableStats", |part| {
        properties(&mut plain_object(part, "XMTableStats"))
            .long("SegmentSize", 0_u8)
            .int("Usage", 0_u8);
    });
}

pub(super) fn write_map_of_one(parent: &mut Element<'_>, record_count: usize) {
    properties(&mut plain_object(parent, "XMSegment1Map")).long("Records", record_count);
}

pub(super) fn write_equal_map(parent: &mut Element<'_>, class: &str, sizes: SegmentSizes) {
    properties(&mut plain_object(parent, class))
        .long("Segments", sizes.segment_count)
        .long("Records", sizes.record_count)
        .long("RecordsPerSegment", sizes.records_per_segment);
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
    properties(&mut store)
        .int("Version", 0_u8)
        .long("Settings", settings)
        .long("RIViolationCount", 0_u8);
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

pub(super) fn properties<'e>(object: &'e mut Element<'_>) -> Properties<'e> {
    Properties(object.child("Properties").content())
}

pub(super) fn member(members: &mut Element<'_>, name: &str, write: impl FnOnce(&mut Element<'_>)) {
    let mut element = members.child("Member").content();
    element.field("Name", name);
    write(&mut element);
}

pub(super) fn collection<T>(
    collections: &mut Element<'_>,
    name: &str,
    write: impl FnOnce(&mut Element<'_>) -> T,
) -> T {
    let mut element = collections.child("Collection").content();
    element.field("Name", name);
    write(&mut element)
}
