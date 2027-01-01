//! Writes the definitions of a model as the objects of an Analysis Services server ([MS-XLDM] 2.2,
//! [MS-SSAS]): the database, its cube, its measures and where its queries come from. The tables are
//! in `table_objects`.

use super::script::{create_measure, dax_column, dax_table, MODEL};
use super::table_objects::write_all_hierarchies;
use crate::data_model::backup::write::{FileGroup, NewFile};
use crate::data_model::definitions::FormulaDefinition;
use crate::data_model::file_names::{self, new_script};
use crate::data_model::new_model::{PivotMeasure, PlacedModel, PlacedTable, Summary, TableQuery};
use crate::xml::writer::{Element, OpenTag};

const NAMESPACES: &str = concat!(
    r#" xmlns="http://schemas.microsoft.com/analysisservices/2003/engine""#,
    r#" xmlns:ddl2="http://schemas.microsoft.com/analysisservices/2003/engine/2""#,
    r#" xmlns:ddl200="http://schemas.microsoft.com/analysisservices/2010/engine/200""#,
    r#" xmlns:ddl200_200="http://schemas.microsoft.com/analysisservices/2010/engine/200/200""#,
    r#" xmlns:ddl300="http://schemas.microsoft.com/analysisservices/2011/engine/300""#,
    r#" xmlns:ddl300_300="http://schemas.microsoft.com/analysisservices/2011/engine/300/300""#,
    r#" xmlns:ddl400="http://schemas.microsoft.com/analysisservices/2012/engine/400""#,
    r#" xmlns:xsd="http://www.w3.org/2001/XMLSchema""#,
    r#" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#,
);
const SCHEMA_NAMESPACES: &str = concat!(
    r#" xmlns="" xmlns:xs="http://www.w3.org/2001/XMLSchema""#,
    r#" xmlns:msdata="urn:schemas-microsoft-com:xml-msdata""#,
    r#" xmlns:msprop="urn:schemas-microsoft-com:xml-msprop""#,
);

/// It never changes, so equal models are equal files.
pub(in crate::data_model) const TIME: &str = "2026-01-01T00:00:00";
pub(in crate::data_model) const NO_BINDING_CHANGE: &str =
    "<LastBindingChange>1601-01-01T00:00:00</LastBindingChange>";
pub(in crate::data_model) const IN_MEMORY: &str =
    r#"<StorageMode valuens="ddl200_200">InMemory</StorageMode>"#;
pub(in crate::data_model) const NO_CACHING: &str = concat!(
    "<ProactiveCaching><SilenceInterval>-PT1S</SilenceInterval><Latency>-PT1S</Latency>",
    "<SilenceOverrideInterval>-PT1S</SilenceOverrideInterval>",
    "<ForceRebuildInterval>-PT1S</ForceRebuildInterval><Enabled>false</Enabled>",
    "<AggregationStorage>Regular</AggregationStorage><OnlineMode>Immediate</OnlineMode>",
    r#"<Source xsi:type="ProactiveCachingInheritedBinding">"#,
    "<NotificationTechnique>Client</NotificationTechnique></Source></ProactiveCaching>",
);
/// In a model with a query, the cube and the tables of queries name the view that lists them.
pub(in crate::data_model) const IN_VIEW: &str = concat!(
    r#"<Source xsi:type="DataSourceViewBinding">"#,
    "<DataSourceViewID>Sandbox</DataSourceViewID></Source>",
);

/// One object: what all of them have, in its definition and in the list of files.
pub(super) struct ServerObject<'a> {
    /// Its number in `SdfFileGroupClassEnum` ([MS-XLDM] 2.1.2.3.1.3.1.1).
    pub(super) class: u32,
    pub(super) element: &'static str,
    pub(super) object_type: Option<&'static str>,
    /// The ids of the objects around it, outermost first.
    pub(super) parents: &'a [(&'static str, &'a str)],
    pub(super) id: &'a str,
    /// If it isn't the id.
    pub(super) name: Option<&'a str>,
    pub(super) version: u32,
    pub(super) ordinal: usize,
    pub(super) data_files: &'a str,
}

/// Where an object goes.
pub(in crate::data_model) struct ObjectPlace {
    /// Its GUID.
    pub(in crate::data_model) object_id: String,
    pub(in crate::data_model) folder: String,
    /// The path of the file that defines it.
    pub(in crate::data_model) definition: String,
}

impl ServerObject<'_> {
    pub(super) const USUAL: ServerObject<'static> = ServerObject {
        class: 0,
        element: "",
        object_type: None,
        parents: &[],
        id: "",
        name: None,
        version: 0,
        ordinal: 0,
        data_files: "",
    };

    /// The object with the file that defines it. `write_rest` writes what only its kind has.
    pub(super) fn define(
        &self,
        place: ObjectPlace,
        write_rest: impl FnOnce(&mut Element<'_>),
    ) -> FileGroup {
        let name = self.name.unwrap_or(self.id);
        let mut xml = String::new();
        let mut load = OpenTag::new(&mut xml, "Load")
            .attribute_piece(NAMESPACES)
            .content();
        if !self.parents.is_empty() {
            let mut parents = load.child("ParentObject").content();
            for (name, id) in self.parents {
                parents.field(name, *id);
            }
        }

        let mut definition = load.child("ObjectDefinition").content();
        let mut object = definition
            .child(self.element)
            .optional_attribute("xsi:type", self.object_type)
            .content();
        object.field("Name", name);
        object.field("ID", self.id);
        object.field("CreatedTimestamp", TIME);
        object.field("LastSchemaUpdate", TIME);
        object.field("ObjectVersion", self.version);
        object.field("ObjectID", place.object_id.as_str());
        object.field("Ordinal", self.ordinal);
        object.fixed("<PersistLocation>0</PersistLocation><System>false</System>");
        object.field("DataFileList", self.data_files);
        object.fixed("<Description/>");
        write_rest(&mut object);

        object.end();
        definition.end();
        load.end();
        FileGroup {
            class: self.class,
            id: self.id.to_owned(),
            name: name.to_owned(),
            version: self.version,
            folder: place.folder,
            object_id: place.object_id,
            files: vec![NewFile::new(place.definition, xml.into_bytes())],
        }
    }
}

/// Remarks that Excel reads, each a name and a value.
pub(in crate::data_model) fn write_annotations(
    object: &mut Element<'_>,
    annotations: &[(&str, &str)],
) {
    let mut list = object.child("Annotations").content();
    for (name, value) in annotations {
        let mut annotation = list.child("Annotation").content();
        annotation.field("Name", *name);
        annotation.field("Value", *value);
    }
}

pub(in crate::data_model) fn database(model: &PlacedModel<'_>, place: ObjectPlace) -> FileGroup {
    let database = ServerObject {
        class: 100_002,
        element: "Database",
        id: &model.id,
        name: Some("Microsoft_SQLServer_AnalysisServices"),
        data_files: "0.CryptKey.bin",
        ..ServerObject::USUAL
    };
    database.define(place, |object| {
        write_annotations(object, &[("ClientCompatibilityLevel", "300")]);
        object.field("LastProcessed", TIME);
        // The password is empty, encrypted with the model's key.
        object.fixed(concat!(
            "<AggregationPrefix/><Language>1033</Language><Collation/>",
            "<ddl400:DefaultCollationVersion>100</ddl400:DefaultCollationVersion>",
            "<Visible>true</Visible><MasterDataSourceID/>",
            "<ProcessingPriority>0</ProcessingPriority>",
            "<ddl200_200:StorageEngineUsed>InMemory</ddl200_200:StorageEngineUsed>",
            "<ddl200:CompatibilityLevel>1103</ddl200:CompatibilityLevel><Translations/>",
            "<DataSourceImpersonationInfo><ImpersonationMode>Default</ImpersonationMode>",
            "<Account/><Password>CAAAAAEAAIg6GAvzEtkB+jTzJBzOVRPc \n</Password>",
            "</DataSourceImpersonationInfo><DataVersion>0</DataVersion>",
        ));
    })
}

pub(in crate::data_model) fn cube(model: &PlacedModel<'_>, place: ObjectPlace) -> FileGroup {
    let cube = ServerObject {
        class: 100_010,
        element: "Cube",
        parents: &[("DatabaseID", &model.id)],
        id: "Model",
        ..ServerObject::USUAL
    };
    cube.define(place, |object| {
        write_annotations(object, &[("DefaultMeasure", "__No measures defined")]);
        object.fixed(concat!(
            "<LastProcessed>1699-12-31T00:00:00</LastProcessed><Language>1033</Language>",
            "<Collation/><DefaultMeasure/><Visible>true</Visible><AggregationPrefix/>",
        ));
        object.fixed(IN_MEMORY);
        object.fixed(concat!(
            "<ProcessingMode>Regular</ProcessingMode><ProcessingPriority>0</ProcessingPriority>",
            "<ScriptCacheProcessingMode>Regular</ScriptCacheProcessingMode>",
            "<ScriptErrorHandlingMode>IgnoreNone</ScriptErrorHandlingMode><StorageLocation/>",
            "<EstimatedRows>0</EstimatedRows>",
        ));
        if model.tables.iter().any(|table| table.query.is_some()) {
            object.fixed(IN_VIEW);
        }
        object.fixed(NO_CACHING);
        object.fixed("<Translations/>");

        let mut dimensions = object.child("Dimensions").content();
        for table in &model.tables {
            write_cube_dimension(&mut dimensions, table);
        }
        dimensions.end();

        object.fixed(concat!(
            "<Kpis/><Actions/><StructureVersion>0</StructureVersion>",
            "<DataVersion>-1</DataVersion><CalcVersion>0</CalcVersion>",
        ));
        object.fixed(NO_BINDING_CHANGE);
        object.field("LastUpdate", TIME);
        let tables = model.tables.iter();
        let files: Vec<_> = tables
            .map(|table| format!("{}.0{}", table.name, file_names::MEASURE_GROUP))
            .collect();
        object.field("MeasureGroupFileList", files.join(";").as_str());
        object.fixed("<PerspectiveFileList/>");
        object.field("AssemblyFileList", new_script().as_str());
        object.fixed("<PermissionFileList/>");
    })
}

/// People see every column but the one that numbers the rows.
fn write_cube_dimension(dimensions: &mut Element<'_>, table: &PlacedTable<'_>) {
    let mut dimension = dimensions.child("Dimension").content();
    for name in ["ID", "Name", "DimensionID"] {
        dimension.field(name, table.name);
    }
    dimension.fixed(concat!(
        "<Visible>true</Visible>",
        "<HierarchyUniqueNameStyle>IncludeDimensionName</HierarchyUniqueNameStyle>",
        "<MemberUniqueNameStyle>Native</MemberUniqueNameStyle>",
        "<AllMemberAggregationUsage>Default</AllMemberAggregationUsage><Translations/>",
    ));

    let mut attributes = dimension.child("Attributes").content();
    let columns = table.columns.iter().map(|column| (&*column.id, "true"));
    for (id, is_visible) in columns.chain([(table.row_number(), "false")]) {
        let mut attribute = attributes.child("Attribute").content();
        attribute.field("AttributeID", id);
        attribute.fixed(concat!(
            "<AggregationUsage>Default</AggregationUsage>",
            "<AttributeHierarchyEnabled>true</AttributeHierarchyEnabled>",
        ));
        attribute.field("AttributeHierarchyVisible", is_visible);
        attribute.fixed(concat!(
            "<AttributeHierarchyOptimizedState>FullyOptimized",
            "</AttributeHierarchyOptimizedState>",
        ));
    }
    attributes.end();

    write_all_hierarchies(&mut dimension, table, |list, hierarchy| {
        let mut element = list.child("Hierarchy").content();
        element.field("HierarchyID", hierarchy.name);
        element.fixed(concat!(
            "<Enabled>true</Enabled><Visible>true</Visible>",
            "<OptimizedState>FullyOptimized</OptimizedState>",
        ));
    });
}

/// The measures, as the statements that make them.
pub(in crate::data_model) fn script(model: &PlacedModel<'_>, place: ObjectPlace) -> FileGroup {
    let script = ServerObject {
        class: 100_060,
        element: "MdxScript",
        parents: &[("DatabaseID", &model.id), ("CubeID", "Model")],
        id: "MdxScript",
        ..ServerObject::USUAL
    };
    script.define(place, |object| {
        object.fixed("<DefaultScript>true</DefaultScript>");
        let mut commands = object.child("Commands").content();
        commands.fixed(concat!(
            "<Command><Text>CALCULATE; \n",
            "CREATE MEMBER CURRENTCUBE.Measures.[__No measures defined] AS 1, VISIBLE = 0; \n",
            "ALTER CUBE CURRENTCUBE UPDATE DIMENSION Measures, ",
            "Default_Member = [__No measures defined]; </Text></Command>",
        ));
        for measure in model.measures {
            write_measure(&mut commands, measure);
        }
        for measure in model.pivot_measures {
            write_pivot_measure(&mut commands, measure);
        }
        commands.end();

        let mut list = object.child("CalculationProperties").content();
        write_measure_properties(&mut list, model.measures);
        if !(model.measures.is_empty() && model.pivot_measures.is_empty()) {
            write_hidden_default(&mut list);
        }
        write_pivot_measure_properties(&mut list, model.pivot_measures);
    })
}

pub(super) fn write_measure(commands: &mut Element<'_>, measure: &FormulaDefinition) {
    let FormulaDefinition {
        table,
        name,
        formula,
    } = measure;
    let line = "-".repeat(58);
    let statement = create_measure(&dax_table(table), name, formula);
    let mut command = commands.child("Command").content();
    command.field(
        "Text",
        format!(
            "{line}\n-- PowerPivot measures command (do not modify manually) --\n{line}\n\n\n\
             {statement}"
        )
        .as_str(),
    );
    write_annotations(&mut command, &[("FullName", name), ("Table", table)]);
}

pub(super) fn write_pivot_measure(commands: &mut Element<'_>, measure: &PivotMeasure) {
    let PivotMeasure {
        name,
        column,
        summary,
    } = measure;
    let (function, aggregation) = match summary {
        Summary::Sum => ("SUM", "Sum"),
        Summary::Count => ("COUNTA", "Count"),
        Summary::Average => ("AVERAGE", "Average"),
        Summary::Min => ("MIN", "Min"),
        Summary::Max => ("MAX", "Max"),
    };
    let table = dax_table(&column.table);
    let formula = format!("{function}({table}{})", dax_column(&column.column));
    let statement = create_measure(&format!("{MODEL}{table}"), name, &formula);

    let mut command = commands.child("Command").content();
    command.field(
        "Text",
        format!("-- Excel measure command (do not modify manually) --\n\n\n{statement}").as_str(),
    );
    let annotations = [
        ("Type", "Implicit"),
        ("Application", "Excel"),
        ("Column", &column.column),
        ("Aggregation", aggregation),
        ("FullName", name),
        ("Table", &column.table),
    ];
    write_annotations(&mut command, &annotations);
}

const NO_COLORS_AND_FONTS: &str = concat!(
    "<ForeColor/><BackColor/><FontName/><FontSize/><FontFlags/><NonEmptyBehavior/>",
    "<AssociatedMeasureGroupID/><DisplayFolder/><Language/>",
);

pub(super) fn write_measure_properties(list: &mut Element<'_>, measures: &[FormulaDefinition]) {
    for measure in measures {
        let mut property = calculation_property(list, &dax_column(&measure.name));
        property.fixed("<FormatString>''</FormatString>");
        property.fixed(NO_COLORS_AND_FONTS);

        let mut annotations = property.child("Annotations").content();
        for (name, value) in [("Type", "User"), ("IsPrivate", "False")] {
            let mut annotation = annotations.child("Annotation").content();
            annotation.field("Name", name);
            annotation.field("Value", value);
        }
        write_format(&mut annotations, "General");
        annotations.end();
        property.fixed("<Translations/>");
    }
}

/// Of the measure that Excel puts into each model.
pub(super) fn write_hidden_default(list: &mut Element<'_>) {
    let mut hidden = calculation_property(list, "Measures.[__No measures defined]");
    hidden.fixed("<Visible>false</Visible><FormatString/>");
    hidden.fixed(NO_COLORS_AND_FONTS);
    hidden.fixed("<Translations/>");
}

pub(super) fn write_pivot_measure_properties(list: &mut Element<'_>, measures: &[PivotMeasure]) {
    for measure in measures {
        let mut property = calculation_property(list, &dax_column(&measure.name));
        property.fixed("<Visible>false</Visible><FormatString/>");
        property.fixed(NO_COLORS_AND_FONTS);
        property.fixed(concat!(
            "<Translations/><ddl300:VisualizationProperties>",
            "<ddl300:IsSimpleMeasure>true</ddl300:IsSimpleMeasure>",
            "</ddl300:VisualizationProperties>",
        ));
    }
}

fn calculation_property<'e>(list: &'e mut Element<'_>, reference: &str) -> Element<'e> {
    let mut property = list.child("CalculationProperty").content();
    property.field("CalculationReference", reference);
    property.fixed("<CalculationType>Member</CalculationType><Description/>");
    property
}

/// The annotation that says how Excel shows values.
pub(in crate::data_model) fn write_format(annotations: &mut Element<'_>, format: &str) {
    let mut annotation = annotations.child("Annotation").content();
    annotation.field("Name", "Format");
    let mut value = annotation.child("Value").content();
    let tag = value.child("Format").attribute("Format", format);
    _ = tag.attribute("xmlns", "");
}

/// The texts of a data source that are encrypted.
pub(in crate::data_model) struct SealedTexts {
    pub(in crate::data_model) connection: String,
    pub(in crate::data_model) password: String,
}

/// Where a query comes from.
pub(in crate::data_model) fn data_source(
    model: &PlacedModel<'_>,
    query: &TableQuery,
    place: ObjectPlace,
    sealed: &SealedTexts,
) -> FileGroup {
    let source = ServerObject {
        class: 100_003,
        element: "DataSource",
        object_type: Some("RelationalDataSource"),
        parents: &[("DatabaseID", &model.id)],
        id: &query.data_source,
        name: Some(&query.connection),
        ..ServerObject::USUAL
    };
    source.define(place, |object| {
        write_annotations(object, &[("ConnectionEditUISource", "SqlServer")]);
        object.fixed("<PermissionFileList/>");
        object.field("ConnectionString", sealed.connection.as_str());
        object.fixed("<Timeout>P0D</Timeout>");

        let mut user = object.child("ImpersonationInfo").content();
        user.fixed("<ImpersonationMode>ImpersonateCurrentUser</ImpersonationMode><Account/>");
        user.field("Password", sealed.password.as_str());
        user.end();

        object.fixed(concat!(
            "<MaxActiveConnections>10</MaxActiveConnections>",
            "<Isolation>ReadCommitted</Isolation>",
        ));
    })
}

/// The view of the tables that queries load, or none without such a table. Calculated columns
/// belong to the model, so the view doesn't list them.
pub(in crate::data_model) fn view(
    model: &PlacedModel<'_>,
    place: ObjectPlace,
) -> Option<FileGroup> {
    let of_queries = || {
        let tables = model.tables.iter();
        tables.filter_map(|table| Some((table, table.query?)))
    };
    let (_, first) = of_queries().next()?;
    let view = ServerObject {
        class: 100_053,
        element: "DataSourceView",
        parents: &[("DatabaseID", &model.id)],
        id: "Sandbox",
        ..ServerObject::USUAL
    };
    Some(view.define(place, |object| {
        let mut schema = object.child("Schema").content();
        let mut inner = schema
            .child("xs:schema")
            .attribute("id", "NewDataSet")
            .attribute_piece(SCHEMA_NAMESPACES)
            .content();
        let mut set = inner
            .child("xs:element")
            .attribute("name", "NewDataSet")
            .attribute("msdata:IsDataSet", "true")
            .attribute("msdata:Locale", "en-US")
            .content();
        let mut kind = set.child("xs:complexType").content();
        let mut choice = kind
            .child("xs:choice")
            .attribute("minOccurs", 0_u8)
            .attribute("maxOccurs", "unbounded")
            .content();
        for (table, query) in of_queries() {
            // The view itself names the source of its first table.
            let source = (query.data_source != first.data_source).then_some(&*query.data_source);
            super::table_objects::write_view_table(&mut choice, table, query, source);
        }
        choice.end();
        kind.end();
        set.end();
        inner.end();

        schema.fixed(r#"<NewDataSet xmlns=""/>"#);
        schema.end();
        object.field("DataSourceID", &*first.data_source);
    }))
}
