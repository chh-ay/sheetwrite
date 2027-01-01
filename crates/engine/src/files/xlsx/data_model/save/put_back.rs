//! Puts back what Excel's model has and nobody here could read.

use sheetwrite_xlsx::{ColumnName, Definitions, RelationshipDefinition, TableDefinition};

use super::PlannedTable;
use crate::files::xlsx::data_model::objects::ExcelObject;
use sheetwrite_base::same_name;

pub(super) struct PutBack<'a> {
    tables: &'a [PlannedTable],
    /// Those that the old model hasn't. If a column got another name, one of them takes the place
    /// of an old one between the same tables. Two tables can have several.
    new_relationships: Vec<RelationshipDefinition>,
    definitions: &'a mut Definitions,
}

impl<'a> PutBack<'a> {
    pub(super) fn new(
        old: &Definitions,
        tables: &'a [PlannedTable],
        definitions: &'a mut Definitions,
    ) -> Self {
        let is_new = |one: &&RelationshipDefinition| {
            let mut old_ones = old.relationships.iter();
            !old_ones.any(|known| known.joins_columns_of(one))
        };
        let new_relationships = definitions.relationships.iter().filter(is_new);
        Self {
            tables,
            new_relationships: new_relationships.cloned().collect(),
            definitions,
        }
    }

    /// False if the new model can't have the object. One that the document has replaced isn't lost,
    /// and neither is one of a table that is lost itself.
    pub(super) fn keeps(&mut self, object: ExcelObject<'_>) -> bool {
        let tables = self.tables;
        match object {
            ExcelObject::CalculatedColumn(column) => {
                // Its values aren't in the file in a form that can be read.
                self.table(&column.table).is_none_or(|known| {
                    let mut now = known.calculated_columns.iter();
                    now.any(|one| same_name(&one.name, &column.name))
                })
            }
            ExcelObject::Hierarchy(table, hierarchy) => {
                let Some(known) = self.table(table) else {
                    return true;
                };
                let mut now = known.hierarchies.iter();
                if now.any(|one| same_name(&one.name, &hierarchy.name)) {
                    return true;
                }
                let mut levels = hierarchy.levels.iter();
                let can_stay = levels.all(|level| has_column(tables, table, level));
                if can_stay {
                    known.hierarchies.push(hierarchy.clone());
                }
                can_stay
            }
            ExcelObject::DateTable(table, column) => {
                let Some(known) = self.table(table) else {
                    return true;
                };
                if known.date_column.is_none() && has_column(tables, table, column) {
                    known.date_column = Some(column.to_owned());
                }
                known.date_column.is_some()
            }
            ExcelObject::Relationship(one) => self.keeps_relationship(one),
            ExcelObject::Measure(measure) => {
                let mut now = self.definitions.measures.iter();
                if now.any(|one| same_name(&one.name, &measure.name)) {
                    return true;
                }
                let mut columns = tables.iter().flat_map(|table| &table.columns);
                let is_free = !columns.any(|column| same_name(&column.name, &measure.name));
                let can_stay = is_free && tables.iter().any(|one| one.name == measure.table);
                if can_stay {
                    self.definitions.measures.push(measure.clone());
                }
                can_stay
            }
        }
    }

    fn keeps_relationship(&mut self, one: &RelationshipDefinition) -> bool {
        let (foreign, primary) = (&one.foreign_key, &one.primary_key);
        let replaced_by = self.new_relationships.iter().position(|new| {
            new.foreign_key.table == foreign.table && new.primary_key.table == primary.table
        });
        if let Some(place) = replaced_by {
            self.new_relationships.swap_remove(place);
            return true;
        }

        let is_there = |key: &ColumnName| has_column(self.tables, &key.table, &key.column);
        let can_stay = is_there(foreign) && is_there(primary);
        if can_stay {
            self.definitions.relationships.push(one.clone());
        }
        can_stay
    }

    fn table(&mut self, name: &str) -> Option<&mut TableDefinition> {
        let mut tables = self.definitions.tables.iter_mut();
        tables.find(|table| table.name == name)
    }
}

fn has_column(tables: &[PlannedTable], table: &str, column: &str) -> bool {
    let of_table = tables.iter().find(|one| one.name == table);
    of_table.is_some_and(|found| found.columns.iter().any(|one| one.name == column))
}
