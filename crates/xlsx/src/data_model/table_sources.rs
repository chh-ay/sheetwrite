//! What loads each table of a model.

use rustc_hash::FxHashMap;

use super::definitions::table_objects::takes_whole_query;
use super::definitions::{leave_out, LeftOut, LeftOuts};
use super::new_model::TableQuery;
use super::source_cipher::sealed_query;
use super::{file_names, ModelReader};
use crate::error::Result;
use crate::xml::reader::{Token, XmlReader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableSource {
    /// A table or a range of the workbook.
    Sheet,
    Query(TableQuery),
    /// Something else, such as a database, or a connection that can't be read.
    Other,
}

impl TableSource {
    #[must_use]
    pub const fn query(&self) -> Option<&TableQuery> {
        match self {
            Self::Query(query) => Some(query),
            Self::Sheet | Self::Other => None,
        }
    }
}

impl<B: AsRef<[u8]>> ModelReader<B> {
    /// Takes [`ReadDefinitions::table_ids`](super::definitions::ReadDefinitions::table_ids).
    pub fn table_sources(
        &self,
        table_ids: &[String],
        left_out: &mut LeftOuts,
    ) -> Result<Vec<TableSource>> {
        let mut key_file = Vec::new();
        let mut sources = Vec::new();
        let mut source_of_table = FxHashMap::default();
        for (index, path) in self.backup.paths().enumerate() {
            if path.ends_with(file_names::KEY) {
                key_file = self.file(index)?;
            } else if path.ends_with(file_names::DATA_SOURCE) {
                let words = ["ID", "Name", "ConnectionString"];
                sources.push(first_texts(&self.file(index)?, words)?);
            } else if path.ends_with(file_names::PARTITION) {
                let words = ["MeasureGroupID", "DataSourceID", "QueryDefinition"];
                let [table, source, statement] = first_texts(&self.file(index)?, words)?;
                source_of_table.insert(table, (source, statement));
            }
        }

        let source_of = |table: &String| {
            let found = source_of_table.get(table);
            let Some((id, statement)) = found.filter(|(id, _)| !id.is_empty()) else {
                return TableSource::Sheet;
            };
            let source = sources.iter().find(|[source, ..]| source == id);
            let query = source.and_then(|[_, connection, sealed]| {
                Some(TableQuery {
                    name: sealed_query(sealed, &key_file)?,
                    connection: connection.clone(),
                    data_source: id.clone(),
                })
            });
            if query
                .as_ref()
                .is_some_and(|read| !takes_whole_query(statement, read))
            {
                leave_out(left_out, LeftOut::QuerySelection);
            }
            query.map_or(TableSource::Other, TableSource::Query)
        };
        Ok(table_ids.iter().map(source_of).collect())
    }
}

/// The text of the first element with each of these names. It's empty for one that isn't there.
fn first_texts<const N: usize>(xml: &[u8], names: [&str; N]) -> Result<[String; N]> {
    let mut found = [const { None }; N];
    let mut reader = XmlReader::new(xml, "xl/model/item.data");
    let mut wanted = None;
    loop {
        match reader.next_token()? {
            Token::Start(tag) => {
                let place = names
                    .iter()
                    .position(|name| name.as_bytes() == tag.local_name());
                wanted = place.filter(|index| found[*index].is_none());
                if let Some(place) = wanted {
                    found[place] = Some(String::new());
                }
            }
            Token::Text(piece) => {
                if let Some(text) = wanted.and_then(|place| found[place].as_mut()) {
                    text.push_str(&piece.decode());
                }
            }
            Token::End => wanted = None,
            Token::Finish => return Ok(found.map(Option::unwrap_or_default)),
        }
    }
}
