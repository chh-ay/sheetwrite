//! The objects that a data model has besides its tables: as a workbook has them, and as an Excel
//! file has them. Each `match` on one of them answers for every kind, so a new kind has to be read,
//! kept, written and put back.

use std::fmt;

use sheetwrite_document::{
    CalculatedColumn, DateTable, Document, DocumentObject, Hierarchy, Measure, ObjectId,
    ObjectScope, ObjectType, OnDemandObject, Relationship,
};
use sheetwrite_xlsx::{
    Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModelObject<'a> {
    CalculatedColumn(&'a CalculatedColumn),
    Hierarchy(&'a Hierarchy),
    DateTable(&'a DateTable),
    Relationship(&'a Relationship),
    Measure(&'a Measure),
}

impl<'a> ModelObject<'a> {
    /// The calculated columns come first, because hierarchies can name them.
    pub(super) fn all(document: &'a Document) -> Vec<Self> {
        let types = [
            ObjectType::CalculatedColumn,
            ObjectType::Hierarchy,
            ObjectType::DateTable,
            ObjectType::Relationship,
            ObjectType::Measure,
        ];
        let mut all = Vec::new();
        for object_type in types {
            let first = all.len();
            all.extend(Self::of_type(document, object_type));
            all[first..].sort_by_key(|object: &Self| object.position());
        }
        all
    }

    pub(super) fn of_type(
        document: &'a Document,
        object_type: ObjectType,
    ) -> impl Iterator<Item = Self> {
        let scope = ObjectScope::Workbook;
        let objects = document.objects().iter(&scope, object_type);
        objects.filter_map(Self::of)
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a data model has no other types"
    )]
    fn of(object: &'a DocumentObject) -> Option<Self> {
        Some(match object.on_demand()? {
            OnDemandObject::CalculatedColumn(one) => Self::CalculatedColumn(one),
            OnDemandObject::Hierarchy(one) => Self::Hierarchy(one),
            OnDemandObject::DateTable(one) => Self::DateTable(one),
            OnDemandObject::Relationship(one) => Self::Relationship(one),
            OnDemandObject::Measure(one) => Self::Measure(one),
            _ => return None,
        })
    }

    pub(super) const fn measure(&self) -> Option<&'a Measure> {
        match *self {
            Self::Measure(one) => Some(one),
            Self::CalculatedColumn(_)
            | Self::Hierarchy(_)
            | Self::DateTable(_)
            | Self::Relationship(_) => None,
        }
    }

    pub(super) fn to_object(self) -> OnDemandObject {
        match self {
            Self::CalculatedColumn(one) => OnDemandObject::CalculatedColumn(one.clone()),
            Self::Hierarchy(one) => OnDemandObject::Hierarchy(one.clone()),
            Self::DateTable(one) => OnDemandObject::DateTable(one.clone()),
            Self::Relationship(one) => OnDemandObject::Relationship(one.clone()),
            Self::Measure(one) => OnDemandObject::Measure(one.clone()),
        }
    }

    const fn position(self) -> u32 {
        match self {
            Self::CalculatedColumn(one) => one.position,
            Self::Measure(one) => one.position,
            Self::Hierarchy(_) | Self::DateTable(_) | Self::Relationship(_) => 0,
        }
    }

    pub(super) const fn id(self) -> &'a ObjectId {
        match self {
            Self::CalculatedColumn(one) => &one.id,
            Self::Hierarchy(one) => &one.id,
            Self::DateTable(one) => &one.id,
            Self::Relationship(one) => &one.id,
            Self::Measure(one) => &one.id,
        }
    }
}

/// For a person, after "the".
impl fmt::Display for ModelObject<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CalculatedColumn(one) => write!(out, "calculated column {}", one.name.as_str()),
            Self::Hierarchy(one) => write!(out, "hierarchy {}", one.name.as_str()),
            Self::DateTable(one) => write!(out, "mark of the date table {}", one.id.as_str()),
            Self::Relationship(one) => write!(out, "relationship {}", one.id.as_str()),
            Self::Measure(one) => write!(out, "measure {}", one.name.as_str()),
        }
    }
}

/// The calculated column of a table that `is_it` finds.
pub(super) fn calculated_column<'a>(
    mut objects: impl Iterator<Item = ModelObject<'a>>,
    table: &ObjectId,
    is_it: impl Fn(&CalculatedColumn) -> bool,
) -> Option<&'a CalculatedColumn> {
    objects.find_map(|object| {
        let ModelObject::CalculatedColumn(one) = object else {
            return None;
        };
        (one.table_id == *table && is_it(one)).then_some(one)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExcelObject<'a> {
    CalculatedColumn(&'a FormulaDefinition),
    /// With the name of its table.
    Hierarchy(&'a str, &'a HierarchyDefinition),
    /// The names of the table and its column.
    DateTable(&'a str, &'a str),
    Relationship(&'a RelationshipDefinition),
    Measure(&'a FormulaDefinition),
}

impl<'a> ExcelObject<'a> {
    /// In the order of [`ModelObject::all`], each with its position among those of its kind.
    pub(super) fn all(definitions: &'a Definitions) -> Vec<(u32, Self)> {
        let mut all = Vec::new();
        for table in &definitions.tables {
            let columns = table.calculated_columns.iter().map(Self::CalculatedColumn);
            all.extend((0..).zip(columns));
        }
        for table in &definitions.tables {
            let hierarchies = table.hierarchies.iter();
            all.extend(hierarchies.map(|one| (0, Self::Hierarchy(&table.name, one))));
            let mark = table.date_column.iter();
            all.extend(mark.map(|column| (0, Self::DateTable(&table.name, column))));
        }
        let relationships = definitions.relationships.iter();
        all.extend(relationships.map(|one| (0, Self::Relationship(one))));
        all.extend((0..).zip(definitions.measures.iter().map(Self::Measure)));
        all
    }
}

/// For a person, after "the".
impl fmt::Display for ExcelObject<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CalculatedColumn(one) => {
                write!(out, "calculated column {}[{}]", one.table, one.name)
            }
            Self::Hierarchy(table, one) => write!(out, "hierarchy {table}[{}]", one.name),
            Self::DateTable(table, _) => write!(out, "mark of the date table {table}"),
            Self::Relationship(one) => {
                let (foreign, primary) = (&one.foreign_key, &one.primary_key);
                write!(out, "relationship from {foreign} to {primary}")
            }
            Self::Measure(one) => write!(out, "measure {}", one.name),
        }
    }
}
