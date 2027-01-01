use super::*;
use crate::data_model::new_model::TableQuery;

const TABLES: &str = r#"<Load><ObjectDefinition><Dimension><ID>Sales_1</ID><Name>Sales</Name><Type>Regular</Type>
<Attributes>
<Attribute><ID>Customer_1</ID><Name>Customer &amp; co</Name><OrderByAttributeID>Customer_1</OrderByAttributeID></Attribute>
<Attribute><ID>Double</ID><Name>Double</Name><AttributeHierarchyVisible>false</AttributeHierarchyVisible>
<KeyColumns><KeyColumn><Source><Expression>[Amount] * 2</Expression></Source></KeyColumn></KeyColumns></Attribute>
<Attribute><ID>RowNumber</ID><Name>RowNumber</Name><Type>RowNumber</Type><AttributeHierarchyVisible>false</AttributeHierarchyVisible></Attribute>
</Attributes>
<Relationships><Relationship><ID>r1</ID>
<FromRelationshipEnd><DimensionID>Sales_1</DimensionID><Attributes><Attribute><AttributeID>Customer_1</AttributeID></Attribute></Attributes></FromRelationshipEnd>
<ToRelationshipEnd><DimensionID>Days_1</DimensionID><Attributes><Attribute><AttributeID>Day_1</AttributeID></Attribute></Attributes></ToRelationshipEnd>
</Relationship></Relationships><Novelty><Name>new in 2030</Name></Novelty>
</Dimension></ObjectDefinition></Load>"#;

const DAYS: &str = r#"<Load><ObjectDefinition><Dimension><ID>Days_1</ID><Name>Days</Name><Type>Time</Type>
<Attributes><Attribute><ID>Day_1</ID><Name>Day</Name><Type>Date</Type></Attribute><Attribute><ID>Year_1</ID><Name>Year</Name></Attribute></Attributes>
<Hierarchies><Hierarchy><ID>h</ID><Name>Calendar</Name><Levels>
<Level><SourceAttributeID>Year_1</SourceAttributeID></Level><Level><SourceAttributeID>Day_1</SourceAttributeID></Level>
</Levels></Hierarchy></Hierarchies></Dimension></ObjectDefinition></Load>"#;

fn read(measure_groups: &[&str], script: &str) -> (Definitions, LeftOuts) {
    let commands = format!(
        "<Load><ObjectDefinition><MdxScript><Commands><Command><Text>{script}</Text></Command></Commands></MdxScript></ObjectDefinition></Load>"
    );
    let read = read_definitions(&DefinitionFiles {
        tables: vec![TABLES.into(), DAYS.into()],
        measure_groups: measure_groups.iter().map(|xml| (*xml).into()).collect(),
        cubes: Vec::new(),
        scripts: vec![commands.into_bytes()],
    })
    .unwrap();
    assert_eq!(read.table_ids, ["Sales_1", "Days_1"]);
    (read.definitions, read.left_outs)
}

fn measures(script: &str) -> Vec<[String; 3]> {
    let found = read(&[], script).0.measures.into_iter();
    found
        .map(|measure| [measure.table, measure.name, measure.formula])
        .collect()
}

#[test]
fn tables_and_columns_have_the_names_that_people_see() {
    let (found, _) = read(&[], "");
    let [sales, days] = &*found.tables else {
        panic!("two tables, not {:?}", found.tables);
    };

    let [double] = &*sales.calculated_columns else {
        panic!("one calculated column, not {:?}", sales.calculated_columns);
    };
    assert_eq!(
        [&*double.name, &*double.formula],
        ["Double", "[Amount] * 2"]
    );
    assert_eq!(days.date_column.as_deref(), Some("Day"));
    assert_eq!(days.hierarchies[0].name, "Calendar");
    assert_eq!(days.hierarchies[0].levels, ["Year", "Day"]);
    assert_eq!(found.relationships[0].foreign_key.column, "Customer & co");
    assert_eq!(found.relationships[0].primary_key.table, "Days");
}

#[test]
fn a_relationship_is_active_if_a_measure_group_uses_it() {
    let group = "<Load><ObjectDefinition><MeasureGroup><Dimensions><Dimension><RelationshipID>r1</RelationshipID></Dimension></Dimensions></MeasureGroup></ObjectDefinition></Load>";

    assert!(!read(&[group], "").0.relationships[0].is_inactive);
    assert!(read(&[], "").0.relationships[0].is_inactive);
}

#[test]
fn what_is_not_read_is_counted() {
    let script = "CREATE KPI CURRENTCUBE.[Total] AS Measures.[Total]; CALCULATE;";
    let (_, left_out) = read(&[], script);

    let expected = [
        (LeftOut::HiddenColumn, 1),
        (LeftOut::Statement("CREATE KPI".into()), 1),
        (LeftOut::Element("Novelty".into()), 1),
    ];
    assert_eq!(left_out, LeftOuts::from(expected));
}

/// Each of these settings is lost when the model is written anew, so a person has to hear of it.
#[test]
fn every_setting_that_a_new_model_loses_is_counted() {
    let table = TABLES.replace(
        "<OrderByAttributeID>Customer_1</OrderByAttributeID>",
        "<OrderByAttributeID>Double</OrderByAttributeID><Type>ImageUrl</Type><Description>who buys</Description><DefaultAggregateFunction>Count</DefaultAggregateFunction><FormatString>0.00</FormatString>",
    );
    let cube = "<Load><ObjectDefinition><Cube><Dimensions><Dimension><Visible>false</Visible><Hierarchies><Hierarchy><Visible>false</Visible></Hierarchy></Hierarchies></Dimension></Dimensions></Cube></ObjectDefinition></Load>";
    let read = read_definitions(&DefinitionFiles {
        tables: vec![table.into_bytes()],
        cubes: vec![cube.into()],
        ..DefinitionFiles::default()
    })
    .unwrap();

    let expected = [
        LeftOut::ColumnFormat,
        LeftOut::HiddenColumn,
        LeftOut::HiddenTable,
        LeftOut::HiddenHierarchy,
        LeftOut::SortColumn,
        LeftOut::DefaultSummary,
        LeftOut::DataCategory,
        LeftOut::Description,
        LeftOut::BrokenRelationship,
        LeftOut::Element("Novelty".to_owned()),
    ];
    assert_eq!(read.left_outs, expected.map(|what| (what, 1)).into());
}

#[test]
fn a_query_that_gives_its_table_only_a_part_is_told_from_a_whole_one() {
    let query = TableQuery {
        name: "Plan 2026/27".to_owned(),
        connection: String::new(),
        data_source: String::new(),
    };
    let takes_all = |statement| table_objects::takes_whole_query(statement, &query);

    assert!(takes_all("SELECT * FROM [Plan 2026/27]"));
    assert!(takes_all("SELECT [Plan 2026/27].*   FROM [Plan 2026/27]"));
    assert!(!takes_all(
        "SELECT [Plan 2026/27].[Region]   FROM [Plan 2026/27]"
    ));
    assert!(!takes_all(
        "SELECT [Plan 2026/27].*   FROM [Plan 2026/27]   WHERE ([Region] = 'East')"
    ));
}

#[test]
fn a_hidden_measure_and_a_level_with_its_own_name_are_counted() {
    let property = |measure: &str, more: &str| {
        format!("<CalculationProperty><CalculationReference>{measure}</CalculationReference><Visible>false</Visible>{more}</CalculationProperty>")
    };
    let script = format!(
        "<Load><ObjectDefinition><MdxScript><Commands><Command><Text>CREATE MEASURE Sales[Secret]=1;</Text></Command></Commands><CalculationProperties>{}{}{}</CalculationProperties></MdxScript></ObjectDefinition></Load>",
        property("[Secret]", ""),
        property("Measures.[__No measures defined]", ""),
        property("[Sum of Amount]", "<VisualizationProperties><IsSimpleMeasure>true</IsSimpleMeasure></VisualizationProperties>"),
    );
    let level = "<Level><Name>Day</Name><SourceAttributeID>Day_1</SourceAttributeID></Level>";
    let renamed =
        "<Level><Name>Year of sale</Name><SourceAttributeID>Year_1</SourceAttributeID></Level>";
    let days = DAYS.replace("<Levels>", &format!("<Levels>{renamed}{level}"));

    let read = read_definitions(&DefinitionFiles {
        tables: vec![days.into_bytes()],
        scripts: vec![script.into_bytes()],
        ..DefinitionFiles::default()
    })
    .unwrap();
    let expected = [(LeftOut::HiddenMeasure, 1), (LeftOut::LevelName, 1)];
    assert_eq!(read.left_outs, LeftOuts::from(expected));
}

#[test]
fn a_measure_ends_at_the_semicolon_that_ends_its_statement() {
    let script = "-- a comment; with one\nCREATE MEASURE 'It''s'[A]]b;c]=IF([x;y]=\"a;b\", 1 /* ; */, 2);\nCREATE MEASURE Days[Count]=COUNTROWS(Days)\n;";

    let expected = [
        ["It's", "A]b;c", "IF([x;y]=\"a;b\", 1 /* ; */, 2)"],
        ["Days", "Count", "COUNTROWS(Days)"],
    ];
    assert_eq!(measures(script), expected);
}

#[test]
fn a_measure_that_excel_made_for_a_pivot_is_no_measure() {
    let script = "CREATE MEASURE [Model].'Sales'[Sum of Amount]=SUM('Sales'[Amount]);";
    let (found, left_out) = read(&[], script);

    assert!(found.measures.is_empty());
    assert!(!left_out
        .keys()
        .any(|what| matches!(what, LeftOut::Statement(_))));
}

#[test]
fn the_hidden_measures_of_a_kpi_belong_to_it() {
    // As Excel's Power Pivot window writes one.
    let script = "CREATE MEASURE 'Sales'[Total]=SUM(Sales[Amount]);\nCREATE MEASURE 'Sales'[_Total Goal] = 100; \nCREATE MEASURE 'Sales'[_Total Status] = if(ISBLANK('Sales'[Total]),BLANK(),1);\nCREATE KPI CURRENTCUBE.[Total] AS Measures.[Total], ASSOCIATED_MEASURE_GROUP = 'Sales', GOAL = Measures.[_Total Goal], STATUS = Measures.[_Total Status];";
    let names = |script: &str| -> Vec<String> {
        let (found, _) = read(&[], script);
        found.measures.into_iter().map(|one| one.name).collect()
    };
    assert_eq!(names(script), ["Total"]);

    let used = format!("{script}CREATE MEASURE 'Sales'[Left]=[_Total Goal]-[Total];");
    assert_eq!(names(&used), ["Total", "Left", "_Total Goal"]);
}
