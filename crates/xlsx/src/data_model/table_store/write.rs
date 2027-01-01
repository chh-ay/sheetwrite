//! Writes `<table>.0.tbl.xml`, which says how the columns of a table are stored, and the stores of
//! the same form behind it: the order of a column's values, the rows of a relationship and the
//! members of a hierarchy.

use std::ops::RangeInclusive;

use sheetwrite_document::PackedColumn;

use super::words::{
    collection, first_version, member, object, plain_object, properties, store_xml,
    write_equal_map, write_map_of_one, write_packed_rows, write_table_statistics, Properties,
    Segment, SegmentSizes, Statistics, INT,
};
use super::{classes as class, CALCULATED};
use crate::data_model::column_files::packing::{
    id_of, NewColumn, NewSegment, NewValues, OrderLayout, BLANK_ID, SEGMENT_ROWS,
};
use crate::data_model::new_model::PlaceNames;
use crate::error::Result;
use crate::xml::writer::Element;

/// The bits of `Settings` that each column with values has.
const USUAL_SETTINGS: u32 = 1025;
/// The lowest id of a column without values.
const NO_ID: i32 = i32::MIN;

pub(in crate::data_model) struct TableStore<'a> {
    pub(in crate::data_model) table: &'a str,
    /// Excel's own column, which numbers the rows.
    pub(in crate::data_model) row_number: &'a str,
    pub(in crate::data_model) segment_sizes: &'a [usize],
}

/// A column with values.
pub(in crate::data_model) struct ValueColumn<'a> {
    pub(in crate::data_model) table: &'a str,
    pub(in crate::data_model) name: &'a str,
    pub(in crate::data_model) is_calculated: bool,
    pub(in crate::data_model) role: Role,
    /// The number of its type in OLE DB.
    pub(in crate::data_model) type_number: u8,
    pub(in crate::data_model) values: &'a NewColumn<'a>,
    pub(in crate::data_model) segments: &'a [NewSegment],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::data_model) enum Role {
    /// It names each row once: the one side of a relationship, or the dates of a date table.
    PrimaryKey,
    ForeignKey,
    Plain,
}

/// A column that the model needs beside those with values, such as the place of each id.
pub(in crate::data_model) struct HelperColumn {
    pub(in crate::data_model) name: &'static str,
    pub(in crate::data_model) settings: u32,
    pub(in crate::data_model) is_of_hierarchy: bool,
    pub(in crate::data_model) bits_per_row: u32,
    /// What a packed 0 stands for.
    pub(in crate::data_model) first: i32,
}

#[derive(Clone, Copy)]
pub(in crate::data_model) enum HelperRecords {
    InOneSegment(usize),
    InSegments(OrderLayout),
}

pub(in crate::data_model) struct RelationshipEntry<'a> {
    pub(in crate::data_model) id: &'a str,
    pub(in crate::data_model) foreign_key: PlaceNames<'a>,
    pub(in crate::data_model) primary_key: PlaceNames<'a>,
    pub(in crate::data_model) record_count: usize,
}

/// What every column of a store has.
struct Column<'a> {
    name: &'a str,
    settings: u32,
    flags: u8,
    locale: u32,
    binary_characters: u32,
    statistics: Statistics,
    usage: u8,
    type_number: u8,
    dictionary_number: i32,
    encoding_hint: u8,
    rows_file: String,
    segment_count: usize,
}

/// The order of a column's values, which pivots list them in.
struct Order<'a> {
    kind: u8,
    /// The place of a column in the store of the order.
    ids_by_place: i8,
    places_by_id: i8,
    value_count: usize,
    store: &'a str,
}

impl TableStore<'_> {
    /// The closures write the entries of the columns, the relationships and the hierarchies.
    pub(in crate::data_model) fn xml(
        &self,
        columns: impl FnOnce(&mut Element<'_>) -> Result<()>,
        relationships: impl FnOnce(&mut Element<'_>) -> Result<()>,
        hierarchies: impl FnOnce(&mut Element<'_>) -> Result<()>,
    ) -> Result<String> {
        store_xml(self.table, 4353, |store| {
            let mut members = store.child("Members").content();
            member(&mut members, "SegmentMap", |map| {
                self.write_segment_map(map)
            });
            write_table_statistics(&mut members);
            members.end();

            let mut collections = store.child("Collections").content();
            collection(&mut collections, "Partitions", |list| {
                self.write_partition(list);
            });
            collection(&mut collections, "Columns", |list| {
                let written = columns(list);
                self.write_row_numbers(list);
                written
            })?;
            collection(&mut collections, "Relationships", relationships)?;
            collection(&mut collections, "UserHierarchies", hierarchies)
        })
    }

    fn row_count(&self) -> usize {
        self.segment_sizes.iter().sum()
    }

    fn write_partition(&self, partitions: &mut Element<'_>) {
        let tag = object(partitions, "XMPartition").attribute("name", self.table);
        properties(&mut first_version(tag))
            .boolean("IsProcessed", true)
            .int("Partition", 0_u8);
    }

    /// A table has one partition, and that has the map.
    fn write_segment_map(&self, parent: &mut Element<'_>) {
        let mut map = plain_object(parent, "XMMultiPartSegmentMap");
        properties(&mut map)
            .long("FirstPartitionRecordCount", 0_u8)
            .long("FirstPartitionSegmentCount", 0_u8);

        let mut collections = map.child("Collections").content();
        collection(&mut collections, "Partitions", |maps| {
            self.write_map_of_partition(maps);
        });
    }

    fn write_map_of_partition(&self, maps: &mut Element<'_>) {
        if let [row_count] = self.segment_sizes {
            write_map_of_one(maps, *row_count);
        } else {
            let class = "XMSegmentEqualMapEx<XMSegmentEqualMap_FastInstantiation>";
            let sizes = SegmentSizes {
                segment_count: self.segment_sizes.len(),
                record_count: self.row_count(),
                records_per_segment: SEGMENT_ROWS,
            };
            write_equal_map(maps, class, sizes);
        }
    }

    fn write_row_numbers(&self, columns: &mut Element<'_>) {
        let row_count = self.row_count();
        let column = Column {
            name: self.row_number,
            settings: USUAL_SETTINGS,
            flags: 31,
            locale: 1033,
            binary_characters: 0,
            statistics: Statistics {
                distinct: row_count,
                ..Statistics::of_row_numbers(0, row_count)
            },
            usage: 3,
            type_number: 3,
            dictionary_number: 0,
            encoding_hint: 1,
            rows_file: format!("0.{}.{}.0.idf", self.table, self.row_number),
            segment_count: self.segment_sizes.len(),
        };
        let order = Order {
            kind: 3,
            ids_by_place: -1,
            places_by_id: -1,
            value_count: row_count,
            store: "",
        };

        let segments = |list: &mut Element<'_>| {
            let mut first_row = 0;
            for size in self.segment_sizes {
                let segment = Segment {
                    row_count: *size,
                    is_blank: false,
                    packing: class::ROW_NUMBERS,
                    first: id_of(first_row),
                    bookmark_bits: 24,
                    used_words: 2,
                    statistics: Statistics::of_row_numbers(first_row, *size),
                };
                segment.write_into(list);
                first_row += size;
            }
        };
        column.write_into(columns, Some(&order), segments, |files| {
            let mut file = files.child("DataObject").content();
            let scale = format!("{}<XM_Long>", class::SCALE);
            let mut dictionary = plain_object(&mut file, &scale);
            properties(&mut dictionary)
                .int("DataVersion", 0_u8)
                .long("BaseId", -PackedColumn::FIRST_ID)
                .typed("Magnitude", "xsd:double", "1.");
        });
    }
}

impl ValueColumn<'_> {
    pub(in crate::data_model) fn write_into(&self, columns: &mut Element<'_>) {
        let Self { table, name, .. } = *self;
        let values = &self.values.values;
        let is_empty = values.count() == 0;
        let is_key = self.role == Role::PrimaryKey;
        let is_unique_number = is_key && !matches!(values, NewValues::Texts(_));
        let highest_id = id_of(values.count()) - 1;

        let column = Column {
            name,
            settings: if self.is_calculated {
                USUAL_SETTINGS | CALCULATED
            } else {
                USUAL_SETTINGS
            },
            flags: if is_key { 11 } else { 8 },
            locale: 1033,
            binary_characters: 0,
            statistics: self.statistics(
                PackedColumn::FIRST_ID..=highest_id,
                self.values.ids.len(),
                self.values.has_blanks,
            ),
            usage: match self.role {
                Role::PrimaryKey => 0,
                Role::ForeignKey => 1,
                Role::Plain => 3,
            },
            type_number: self.type_number,
            dictionary_number: values.dictionary_number(),
            encoding_hint: u8::from(is_unique_number),
            rows_file: format!("0.{table}.{name}.0.idf"),
            segment_count: self.segments.len(),
        };
        let order = Order {
            kind: 0,
            ids_by_place: 0,
            places_by_id: 1,
            value_count: self.values.in_order.len(),
            store: &format!("H${table}${name}"),
        };

        let segments = |list: &mut Element<'_>| {
            for segment in self.segments {
                let ids = segment.lowest_value_id..=segment.highest_id;
                let written = Segment {
                    row_count: segment.row_count,
                    is_blank: is_empty,
                    packing: &class::bits_per_row(segment.bits_per_row),
                    first: segment.first_id,
                    bookmark_bits: 1,
                    used_words: 4,
                    statistics: self.statistics(ids, segment.row_count, segment.has_blanks),
                };
                written.write_into(list);
            }
        };
        column.write_into(columns, Some(&order), segments, |files| {
            let file_name = (!is_empty).then(|| format!("0.{table}.{name}.dictionary"));
            let mut file = files.child("DataObject").content();
            let tag = object(&mut file, &values.dictionary_class())
                .optional_attribute("name", file_name.as_deref());
            let mut object = first_version(tag);
            let mut properties = properties(&mut object);
            properties
                .int("DataVersion", 0_u8)
                .int("LastId", highest_id)
                .boolean("Nullable", self.values.has_blanks)
                .boolean("Unique", is_unique_number);
            match values {
                NewValues::Texts(_) => _ = properties.long("DictionaryFlags", 3_u8),
                NewValues::Longs(_) => {
                    properties.boolean("OperatingOn32", values.fit_in_32_bits());
                }
                NewValues::Reals(_) => {}
            }
        });
    }

    fn statistics(
        &self,
        ids: RangeInclusive<i32>,
        row_count: usize,
        has_blanks: bool,
    ) -> Statistics {
        let is_empty = self.values.values.count() == 0;
        Statistics {
            distinct: 0,
            lowest_id: if is_empty { BLANK_ID } else { *ids.start() },
            highest_id: *ids.end(),
            original_lowest_id: if is_empty { NO_ID } else { BLANK_ID },
            row_count,
            has_blanks,
            run_count: 1,
        }
    }
}

/// A store of helper columns. Its rows lie in `0.<name>.<column>.0.idf`.
pub(in crate::data_model) fn helper_store_xml(
    name: &str,
    settings: u32,
    records: HelperRecords,
    helpers: &[HelperColumn],
) -> Result<String> {
    store_xml(name, settings, |store| {
        let mut members = store.child("Members").content();
        member(&mut members, "SegmentMap", |map| {
            write_helper_map(map, records)
        });
        write_table_statistics(&mut members);
        members.end();

        let mut collections = store.child("Collections").content();
        collection(&mut collections, "Partitions", |_| {});
        collection(&mut collections, "Columns", |list| {
            for helper in helpers {
                helper.write_into(list, name, records);
            }
        });
        collection(&mut collections, "Relationships", |_| {});
        collection(&mut collections, "UserHierarchies", |_| {});
        Ok(())
    })
}

fn write_helper_map(parent: &mut Element<'_>, records: HelperRecords) {
    match records {
        HelperRecords::InOneSegment(count) => write_map_of_one(parent, count),
        HelperRecords::InSegments(layout) => {
            let class = "XMSegmentEqualMapEx<XMSegmentEqualMap_ComplexInstantiation>";
            let sizes = SegmentSizes {
                segment_count: layout.segment_sizes().count(),
                record_count: layout.record_count,
                records_per_segment: layout.records_per_segment,
            };
            write_equal_map(parent, class, sizes);
        }
    }
}

impl HelperColumn {
    fn write_into(&self, columns: &mut Element<'_>, store: &str, records: HelperRecords) {
        let sizes: Vec<usize> = match records {
            HelperRecords::InOneSegment(count) => vec![count],
            HelperRecords::InSegments(layout) => layout.segment_sizes().collect(),
        };
        let column = Column {
            name: self.name,
            settings: self.settings,
            flags: 0,
            locale: 0,
            binary_characters: if self.is_of_hierarchy { 10240 } else { 0 },
            statistics: Statistics::NONE,
            usage: 3,
            type_number: 0,
            dictionary_number: if self.is_of_hierarchy { -1 } else { 0 },
            encoding_hint: 0,
            rows_file: format!("0.{store}.{}.0.idf", self.name),
            segment_count: sizes.len(),
        };

        let segments = |list: &mut Element<'_>| {
            for size in sizes {
                let packing = class::bits_per_row(self.bits_per_row);
                write_packed_rows(list, size, &packing, self.first);
            }
        };
        column.write_into(columns, None, segments, |_| {});
    }
}

impl RelationshipEntry<'_> {
    /// The store of its rows.
    pub(in crate::data_model) fn store(&self) -> String {
        format!("R${}${}", self.foreign_key.table, self.id)
    }

    pub(in crate::data_model) fn write_into(&self, relationships: &mut Element<'_>) {
        let tag = object(relationships, "XMRelationship").attribute("name", self.id);
        let mut entry = first_version(tag);
        properties(&mut entry)
            .text("PrimaryTable", self.primary_key.table)
            .text("PrimaryColumn", self.primary_key.column)
            .text("ForeignColumn", self.foreign_key.column);

        let mut files = entry.child("DataObjects").content();
        let mut file = files.child("DataObject").content();
        let mut index = plain_object(&mut file, "XMRelationshipIndexDenseDIDs");
        properties(&mut index)
            .long("Records", self.record_count)
            .text("TableName", self.store().as_str())
            .long("Flags", 0_u8);
    }
}

/// `levels` are the columns, each with the place of its first member in `store`.
pub(in crate::data_model) fn write_hierarchy(
    hierarchies: &mut Element<'_>,
    name: &str,
    store: &str,
    levels: &[(&str, usize)],
) {
    let mut places = String::new();
    for (column, first_member) in levels {
        places.push_str(&format!("${column}${first_member}"));
    }
    places.push('$');

    let tag = object(hierarchies, "XMUserHierarchy").attribute("name", name);
    properties(&mut first_version(tag))
        .boolean("IsProcessed", true)
        .text("TableStore", places.as_str())
        .text("TableName", store);
}

impl Column<'_> {
    fn write_into(
        &self,
        columns: &mut Element<'_>,
        order: Option<&Order<'_>>,
        segments: impl FnOnce(&mut Element<'_>),
        dictionary: impl FnOnce(&mut Element<'_>),
    ) {
        let tag = object(columns, class::COLUMN).attribute("name", self.name);
        let mut column = tag.attribute("ProviderVersion", 1_u8).content();
        let characters = self.binary_characters;
        properties(&mut column)
            .long("Settings", self.settings)
            .long("ColumnFlags", self.flags)
            .fixed("<Collation/><OrderByColumn/>")
            .long("Locale", self.locale)
            .typed("BinaryCharacters", "xsd:unsignedInt", characters);

        let mut members = column.child("Members").content();
        if let Some(known) = order {
            known.write_into(&mut members, self.name);
        }
        member(&mut members, "ColumnStats", |part| {
            let mut statistics = plain_object(part, class::COLUMN_STATISTICS);
            self.write_statistics(&mut properties(&mut statistics));
        });
        members.end();

        let mut collections = column.child("Collections").content();
        collection(&mut collections, "Segments", segments);
        collections.end();

        let mut files = column.child("DataObjects").content();
        dictionary(&mut files);
        let mut file = files.child("DataObject").content();
        let tag = object(&mut file, class::ROWS_FILE);
        let mut rows = first_version(tag.attribute("name", self.rows_file.as_str()));
        properties(&mut rows)
            .int("DataVersion", 0_u8)
            .int("Partition", 0_u8)
            .int("SegmentCount", self.segment_count);
    }

    fn write_statistics(&self, properties: &mut Properties<'_>) {
        self.statistics.write_into(properties, INT);
        properties
            .int("Usage", self.usage)
            .typed("DBType", "xsd:short", self.type_number)
            .int("XMType", self.dictionary_number)
            .int("CompressionType", 0_u8)
            .long("CompressionParam", 0_u8)
            .int("EncodingHint", self.encoding_hint)
            .long("AggCounter", 0_u8)
            .long("WhereCounter", 0_u8)
            .long("OrderByCounter", 0_u8);
    }
}

impl Order<'_> {
    fn write_into(&self, members: &mut Element<'_>, column: &str) {
        let name = format!("[Hierarchy for column {column}]");
        member(members, "IntrinsicHierarchy", |part| {
            let tag = object(part, "XMHierarchy").attribute("name", name.as_str());
            properties(&mut first_version(tag))
                .int("SortOrder", 0_u8)
                .boolean("IsProcessed", true)
                .int("TypeMaterialization", self.kind)
                .long("ColumnPosition2DataID", self.ids_by_place)
                .long("ColumnDataID2Position", self.places_by_id)
                .long("DistinctDataIDs", self.value_count)
                .text("TableStore", self.store);
        });
    }
}
