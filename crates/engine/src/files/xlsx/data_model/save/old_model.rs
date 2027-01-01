use std::borrow::Cow;

use sheetwrite_xlsx::{
    Definitions, Error, LeftOut, ModelReader, ReadDefinitions, TableLayout, TableSource,
};

use crate::calc::same_name;

/// The model of the file that the workbook came from.
#[derive(Debug)]
pub struct OldModel {
    pub(super) reader: ModelReader<Vec<u8>>,
    pub(super) definitions: Definitions,
    pub(super) tables: Vec<OldTable>,
    pub(super) left_out: Vec<String>,
}

#[derive(Debug)]
pub(super) struct OldTable {
    pub(super) name: String,
    pub(super) source: TableSource,
    pub(super) layout: TableLayout,
}

impl OldModel {
    pub fn read(reader: ModelReader<Vec<u8>>) -> Result<Self, Error> {
        let ReadDefinitions {
            definitions,
            table_ids,
            left_outs,
        } = reader.definitions()?;
        let sources = reader.table_sources(&table_ids)?;
        let known = definitions.tables.iter().zip(&table_ids).zip(sources);
        let tables = known.map(|((table, id), source)| {
            Ok(OldTable {
                name: table.name.clone(),
                source,
                layout: reader.table(id)?,
            })
        });
        let tables = tables.collect::<Result<_, Error>>()?;
        let left_out = left_outs
            .iter()
            .map(|(what, count)| format!("{} ({count})", kind_name(what)))
            .collect();
        Ok(Self {
            reader,
            definitions,
            tables,
            left_out,
        })
    }

    /// The names of the queries that load its tables.
    pub fn queries(&self) -> impl Iterator<Item = &str> {
        self.tables.iter().filter_map(|table| {
            if let TableSource::Query(query) = &table.source {
                Some(query.name.as_str())
            } else {
                None
            }
        })
    }

    /// With its place.
    pub(super) fn table(&self, name: &str) -> Option<(usize, &OldTable)> {
        let mut tables = self.tables.iter().enumerate();
        tables.find(|(_, table)| same_name(&table.name, name))
    }
}

fn kind_name(what: &LeftOut) -> Cow<'static, str> {
    let name = match what {
        LeftOut::ColumnFormat => "formats of columns",
        LeftOut::MeasureFormat => "formats of measures",
        LeftOut::HiddenColumn => "the mark of hidden columns, which will be visible",
        LeftOut::HiddenTable => "the mark of hidden tables, which will be visible",
        LeftOut::SortColumn => "the order of columns sorted by another column",
        LeftOut::DefaultSummary => "default summaries of columns",
        LeftOut::Description => "descriptions",
        LeftOut::DisplayFolder => "display folders",
        LeftOut::Perspective => "perspectives",
        LeftOut::Role => "roles",
        LeftOut::BrokenRelationship => "relationships that lead nowhere",
        LeftOut::Statement(text) if text.contains("KPI") => "key performance indicators",
        LeftOut::Statement(text) | LeftOut::Element(text) => {
            return Cow::Owned(format!("settings that Sheetwrite doesn't know ({text})"))
        }
    };
    Cow::Borrowed(name)
}
