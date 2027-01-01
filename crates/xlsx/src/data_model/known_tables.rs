//! Which tables a model has, and what loads each of them.

use rustc_hash::FxHashMap;

use super::new_model::TableQuery;
use super::source_cipher::sealed_query;
use super::{file_names, ModelReader};
use crate::error::Result;
use crate::xml::reader::{Token, XmlReader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownTable {
    /// Excel's id of it, which stays when somebody renames the table.
    pub id: String,
    pub name: String,
    pub source: TableSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableSource {
    /// A table or a range of the workbook.
    Sheet,
    Query(TableQuery),
    /// Something else, such as a database, or a connection that can't be read.
    Other,
}

impl<B: AsRef<[u8]>> ModelReader<B> {
    pub fn known_tables(&self) -> Result<Vec<KnownTable>> {
        let mut key_file = Vec::new();
        let mut sources = Vec::new();
        let mut source_of_table = FxHashMap::default();
        let mut tables = Vec::new();
        for (index, path) in self.backup.paths().enumerate() {
            if path.ends_with(file_names::KEY) {
                key_file = self.file(index)?;
            } else if path.ends_with(file_names::DATA_SOURCE) {
                let words = ["ID", "Name", "ConnectionString"];
                sources.push(first_texts(&self.file(index)?, words)?);
            } else if path.ends_with(file_names::PARTITION) {
                let words = ["MeasureGroupID", "DataSourceID"];
                let [table, source] = first_texts(&self.file(index)?, words)?;
                source_of_table.insert(table, source);
            } else if path.ends_with(file_names::TABLE) {
                tables.push(first_texts(&self.file(index)?, ["ID", "Name"])?);
            }
        }

        let source_of = |table: &str| {
            let Some(id) = source_of_table.get(table).filter(|id| !id.is_empty()) else {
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
            query.map_or(TableSource::Other, TableSource::Query)
        };
        let known = tables.into_iter().map(|[id, name]| {
            let source = source_of(&id);
            KnownTable { id, name, source }
        });
        Ok(known.collect())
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
