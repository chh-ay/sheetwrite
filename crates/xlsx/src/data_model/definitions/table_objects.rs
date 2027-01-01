//! Writes what the server knows of a table: its columns and hierarchies (a dimension), what a pivot
//! can reach from it (a measure group), where its rows come from (a partition), and its place in
//! the view of the queries.

use sheetwrite_document::StoredColumnType;

use super::server_objects::{
    write_annotations, write_format, ServerObject, IN_MEMORY, IN_VIEW, NO_BINDING_CHANGE,
    NO_CACHING, TIME,
};
use super::{USUAL_DATE_FORMAT, USUAL_LOGICAL_FORMAT};
use crate::data_model::file_names::new_partition;
use crate::data_model::new_model::{
    ColumnPlace, PlaceNames, PlacedColumn, PlacedHierarchy, PlacedModel, PlacedRelationship,
    PlacedTable, TableQuery,
};
use crate::data_model::table_store::write::Role;
use crate::xml::writer::{Element, OpenTag};

const KEY_ERRORS: &str = concat!(
    "<ErrorConfiguration><KeyErrorLimit>0</KeyErrorLimit><KeyErrorLogFile/>",
    "<KeyErrorAction>ConvertToUnknown</KeyErrorAction>",
    "<KeyErrorLimitAction>StopProcessing</KeyErrorLimitAction>",
    "<KeyDuplicate>ReportAndStop</KeyDuplicate><KeyNotFound>IgnoreError</KeyNotFound>",
    "<NullKeyConvertedToUnknown>IgnoreError</NullKeyConvertedToUnknown>",
    "<NullKeyNotAllowed>ReportAndStop</NullKeyNotAllowed></ErrorConfiguration>",
);
const STRING_STORES: &str = concat!(
    "<ddl300:StringStoresCompatibilityLevel>1050</ddl300:StringStoresCompatibilityLevel>",
    "<ddl300:InternalStringStoresCompatibilityLevel>1050",
    "</ddl300:InternalStringStoresCompatibilityLevel>",
    "<ddl300:CurrentStringStoresCompatibilityLevel>1050",
    "</ddl300:CurrentStringStoresCompatibilityLevel>",
);
const CURRENTLY_IN_MEMORY: &str =
    r#"<CurrentStorageMode valuens="ddl200_200">InMemory</CurrentStorageMode>"#;
const OF_QUERY: [(&str, &str); 3] = [
    ("IsQueryEditorUsed", "True"),
    ("QueryEditorSerialization", ""),
    ("TableWidgetSerialization", ""),
];

/// Names that a server keeps for itself. Excel writes the relationship to a column with such a name
/// with a `_` after it; without that, a refresh of the model fails.
const RESERVED: [&str; 8] = [
    "id",
    "key",
    "name",
    "unique_name",
    "member_caption",
    "member_name",
    "member_unique_name",
    "member_value",
];

/// How the key of a column is found: its type, its size, what a blank is and its source.
struct KeyColumn<'a> {
    data_type: &'a str,
    data_size: i32,
    blanks: &'a str,
    source: KeySource<'a>,
}

#[derive(Clone, Copy)]
enum KeySource<'a> {
    Sheet,
    /// By the names of its table and its column in the view.
    Query(&'a str, &'a str),
    Formula(&'a str),
    RowNumber,
}

impl KeyColumn<'_> {
    fn write_into(&self, parent: &mut Element<'_>, element: &'static str) {
        let mut key = parent.child(element).content();
        key.child("DataType").text(self.data_type);
        key.child("DataSize").text(self.data_size);
        key.child("NullProcessing").text(self.blanks);
        if matches!(self.source, KeySource::Query(..)) {
            key.fixed("<InvalidXmlCharacters>Remove</InvalidXmlCharacters>");
        }
        key.fixed("<Collation/><Format/>");

        match self.source {
            KeySource::Sheet => {}
            KeySource::Query(table, column) => write_column_binding(&mut key, table, column),
            KeySource::Formula(formula) => {
                let source = key.child("Source");
                let tag = source.attribute("xsi:type", "ddl200_200:ExpressionBinding");
                tag.content().child("Expression").text(formula);
            }
            KeySource::RowNumber => {
                key.fixed(r#"<Source xsi:type="ddl200_200:RowNumberBinding"/>"#);
            }
        }
    }
}

fn write_column_binding(key: &mut Element<'_>, table: &str, column: &str) {
    let tag = key.child("Source").attribute("xsi:type", "ColumnBinding");
    let mut source = tag.content();
    source.child("TableID").text(table);
    source.child("ColumnID").text(column);
}

/// Writes the key of a column, and its name if `element` has one.
fn write_key_columns(
    attribute: &mut Element<'_>,
    table: &PlacedTable<'_>,
    column: &PlacedColumn<'_>,
    is_key: bool,
) {
    with_key(table, column, is_key, |key| {
        key.write_into(&mut attribute.child("KeyColumns").content(), "KeyColumn");
    });
}

fn with_key(
    table: &PlacedTable<'_>,
    column: &PlacedColumn<'_>,
    is_key: bool,
    write: impl FnOnce(&KeyColumn<'_>),
) {
    if let Some(formula) = column.formula {
        return write(&KeyColumn {
            data_type: "Empty",
            data_size: 0,
            blanks: "Automatic",
            source: KeySource::Formula(formula),
        });
    }

    let blanks = if is_key { "Error" } else { "Preserve" };
    let data_type = data_type(column.column_type);
    if table.query.is_none() {
        return write(&KeyColumn {
            data_type,
            data_size: 0,
            blanks,
            source: KeySource::Sheet,
        });
    }

    let is_text = column.column_type == StoredColumnType::Text;
    write(&KeyColumn {
        data_type,
        data_size: if is_text { 32_766 } else { -1 },
        blanks,
        source: KeySource::Query(&xml_name(table.name), &xml_name(column.name)),
    });
}

pub(in crate::data_model) fn write_all_hierarchies<'a>(
    parent: &mut Element<'_>,
    table: &PlacedTable<'a>,
    write: impl Fn(&mut Element<'_>, &PlacedHierarchy<'a>),
) {
    let mut list = parent.child("Hierarchies").content();
    for hierarchy in &table.hierarchies {
        write(&mut list, hierarchy);
    }
}

/// `data_files` are the names of the table's files, and `size` is the size of all of them.
pub(in crate::data_model) fn dimension_xml(
    model: &PlacedModel<'_>,
    place: usize,
    object_id: &str,
    data_files: &str,
    size: usize,
) -> Vec<u8> {
    let table = &model.tables[place];
    let dimension = ServerObject {
        element: "Dimension",
        object_type: None,
        parents: &[("DatabaseID", &model.id)],
        id: table.name,
        name: table.name,
        version: 1,
        object_id,
        ordinal: place,
        data_files,
    };
    dimension.xml(|object| {
        if table.query.is_some() {
            write_annotations(object, &OF_QUERY);
        }
        object.child("LastProcessed").text(TIME);
        object.child("EstimatedSize").text(size);
        if table.query.is_some() {
            object.fixed(IN_VIEW);
        }
        object.fixed("<MiningModelID/>");
        let is_of_dates = table.date_column.is_some();
        object
            .child("Type")
            .text(if is_of_dates { "Time" } else { "Regular" });
        object.fixed(concat!(
            r#"<UnknownMember valuens="ddl200_200">AutomaticNull</UnknownMember>"#,
            "<MdxMissingMemberMode>Default</MdxMissingMemberMode>",
        ));
        object.fixed(STRING_STORES);
        object.fixed("<ddl300:ProcessingState>Processed</ddl300:ProcessingState>");
        object.fixed(KEY_ERRORS);
        object.fixed(IN_MEMORY);
        object.fixed(CURRENTLY_IN_MEMORY);
        object.fixed(concat!(
            "<ProcessingPriority>0</ProcessingPriority><WriteEnabled>false</WriteEnabled>",
            "<DependsOnDimensionID/><Language>1033</Language><Collation/>",
            "<UnknownMemberName>Unknown</UnknownMemberName>",
            "<ProcessingMode>Regular</ProcessingMode><OrderByKey>false</OrderByKey>",
            "<AttributeAllMemberName/>",
        ));
        object.fixed(NO_CACHING);
        object
            .fixed("<UnknownMemberTranslations/><AttributeAllMemberTranslations/><Translations/>");

        let mut attributes = object.child("Attributes").content();
        for index in 0..table.columns.len() {
            write_attribute(&mut attributes, table, index);
        }
        write_row_number_attribute(&mut attributes, table);
        attributes.end();
        write_all_hierarchies(object, table, |list, hierarchy| {
            write_hierarchy(list, table, hierarchy);
        });
        write_relationships(object, model, place);

        object.fixed(concat!(
            "<StructureVersion>0</StructureVersion><DataIDVersion>1</DataIDVersion>",
            "<IncDataIDVersion>1</IncDataIDVersion><CacheVersion>1</CacheVersion>",
            "<DataVersion>0</DataVersion>",
        ));
        object.fixed(NO_BINDING_CHANGE);
        object.fixed("<PermissionFileList/>");
    })
}

/// What every column says of itself, from its use up to its key.
fn write_attribute_settings(attribute: &mut Element<'_>, usage: &'static str, is_visible: bool) {
    attribute.child("Usage").text(usage);
    attribute.fixed(concat!(
        "<EstimatedCount>0</EstimatedCount><DiscretizationMethod>None</DiscretizationMethod>",
        "<DiscretizationBucketCount>0</DiscretizationBucketCount><OrderBy>Key</OrderBy>",
        "<InstanceSelection>None</InstanceSelection><DefaultMember/><OrderByAttributeID/>",
        "<NamingTemplate/><MembersWithData>NonLeafDataVisible</MembersWithData>",
        "<MembersWithDataCaption/><MemberNamesUnique>false</MemberNamesUnique>",
        "<KeyUniquenessGuarantee>false</KeyUniquenessGuarantee>",
        "<IsAggregatable>true</IsAggregatable>",
        "<AttributeHierarchyEnabled>true</AttributeHierarchyEnabled>",
    ));
    attribute
        .child("AttributeHierarchyVisible")
        .text(if is_visible { "true" } else { "false" });
    attribute.fixed(concat!(
        "<AttributeHierarchyOrdered>true</AttributeHierarchyOrdered>",
        "<AttributeHierarchyOptimizedState>FullyOptimized</AttributeHierarchyOptimizedState>",
        "<AttributeHierarchyDisplayFolder/><ddl300:AttributeHierarchyProcessingState>Processed",
        "</ddl300:AttributeHierarchyProcessingState>",
        "<GroupingBehavior>EncourageGrouping</GroupingBehavior>",
        "<ddl200:ProcessingState>Processed</ddl200:ProcessingState>",
    ));
}

fn write_attribute(attributes: &mut Element<'_>, table: &PlacedTable<'_>, index: usize) {
    let column = &table.columns[index];
    let mut attribute = attributes.child("Attribute").content();
    attribute.child("Name").text(column.name);
    attribute.child("ID").text(column.name);
    attribute.fixed("<Description/>");

    let mut format_string = None;
    if table.query.is_some() {
        let (format, shown) = shown_format(column.column_type);
        format_string = shown;
        write_format(&mut attribute.child("Annotations").content(), format);
    } else {
        let id = short_id(index);
        write_annotations(&mut attribute, &[("ShortColumnId", &id)]);
    }
    let is_date = table.date_column == Some(index);
    attribute
        .child("Type")
        .text(if is_date { "Date" } else { "Regular" });
    write_attribute_settings(&mut attribute, "Regular", true);
    if column.formula.is_some() {
        let inferred = data_type(column.column_type);
        attribute.child("ddl200:InferredDatatype").text(inferred);
    }

    with_key(table, column, column.role == Role::PrimaryKey, |key| {
        key.write_into(&mut attribute.child("KeyColumns").content(), "KeyColumn");
        let blanks = if column.formula.is_some() {
            "Automatic"
        } else {
            "ZeroOrBlank"
        };
        let name = KeyColumn {
            data_type: "WChar",
            blanks,
            ..*key
        };
        name.write_into(&mut attribute, "NameColumn");
    });
    attribute.fixed("<Translations/><NamingTemplateTranslations/><AttributeRelationships/>");
    if let Some(shown) = format_string {
        attribute.child("ddl300_300:FormatString").text(shown);
    }
}

fn write_row_number_attribute(attributes: &mut Element<'_>, table: &PlacedTable<'_>) {
    let mut attribute = attributes.child("Attribute").content();
    attribute.child("Name").text(table.row_number());
    attribute.child("ID").text(table.row_number());
    attribute.fixed(r#"<Description/><Type valuens="ddl200_200">RowNumber</Type>"#);
    write_attribute_settings(&mut attribute, "Key", false);
    let key = KeyColumn {
        data_type: "Integer",
        data_size: 4,
        blanks: "Error",
        source: KeySource::RowNumber,
    };
    key.write_into(&mut attribute.child("KeyColumns").content(), "KeyColumn");
    let name = KeyColumn {
        data_type: "WChar",
        blanks: "ZeroOrBlank",
        ..key
    };
    name.write_into(&mut attribute, "NameColumn");
    attribute.fixed("<Translations/><NamingTemplateTranslations/>");

    let mut relationships = attribute.child("AttributeRelationships").content();
    for column in &table.columns {
        let mut relationship = relationships.child("AttributeRelationship").content();
        relationship.child("AttributeID").text(column.name);
        let is_reserved = RESERVED.contains(&column.name.to_lowercase().as_str());
        let name = format!("{}{}", column.name, if is_reserved { "_" } else { "" });
        relationship.child("Name").text(name.as_str());
        relationship.fixed("<RelationshipType>Flexible</RelationshipType>");
        let is_key = column.role == Role::PrimaryKey;
        relationship
            .child("Cardinality")
            .text(if is_key { "One" } else { "Many" });
        relationship.fixed(concat!(
            "<Optionality>Mandatory</Optionality><OverrideBehavior>None</OverrideBehavior>",
            "<Translations/>",
        ));
    }
}

fn write_hierarchy(
    list: &mut Element<'_>,
    table: &PlacedTable<'_>,
    hierarchy: &PlacedHierarchy<'_>,
) {
    let mut element = list.child("Hierarchy").content();
    element.child("Name").text(hierarchy.name);
    element.child("ID").text(hierarchy.name);
    element.fixed(concat!(
        "<Description/><ddl300:ProcessingState>Processed</ddl300:ProcessingState>",
        "<ddl300:StructureType>Unnatural</ddl300:StructureType>",
        "<ddl300:RaggedHoleState>None</ddl300:RaggedHoleState><DisplayFolder/>",
        "<AllMemberName/><MemberNamesUnique>false</MemberNamesUnique>",
        "<AllowDuplicateNames>true</AllowDuplicateNames>",
        "<ddl2:MemberKeysUnique>NotUnique</ddl2:MemberKeysUnique>",
        "<AllMemberTranslations/><Translations/>",
    ));

    let mut levels = element.child("Levels").content();
    for level in &hierarchy.levels {
        let name = table.columns[*level].name;
        let mut written = levels.child("Level").content();
        written.child("Name").text(name);
        written.child("ID").text(name);
        written.fixed("<Description/>");
        written.child("SourceAttributeID").text(name);
        written.fixed("<HideMemberIf>Never</HideMemberIf><Translations/>");
    }
}

fn write_relationships(object: &mut Element<'_>, model: &PlacedModel<'_>, place: usize) {
    let is_own = |found: &&PlacedRelationship| found.foreign_key.table == place;
    let own: Vec<_> = model.relationships.iter().filter(is_own).collect();
    if own.is_empty() {
        return;
    }

    let mut list = object.child("ddl300_300:Relationships").content();
    for relationship in own {
        let mut element = list.child("ddl300_300:Relationship").content();
        element.child("ID").text(relationship.id.as_str());
        element.fixed(concat!(
            "<Visible>true</Visible>",
            "<ddl300:ProcessingState>Processed</ddl300:ProcessingState>",
        ));
        let from = element.child("ddl300_300:FromRelationshipEnd");
        write_end(from, "Many", model.names_of(relationship.foreign_key));
        let to = element.child("ddl300_300:ToRelationshipEnd");
        write_end(to, "One", model.names_of(relationship.primary_key));
    }
}

fn write_end(tag: OpenTag<'_>, multiplicity: &str, key: PlaceNames<'_>) {
    let mut end = tag.content();
    end.fixed("<Role/>");
    end.child("ddl300_300:Multiplicity").text(multiplicity);
    end.child("DimensionID").text(key.table);

    let mut attributes = end.child("Attributes").content();
    let mut attribute = attributes.child("Attribute").content();
    attribute.child("AttributeID").text(key.column);
}

/// What a pivot can reach from a row of the table: its own columns, and those of each table that
/// active relationships lead to.
pub(in crate::data_model) fn measure_group_xml(
    model: &PlacedModel<'_>,
    place: usize,
    object_id: &str,
) -> Vec<u8> {
    let table = &model.tables[place];
    let group = ServerObject {
        element: "MeasureGroup",
        object_type: None,
        parents: &[("DatabaseID", &model.id), ("CubeID", "Model")],
        id: table.name,
        name: table.name,
        version: 0,
        object_id,
        ordinal: place,
        data_files: "",
    };
    group.xml(|object| {
        object.child("LastProcessed").text(TIME);
        object.fixed(concat!(
            "<Type>Regular</Type><DataAggregation>DataAndCacheAggregatable</DataAggregation>",
            "<AggregationPrefix/>",
        ));
        object.fixed(IN_MEMORY);
        object.fixed(concat!(
            "<ProcessingPriority>0</ProcessingPriority><StorageLocation/>",
            "<IgnoreUnrelatedDimensions>true</IgnoreUnrelatedDimensions>",
            "<EstimatedRows>0</EstimatedRows>",
        ));
        object.fixed(KEY_ERRORS);
        object.fixed("<ProcessingMode>Regular</ProcessingMode>");
        object.fixed(NO_CACHING);
        write_row_count(&mut object.child("Measures").content(), table);

        let mut dimensions = object.child("Dimensions").content();
        write_own_dimension(&mut dimensions, table);
        for relationship in reachable(model, place) {
            write_related_dimension(&mut dimensions, model, relationship, place);
        }
        dimensions.end();

        object.fixed(concat!(
            "<Translations/><StructureVersion>0</StructureVersion>",
            "<CacheVersion>1</CacheVersion><DataVersion>0</DataVersion>",
        ));
        object.fixed(NO_BINDING_CHANGE);
        object.fixed("<AggregationDesignFileList/>");
        let partition = new_partition(table.name);
        object.child("PartitionFileList").text(partition.as_str());
    })
}

/// The hidden measure that counts the rows of a table.
fn write_row_count(measures: &mut Element<'_>, table: &PlacedTable<'_>) {
    let mut measure = measures.child("Measure").content();
    let name = format!("__XL_Count {}", table.name);
    measure.child("Name").text(name.as_str());
    measure.child("ID").text(table.name);
    measure.fixed(concat!(
        "<Description/><AggregateFunction>Count</AggregateFunction>",
        "<DataType>BigInt</DataType><Visible>false</Visible><MeasureExpression/>",
        "<DisplayFolder/><FormatString/><BackColor/><ForeColor/><FontName/><FontSize/>",
        "<FontFlags/>",
    ));

    let mut source = measure.child("Source").content();
    source.fixed(concat!(
        "<DataType>BigInt</DataType><DataSize>8</DataSize>",
        "<NullProcessing>Automatic</NullProcessing><Collation/><Format/>",
    ));
    let mut rows = source
        .child("Source")
        .attribute("xsi:type", "RowBinding")
        .content();
    let in_view = table.query.map(|_| xml_name(table.name));
    rows.child("TableID")
        .text(in_view.as_deref().unwrap_or("TableID"));
    rows.end();
    source.end();
    measure.fixed("<Translations/>");
}

fn write_own_dimension(dimensions: &mut Element<'_>, table: &PlacedTable<'_>) {
    let mut dimension = dimensions
        .child("Dimension")
        .attribute("xsi:type", "DegenerateMeasureGroupDimension")
        .content();
    let mut attributes = dimension.child("Attributes").content();
    for column in &table.columns {
        let mut attribute = attributes.child("Attribute").content();
        attribute.child("AttributeID").text(column.name);
        attribute.fixed("<Type>Regular</Type><Enabled>true</Enabled>");
        write_key_columns(
            &mut attribute,
            table,
            column,
            column.role == Role::PrimaryKey,
        );
    }

    let mut attribute = attributes.child("Attribute").content();
    attribute.child("AttributeID").text(table.row_number());
    attribute.fixed("<Type>Granularity</Type><Enabled>true</Enabled>");
    let mut keys = attribute.child("KeyColumns").content();
    let mut key = keys.child("KeyColumn").content();
    key.fixed(concat!(
        "<DataType>Integer</DataType><DataSize>0</DataSize>",
        "<NullProcessing>Automatic</NullProcessing><Collation/><Format/>",
    ));
    let in_view = table.query.map(|_| xml_name(table.name));
    let name = in_view.as_deref().unwrap_or(table.name);
    write_column_binding(&mut key, name, table.row_number());
    key.end();
    keys.end();
    attribute.end();
    attributes.end();

    dimension.fixed("<ddl200_200:ShareDimensionStorage>Shared</ddl200_200:ShareDimensionStorage>");
    dimension.child("CubeDimensionID").text(table.name);
}

/// A table that is reached through another one has no relationship here.
fn write_related_dimension(
    dimensions: &mut Element<'_>,
    model: &PlacedModel<'_>,
    relationship: &PlacedRelationship,
    from: usize,
) {
    let ColumnPlace { table, column } = relationship.primary_key;
    let related = &model.tables[table];
    let mut dimension = dimensions
        .child("Dimension")
        .attribute("xsi:type", "ReferenceMeasureGroupDimension")
        .content();
    let mut attributes = dimension.child("Attributes").content();
    for (index, found) in related.columns.iter().enumerate() {
        let mut attribute = attributes.child("Attribute").content();
        attribute.child("AttributeID").text(found.name);
        let is_joined = index == column;
        attribute
            .child("Type")
            .text(if is_joined { "Granularity" } else { "Regular" });
        attribute.fixed("<Enabled>true</Enabled>");
        let is_key = is_joined || found.role == Role::PrimaryKey;
        write_key_columns(&mut attribute, related, found, is_key);
    }

    let mut attribute = attributes.child("Attribute").content();
    attribute.child("AttributeID").text(related.row_number());
    attribute.fixed("<Type>Regular</Type><Enabled>true</Enabled>");
    let key = KeyColumn {
        data_type: "Integer",
        data_size: 4,
        blanks: "Error",
        source: KeySource::RowNumber,
    };
    key.write_into(&mut attribute.child("KeyColumns").content(), "KeyColumn");
    attribute.end();
    attributes.end();

    let between = model.names_of(relationship.foreign_key);
    dimension
        .child("IntermediateCubeDimensionID")
        .text(between.table);
    dimension
        .child("IntermediateGranularityAttributeID")
        .text(between.column);
    let is_direct = relationship.foreign_key.table == from;
    dimension
        .child("Materialization")
        .text(if is_direct { "Regular" } else { "Indirect" });
    dimension.fixed("<ddl200:ProcessingState>Processed</ddl200:ProcessingState>");
    if is_direct {
        dimension
            .child("ddl300:RelationshipID")
            .text(relationship.id.as_str());
    }
    dimension.child("CubeDimensionID").text(related.name);
}

/// The active relationships from many to one that start at a table, then those of the tables that
/// they lead to. Each table is reached once.
fn reachable<'m>(model: &'m PlacedModel<'_>, from: usize) -> Vec<&'m PlacedRelationship> {
    let mut found: Vec<&PlacedRelationship> = Vec::new();
    let mut tables = vec![from];
    let mut next = 0;
    while let Some(table) = tables.get(next).copied() {
        next += 1;
        for relationship in &model.relationships {
            let to = relationship.primary_key.table;
            let starts_here = relationship.foreign_key.table == table;
            if relationship.is_active && starts_here && !tables.contains(&to) {
                tables.push(to);
                found.push(relationship);
            }
        }
    }
    found
}

pub(in crate::data_model) fn partition_xml(
    model: &PlacedModel<'_>,
    place: usize,
    object_id: &str,
) -> Vec<u8> {
    let table = &model.tables[place];
    let partition = ServerObject {
        element: "Partition",
        object_type: None,
        parents: &[
            ("DatabaseID", &model.id),
            ("CubeID", "Model"),
            ("MeasureGroupID", table.name),
        ],
        id: table.name,
        name: table.name,
        version: 1,
        object_id,
        ordinal: 0,
        data_files: "",
    };

    partition.xml(|object| {
        if table.query.is_some() {
            write_annotations(object, &OF_QUERY);
        }
        object.fixed("<DataVersion>1</DataVersion>");
        object.fixed(NO_BINDING_CHANGE);
        object.child("LastProcessed").text(TIME);
        object.fixed("<Type>Data</Type><AggregationPrefix/>");
        object.fixed(IN_MEMORY);
        object.fixed(CURRENTLY_IN_MEMORY);
        object.fixed(STRING_STORES);

        object.fixed(concat!(
            "<ProcessingMode>Regular</ProcessingMode>",
            "<ProcessingPriority>0</ProcessingPriority>",
        ));
        if table.query.is_some() {
            object.fixed(KEY_ERRORS);
        }
        object.fixed(concat!(
            "<StorageLocation/><RemoteDataSourceID/><Slice/><EstimatedRows>0</EstimatedRows>",
            "<AggregationDesignID/>",
        ));

        if let Some(query) = table.query {
            let tag = object.child("Source").attribute("xsi:type", "QueryBinding");
            let mut source = tag.content();
            source.child("DataSourceID").text(&*query.data_source);
            let statement = query_statement(query);
            source.child("QueryDefinition").text(statement.as_str());
        }
        object.fixed(NO_CACHING);
        object.fixed("<EstimatedSize>0</EstimatedSize><CacheVersion>1</CacheVersion>");
    })
}

fn query_statement(query: &TableQuery) -> String {
    format!("SELECT * FROM [{}]", query.name.replace(']', "]]"))
}

/// The table that a query loads, in the view. `source` is needed for all but the view's own.
pub(in crate::data_model) fn write_view_table(
    view: &mut Element<'_>,
    table: &PlacedTable<'_>,
    query: &TableQuery,
    source: Option<&str>,
) {
    let mut element = view
        .child("xs:element")
        .attribute("name", xml_name(table.name).as_str())
        .attribute("msdata:Locale", "")
        .optional_attribute("msprop:DataSourceID", source)
        .attribute("msprop:IsLogical", "True")
        .attribute("msprop:Description", table.name)
        .attribute("msprop:QueryDefinition", query_statement(query).as_str())
        .attribute("msprop:FriendlyName", table.name)
        .attribute("msprop:TableType", "View")
        .attribute("msprop:DbTableName", table.name)
        .content();
    let mut kind = element.child("xs:complexType").content();
    let mut columns = kind.child("xs:sequence").content();
    for column in &table.columns {
        if column.formula.is_some() {
            continue;
        }

        let schema_type = schema_type(column.column_type);
        let tag = columns
            .child("xs:element")
            .attribute("name", xml_name(column.name).as_str())
            .attribute("msprop:FriendlyName", column.name)
            .attribute("msprop:DbColumnName", column.name)
            .optional_attribute("type", schema_type)
            .attribute("minOccurs", 0_u8);
        if schema_type.is_none() {
            tag.content().fixed(concat!(
                r#"<xs:simpleType><xs:restriction base="xs:string">"#,
                r#"<xs:maxLength value="32766"/></xs:restriction></xs:simpleType>"#,
            ));
        }
    }
}

const fn data_type(column_type: StoredColumnType) -> &'static str {
    match column_type {
        StoredColumnType::Text => "WChar",
        StoredColumnType::WholeNumber => "BigInt",
        StoredColumnType::Decimal => "Double",
        StoredColumnType::Currency => "Currency",
        StoredColumnType::Date => "Date",
        StoredColumnType::Logical => "Boolean",
    }
}

/// None for text, whose element says how long it can be.
const fn schema_type(column_type: StoredColumnType) -> Option<&'static str> {
    match column_type {
        StoredColumnType::Text => None,
        StoredColumnType::WholeNumber => Some("xs:long"),
        StoredColumnType::Decimal => Some("xs:double"),
        StoredColumnType::Currency => Some("xs:decimal"),
        StoredColumnType::Date => Some("xs:dateTime"),
        StoredColumnType::Logical => Some("xs:boolean"),
    }
}

/// The name of a format, and its text if values need one.
const fn shown_format(column_type: StoredColumnType) -> (&'static str, Option<&'static str>) {
    match column_type {
        StoredColumnType::Text => ("Text", None),
        StoredColumnType::WholeNumber | StoredColumnType::Decimal | StoredColumnType::Currency => {
            ("General", None)
        }
        StoredColumnType::Date => ("DateTimeGeneral", Some(USUAL_DATE_FORMAT)),
        StoredColumnType::Logical => ("Boolean", Some(USUAL_LOGICAL_FORMAT)),
    }
}

/// `A`, `B` and so on, by the place of a column.
fn short_id(index: usize) -> String {
    let mut letters = String::new();
    let column = sheetwrite_base::number_conversion::u32_from_usize(index);
    sheetwrite_base::a1_notation::write_column_letters(column, &mut letters);
    letters
}

/// `name` as the name of an XML element, as .NET writes it: a character that can't stand there
/// becomes `_x0020_`, and so does a `_` that such an escape would begin with.
fn xml_name(name: &str) -> String {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut encoded = String::new();
    for (index, unit) in units.iter().enumerate() {
        let character = char::from_u32(u32::from(*unit)).unwrap_or(char::REPLACEMENT_CHARACTER);
        let can_begin = character.is_alphabetic() || character == '_';
        let can_follow = character.is_numeric() || matches!(character, '.' | '-' | '\u{B7}');
        let is_escape = character == '_' && begins_escape(&units[index..]);
        if (can_begin || index > 0 && can_follow) && !is_escape {
            encoded.push(character);
        } else {
            encoded.push_str(&format!("_x{unit:04X}_"));
        }
    }
    encoded
}

fn begins_escape(units: &[u16]) -> bool {
    let start: String = char::decode_utf16(units.iter().copied().take(7))
        .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    let number = start
        .strip_prefix("_x")
        .and_then(|rest| rest.strip_suffix('_'));
    number.is_some_and(|digits| {
        digits.len() == 4 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
    })
}
