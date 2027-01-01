use std::borrow::Cow;

use sheetwrite_document::{PackedColumn, PackedValues};
use sheetwrite_xlsx::{
    BuiltModel, Definitions, Error, LeftOut, MeasureChange, ModelReader, ReadDefinitions,
    TableLayout, TableSource,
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
    pub(super) is_damaged: bool,
}

impl OldModel {
    pub fn read(reader: ModelReader<Vec<u8>>) -> Result<Self, Error> {
        let ReadDefinitions {
            definitions,
            table_ids,
            mut left_outs,
        } = reader.definitions()?;
        let sources = reader.table_sources(&table_ids, &mut left_outs)?;
        let known = definitions.tables.iter().zip(&table_ids).zip(sources);
        let read = known.map(|((table, id), source)| {
            Ok(OldTable {
                name: table.name.clone(),
                source,
                layout: reader.table(id)?,
                is_damaged: false,
            })
        });
        let tables = read.collect::<Result<_, Error>>()?;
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

    /// The same model after a change of its measures.
    #[must_use]
    pub fn with(self, change: MeasureChange) -> BuiltModel {
        self.reader.with(change)
    }

    /// The names of the queries that load its tables.
    pub fn queries(&self) -> impl Iterator<Item = &str> {
        let queries = self.tables.iter().filter_map(|table| table.source.query());
        queries.map(|query| query.name.as_str())
    }

    /// Reads the rows of the tables that `is_needed` names, to find out which are damaged.
    pub(super) fn check_rows(&mut self, is_needed: impl Fn(&OldTable) -> bool) {
        let Self { reader, tables, .. } = self;
        for table in tables.iter_mut().filter(|table| is_needed(table)) {
            let mut columns = 0..table.layout.columns().count();
            table.is_damaged = columns.any(|index| {
                reader.forget_used_bytes();
                reader.column(&table.layout, index).is_err()
            });
        }
    }

    /// Whether the column has whole numbers that lose digits as decimal numbers.
    pub(super) fn has_long_numbers(&mut self, table: usize, column: usize) -> bool {
        self.reader.forget_used_bytes();
        let read = self.reader.column(&self.tables[table].layout, column);
        read.is_ok_and(|rows| match rows.values() {
            PackedValues::Longs { numbers, .. } => {
                numbers.iter().any(|number| loses_digits(*number))
            }
            PackedValues::Scaled { base, .. } => {
                let used = rows
                    .ids()
                    .iter()
                    .filter(|id| **id >= PackedColumn::FIRST_ID);
                used.into_iter()
                    .any(|id| loses_digits(i64::from(*id) + base))
            }
            PackedValues::Texts(_) | PackedValues::Numbers(_) => false,
        })
    }

    /// With its place.
    pub(super) fn table(&self, name: &str) -> Option<(usize, &OldTable)> {
        let mut tables = self.tables.iter().enumerate();
        tables.find(|(_, table)| same_name(&table.name, name))
    }
}

/// A decimal number keeps 53 binary digits, and any zeros behind them.
pub(super) const fn loses_digits(number: i64) -> bool {
    let size = number.unsigned_abs();
    size != 0 && (size >> size.trailing_zeros()) >> f64::MANTISSA_DIGITS != 0
}

fn kind_name(what: &LeftOut) -> Cow<'static, str> {
    let name = match what {
        LeftOut::ColumnFormat => "formats of columns",
        LeftOut::MeasureFormat => "formats of measures",
        LeftOut::HiddenColumn => "the mark of hidden columns, which will be visible",
        LeftOut::HiddenTable => "the mark of hidden tables, which will be visible",
        LeftOut::HiddenMeasure => "the mark of hidden measures, which will be visible",
        LeftOut::HiddenHierarchy => "the mark of hidden hierarchies, which will be visible",
        LeftOut::DataCategory => "data categories of columns",
        LeftOut::QuerySelection => {
            "the choice of rows and columns of a query, which will load all of them"
        }
        LeftOut::LevelName => {
            "names of levels in hierarchies, which get the names of their columns"
        }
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
