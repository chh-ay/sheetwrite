//! The rows of tables that only Excel's data model holds, from its part of the file into a store.

use rustc_hash::FxHashMap;
pub use sheetwrite_xlsx::ModelReader;
pub use sheetwrite_xlsx::TableLayout;
use sheetwrite_xlsx::{Error, ModelFault};

use crate::store::stored_tables::{StoredColumn, StoredTable};
use crate::store::CellStore;

/// A table on its way into a store. It is read column by column, so a page can draw in between.
#[derive(Debug)]
pub struct ArrivingTable {
    layout: TableLayout,
    /// The id of each column and its place in the layout.
    columns: Vec<(String, usize)>,
    read: Vec<StoredColumn>,
}

impl ArrivingTable {
    /// `excel_id` is Excel's id of the table. A column's id is Excel's name of it.
    pub fn open<B: AsRef<[u8]>>(
        model: &ModelReader<B>,
        excel_id: &str,
        column_ids: Vec<String>,
    ) -> Result<Self, Error> {
        let layout = model.table(excel_id)?;
        let names = layout.columns().map(|(name, _)| name);
        let places: FxHashMap<&str, usize> = names.zip(0..).collect();
        let columns = column_ids
            .into_iter()
            .map(|id| match places.get(id.as_str()) {
                Some(place) => Ok((id, *place)),
                None => Err(Error::from(ModelFault::MissingFile).about(id)),
            })
            .collect::<Result<_, _>>()?;

        Ok(Self {
            layout,
            columns,
            read: Vec::new(),
        })
    }

    /// Reads one more column. `false` if all are read.
    pub fn read_column<B: AsRef<[u8]>>(
        &mut self,
        model: &mut ModelReader<B>,
    ) -> Result<bool, Error> {
        let Some((id, place)) = self.columns.get(self.read.len()) else {
            return Ok(false);
        };

        self.read.push(StoredColumn {
            id: id.as_str().into(),
            rows: model.column(&self.layout, *place)?,
        });
        Ok(true)
    }

    /// Reads what is left and gives the whole table to `store`, in place of the one with this id.
    pub fn finish<B: AsRef<[u8]>>(
        mut self,
        model: &mut ModelReader<B>,
        store: &mut CellStore,
        [id, name]: [&str; 2],
    ) -> Result<(), Error> {
        while self.read_column(model)? {}

        store.add_stored_table(StoredTable {
            id: id.into(),
            name: name.into(),
            rows: self.layout.row_count(),
            columns: self.read,
        });
        Ok(())
    }
}
