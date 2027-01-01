//! What a data model says about its tables: relationships, measures, calculated columns, hierarchies
//! and date tables, by the names that Excel gives them.

pub(super) mod script;
pub(super) mod server_objects;
pub(super) mod table_objects;
mod words;

use std::collections::BTreeMap;
use std::fmt;

use rustc_hash::{FxHashMap, FxHashSet};

use self::script::{dax_column, read_script};
use self::words::{is_usual, UsualElements};
use crate::error::Result;
use crate::xml::reader::{Token, XmlReader};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Definitions {
    pub tables: Vec<TableDefinition>,
    pub relationships: Vec<RelationshipDefinition>,
    /// Without those that Excel made for a value field of a pivot.
    pub measures: Vec<FormulaDefinition>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TableDefinition {
    pub name: String,
    pub calculated_columns: Vec<FormulaDefinition>,
    pub hierarchies: Vec<HierarchyDefinition>,
    /// Of a table that is marked as a date table.
    pub date_column: Option<String>,
}

/// A measure or a calculated column.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FormulaDefinition {
    pub table: String,
    pub name: String,
    /// DAX, without a leading `=`.
    pub formula: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HierarchyDefinition {
    pub name: String,
    /// The columns, outermost first.
    pub levels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RelationshipDefinition {
    pub foreign_key: ColumnName,
    pub primary_key: ColumnName,
    pub is_inactive: bool,
}

impl RelationshipDefinition {
    #[must_use]
    pub fn joins_columns_of(&self, other: &Self) -> bool {
        self.foreign_key == other.foreign_key && self.primary_key == other.primary_key
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ColumnName {
    pub table: String,
    pub column: String,
}

/// `Sales[Amount]`, for a person.
impl fmt::Display for ColumnName {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}[{}]", self.table, self.column)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LeftOut {
    ColumnFormat,
    MeasureFormat,
    HiddenColumn,
    HiddenTable,
    HiddenMeasure,
    HiddenHierarchy,
    /// A level of a hierarchy that isn't called like its column.
    LevelName,
    /// A column that another one gives the order.
    SortColumn,
    /// How a pivot summarizes a column if nobody says it.
    DefaultSummary,
    /// What a column holds for a person, such as the address of an image.
    DataCategory,
    /// A table takes only some of the rows or columns that its query gives.
    QuerySelection,
    Description,
    DisplayFolder,
    Perspective,
    Role,
    /// It names a table or a column that the model doesn't have.
    BrokenRelationship,
    /// A statement that defines no measure, by its first words.
    Statement(String),
    /// An element that Excel doesn't write by itself, or that says something unusual.
    Element(String),
}

/// What isn't read, and how often. A part that is kept still has it; one written anew doesn't.
pub type LeftOuts = BTreeMap<LeftOut, u32>;

pub(super) fn leave_out(left_out: &mut LeftOuts, what: LeftOut) {
    *left_out.entry(what).or_default() += 1;
}

/// The unpacked files of a model that define something.
#[derive(Debug, Default)]
pub(super) struct DefinitionFiles {
    /// `Sales.0.dim.xml`, one for each table.
    pub(super) tables: Vec<Vec<u8>>,
    /// `Sales.0.det.xml`: which relationships are active.
    pub(super) measure_groups: Vec<Vec<u8>>,
    /// `Model.0.cub.xml`: which tables are hidden.
    pub(super) cubes: Vec<Vec<u8>>,
    /// `MdxScript.0.scr.xml`: the measures.
    pub(super) scripts: Vec<Vec<u8>>,
}

#[derive(Debug, Default)]
pub struct ReadDefinitions {
    pub definitions: Definitions,
    /// Excel's id of each table, which stays when somebody renames it.
    pub table_ids: Vec<String>,
    pub left_outs: LeftOuts,
}

pub(super) fn read_definitions(files: &DefinitionFiles) -> Result<ReadDefinitions> {
    let mut definitions = Definitions::default();
    let mut left_outs = LeftOuts::new();
    let left_out = &mut left_outs;
    let usual = &UsualElements::new();

    let mut active = FxHashSet::default();
    for xml in &files.measure_groups {
        walk(xml, usual, left_out, &mut |path, text, _| {
            if let [.., "RelationshipID"] = path {
                active.insert(text.to_owned());
            }
        })?;
    }
    for xml in &files.cubes {
        walk(xml, usual, left_out, &mut read_cube)?;
    }

    let mut tables = Vec::with_capacity(files.tables.len());
    for xml in &files.tables {
        let mut table = OpenTable::default();
        walk(xml, usual, left_out, &mut |path, text, left_out| {
            table.read(path, text, left_out);
        })?;
        tables.push(table);
    }
    for table in &tables {
        for relationship in &table.relationships {
            match relationship.with_names(&tables, &active) {
                Some(named) => definitions.relationships.push(named),
                None => leave_out(left_out, LeftOut::BrokenRelationship),
            }
        }
    }
    let table_ids = tables.iter().map(|table| table.id.clone()).collect();
    definitions.tables = tables.into_iter().map(OpenTable::finish).collect();

    let mut property = OpenMeasureProperty::default();
    let mut hidden = FxHashSet::default();
    for xml in &files.scripts {
        walk(xml, usual, left_out, &mut |path, text, left_out| {
            let mut names = path.iter();
            let place = names.position(|name| *name == "CalculationProperty");
            match (path, place) {
                ([.., "Command", "Text"], _) => {
                    read_script(text, &mut definitions.measures, left_out);
                }
                ([.., "CalculationProperty"], _) => {
                    hidden.extend(std::mem::take(&mut property).hidden_measure());
                }
                (_, Some(around)) => property.read(&path[around + 1..], text, left_out),
                _ => {}
            }
        })?;
    }
    // Excel also hides helpers of its own, which aren't read as measures.
    for measure in &definitions.measures {
        if hidden.contains(&dax_column(&measure.name)) {
            leave_out(left_out, LeftOut::HiddenMeasure);
        }
    }
    Ok(ReadDefinitions {
        definitions,
        table_ids,
        left_outs,
    })
}

/// The name of each column by Excel's id of it. `table` is the file that defines the table.
pub(super) fn column_names(table: &[u8]) -> Result<FxHashMap<String, String>> {
    let mut open = OpenTable::default();
    let usual = &UsualElements::new();
    walk(
        table,
        usual,
        &mut LeftOuts::new(),
        &mut |path, text, left_out| {
            open.read(path, text, left_out);
        },
    )?;
    let columns = open.columns.into_iter();
    Ok(columns.map(|column| (column.id, column.name)).collect())
}

/// Takes the path and the text of an element when it ends.
type ReadElement<'r> = dyn FnMut(&[&str], &str, &mut LeftOuts) + 'r;

/// The text of an element with others in it is empty.
fn walk(
    xml: &[u8],
    usual: &UsualElements,
    left_out: &mut LeftOuts,
    read: &mut ReadElement<'_>,
) -> Result<()> {
    let mut reader = XmlReader::new(xml, "xl/model/item.data");
    let mut path = Vec::new();
    let mut usual_texts = Vec::new();
    let mut text = String::new();

    loop {
        match reader.next_token()? {
            Token::Start(tag) => {
                text.clear();
                if let Some((name, usual_text)) = usual.find(tag.local_name()) {
                    path.push(name);
                    usual_texts.push(usual_text);
                } else {
                    let unknown = String::from_utf8_lossy(tag.local_name()).into_owned();
                    leave_out(left_out, LeftOut::Element(unknown));
                    reader.skip_element()?;
                }
            }
            Token::Text(piece) => text.push_str(&piece.decode()),
            Token::End => {
                let value = text.trim();
                read(&path, value, left_out);
                note_what_people_set(&path, value, left_out);

                let ended = path.pop().zip(usual_texts.pop());
                if let Some((name, _)) = ended.filter(|(_, usual)| !is_usual(usual, value)) {
                    leave_out(left_out, LeftOut::Element(name.to_owned()));
                }
                text.clear();
            }
            Token::Finish => return Ok(()),
        }
    }
}

/// What can stand in the definition of a table, a column, a measure or the whole model.
fn note_what_people_set(path: &[&str], text: &str, left_out: &mut LeftOuts) {
    let what = match path {
        [.., "Description"] => LeftOut::Description,
        [.., "DisplayFolder" | "AttributeHierarchyDisplayFolder"] => LeftOut::DisplayFolder,
        [.., "DefaultAggregateFunction"] => LeftOut::DefaultSummary,
        [.., "PerspectiveFileList"] => LeftOut::Perspective,
        [.., "PermissionFileList"] => LeftOut::Role,
        _ => return,
    };
    if !text.is_empty() {
        leave_out(left_out, what);
    }
}

fn read_cube(path: &[&str], text: &str, left_out: &mut LeftOuts) {
    let hidden = match path {
        [.., "Dimensions", "Dimension", "Visible"] => LeftOut::HiddenTable,
        [.., "Hierarchies", "Hierarchy", "Visible"] => LeftOut::HiddenHierarchy,
        _ => return,
    };
    if text == "false" {
        leave_out(left_out, hidden);
    }
}

#[derive(Debug, Default)]
struct OpenMeasureProperty {
    /// `[Total]`.
    measure: String,
    annotation: String,
    is_hidden: bool,
    /// Excel makes and hides such a measure for a value of a pivot.
    is_of_pivot: bool,
}

impl OpenMeasureProperty {
    fn hidden_measure(self) -> Option<String> {
        (self.is_hidden && !self.is_of_pivot).then_some(self.measure)
    }

    fn read(&mut self, field: &[&str], text: &str, left_out: &mut LeftOuts) {
        match field {
            ["CalculationReference"] => text.clone_into(&mut self.measure),
            ["Visible"] => self.is_hidden |= text == "false",
            ["VisualizationProperties", "IsSimpleMeasure"] => self.is_of_pivot = text == "true",
            ["Annotations", "Annotation", "Name"] => text.clone_into(&mut self.annotation),
            ["Annotations", "Annotation", "Value"] if self.annotation == "IsPrivate" => {
                self.is_hidden |= text == "True";
            }
            ["FormatString"] if !matches!(text, "" | "''") => {
                leave_out(left_out, LeftOut::MeasureFormat);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Default)]
struct OpenLevel {
    name: String,
    /// By its id.
    column: String,
}

#[derive(Debug, Default)]
struct OpenTable {
    id: String,
    name: String,
    is_date_table: bool,
    columns: Vec<OpenColumn>,
    column: OpenColumn,
    hierarchies: Vec<HierarchyDefinition>,
    hierarchy_name: String,
    levels: Vec<OpenLevel>,
    level: OpenLevel,
    relationships: Vec<OpenRelationship>,
    relationship: OpenRelationship,
}

#[derive(Debug, Default)]
struct OpenColumn {
    id: String,
    name: String,
    kind: String,
    formula: Option<String>,
    is_hidden: bool,
    sort_column: String,
}

/// By the ids of its tables and columns.
#[derive(Debug, Default)]
struct OpenRelationship {
    id: String,
    foreign_key: OpenEnd,
    primary_key: OpenEnd,
}

#[derive(Debug, Default)]
struct OpenEnd {
    table: String,
    column: String,
}

impl OpenTable {
    fn read(&mut self, path: &[&str], text: &str, left_out: &mut LeftOuts) {
        let value = || text.to_owned();
        match path {
            ["Load", "ObjectDefinition", "Dimension", "ID"] => self.id = value(),
            ["Load", "ObjectDefinition", "Dimension", "Name"] => self.name = value(),
            ["Load", "ObjectDefinition", "Dimension", "Type"] => {
                self.is_date_table = text == "Time";
            }
            ["Load", "ObjectDefinition", "Dimension", "Attributes", "Attribute"] => {
                self.end_column(left_out);
            }
            ["Load", "ObjectDefinition", "Dimension", "Attributes", "Attribute", field @ ..] => {
                self.column.read(field, text, left_out);
            }

            [.., "Hierarchy", "Name"] => self.hierarchy_name = value(),
            [.., "Level", "Name"] => self.level.name = value(),
            [.., "Level", "SourceAttributeID"] => self.level.column = value(),
            [.., "Levels", "Level"] => self.levels.push(std::mem::take(&mut self.level)),
            [.., "Hierarchies", "Hierarchy"] => self.end_hierarchy(left_out),

            [.., "Relationship", "ID"] => self.relationship.id = value(),
            [.., "FromRelationshipEnd", "DimensionID"] => {
                self.relationship.foreign_key.table = value();
            }
            [.., "FromRelationshipEnd", "Attributes", "Attribute", "AttributeID"] => {
                self.relationship.foreign_key.column = value();
            }
            [.., "ToRelationshipEnd", "DimensionID"] => {
                self.relationship.primary_key.table = value();
            }
            [.., "ToRelationshipEnd", "Attributes", "Attribute", "AttributeID"] => {
                self.relationship.primary_key.column = value();
            }
            [.., "Relationships", "Relationship"] => {
                self.relationships
                    .push(std::mem::take(&mut self.relationship));
            }
            _ => {}
        }
    }

    fn end_column(&mut self, left_out: &mut LeftOuts) {
        let column = std::mem::take(&mut self.column);
        // Excel hides the column that counts the rows.
        if column.is_hidden && column.kind != "RowNumber" {
            leave_out(left_out, LeftOut::HiddenColumn);
        }
        if !column.sort_column.is_empty() && column.sort_column != column.id {
            leave_out(left_out, LeftOut::SortColumn);
        }
        if !matches!(&*column.kind, "" | "Regular" | "Date" | "RowNumber") {
            leave_out(left_out, LeftOut::DataCategory);
        }
        self.columns.push(column);
    }

    fn end_hierarchy(&mut self, left_out: &mut LeftOuts) {
        let mut levels = Vec::with_capacity(self.levels.len());
        for OpenLevel { name, column } in std::mem::take(&mut self.levels) {
            let column_name = self.column_name(&column).unwrap_or(&column);
            if !name.is_empty() && name != column_name {
                leave_out(left_out, LeftOut::LevelName);
            }
            levels.push(column_name.to_owned());
        }
        self.hierarchies.push(HierarchyDefinition {
            name: std::mem::take(&mut self.hierarchy_name),
            levels,
        });
    }

    fn column_name(&self, id: &str) -> Option<&str> {
        let column = self.columns.iter().find(|column| column.id == id)?;
        Some(&column.name)
    }

    fn finish(self) -> TableDefinition {
        let mut date_column = None;
        let mut calculated_columns = Vec::new();
        for column in self.columns {
            if self.is_date_table && column.kind == "Date" {
                date_column = Some(column.name.clone());
            }
            if let Some(formula) = column.formula {
                calculated_columns.push(FormulaDefinition {
                    table: self.name.clone(),
                    name: column.name,
                    formula,
                });
            }
        }
        TableDefinition {
            name: self.name,
            calculated_columns,
            hierarchies: self.hierarchies,
            date_column,
        }
    }
}

impl OpenColumn {
    fn read(&mut self, field: &[&str], text: &str, left_out: &mut LeftOuts) {
        match field {
            ["ID"] => text.clone_into(&mut self.id),
            ["Name"] => text.clone_into(&mut self.name),
            ["Type"] => text.clone_into(&mut self.kind),
            ["AttributeHierarchyVisible"] => self.is_hidden = text == "false",
            ["OrderByAttributeID"] => text.clone_into(&mut self.sort_column),
            ["KeyColumns", "KeyColumn", "Source", "Expression"] => {
                self.formula = Some(text.to_owned());
            }
            ["FormatString"] if !is_usual_format(text) => {
                leave_out(left_out, LeftOut::ColumnFormat);
            }
            _ => {}
        }
    }
}

/// What Excel gives a column of dates by itself.
const USUAL_DATE_FORMAT: &str = "General Date";
/// What Excel gives a column of TRUE and FALSE by itself.
const USUAL_LOGICAL_FORMAT: &str = r#""TRUE";"TRUE";"FALSE""#;

fn is_usual_format(format: &str) -> bool {
    matches!(format, "" | USUAL_DATE_FORMAT | USUAL_LOGICAL_FORMAT)
}

impl OpenRelationship {
    fn with_names(
        &self,
        tables: &[OpenTable],
        active: &FxHashSet<String>,
    ) -> Option<RelationshipDefinition> {
        Some(RelationshipDefinition {
            foreign_key: self.foreign_key.with_names(tables)?,
            primary_key: self.primary_key.with_names(tables)?,
            is_inactive: !active.contains(&self.id),
        })
    }
}

impl OpenEnd {
    fn with_names(&self, tables: &[OpenTable]) -> Option<ColumnName> {
        let table = tables.iter().find(|table| table.id == self.table)?;
        Some(ColumnName {
            table: table.name.clone(),
            column: table.column_name(&self.column)?.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests;
