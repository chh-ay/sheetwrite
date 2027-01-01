use std::borrow::Cow;

use sheetwrite_xlsx::{
    Definitions, Error, KnownTable, LeftOut, ModelReader, TableLayout, TableSource,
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
    pub(super) known: KnownTable,
    pub(super) layout: TableLayout,
}

impl OldModel {
    pub fn read(reader: ModelReader<Vec<u8>>) -> Result<Self, Error> {
        let (definitions, left_outs) = reader.definitions()?;
        let known = reader.known_tables()?.into_iter().map(|known| {
            let layout = reader.table(&known.id)?;
            Ok(OldTable { known, layout })
        });
        let tables = known.collect::<Result<_, Error>>()?;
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
            if let TableSource::Query(query) = &table.known.source {
                Some(query.name.as_str())
            } else {
                None
            }
        })
    }

    pub(super) fn table(&self, name: &str) -> Option<usize> {
        let mut tables = self.tables.iter();
        tables.position(|table| same_name(&table.known.name, name))
    }
}

fn kind_name(what: &LeftOut) -> Cow<'static, str> {
    let name = match what {
        LeftOut::ColumnFormat => "Formats of columns",
        LeftOut::MeasureFormat => "Formats of measures",
        LeftOut::HiddenColumn => "Hidden columns, which will be visible",
        LeftOut::HiddenTable => "Hidden tables, which will be visible",
        LeftOut::SortColumn => "Columns sorted by another column",
        LeftOut::DefaultSummary => "Default summaries of columns",
        LeftOut::Description => "Descriptions",
        LeftOut::DisplayFolder => "Display folders",
        LeftOut::Perspective => "Perspectives",
        LeftOut::Role => "Roles",
        LeftOut::BrokenRelationship => "Relationships that lead nowhere",
        LeftOut::Statement(text) if text.contains("KPI") => "Key performance indicators",
        LeftOut::Statement(text) | LeftOut::Element(text) => {
            return Cow::Owned(format!("Settings that Sheetwrite doesn't know ({text})"))
        }
    };
    Cow::Borrowed(name)
}
