//! Excel's own data model: its part of a file, and the tables whose rows only it holds.

use js_sys::{Float64Array, Int32Array};
use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_document::{
    document_as_changes, refusal_answer, ColumnId, ObjectId, PackedColumn, PackedValues,
    StoredColumnType,
};
use sheetwrite_engine::files::xlsx::{
    model_from_excel, Error, Limits, ModelFault, ModelReader, ModelTable, TableColumn, TableLayout,
};
use sheetwrite_engine::{StoredColumn, StoredTable};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// The part `xl/model/item.data` of an `.xlsx` file.
///
/// @enginePublic Core reads the tables that only Excel's data model holds with this.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ExcelModel(ModelReader<Vec<u8>>);

/// The columns of a table and how many rows they have.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ExcelModelTable(TableLayout);

/// The rows of a column, for a writer that isn't in the engine.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ExcelModelColumn(PackedColumn);

/// The tables of the workbook that a model has, by the names that Excel gives them.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct ExcelModelTables(pub(crate) Vec<ModelTable>);

#[wasm_bindgen]
impl ExcelModelTables {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Without the calculated columns. False if an id can't be one.
    #[wasm_bindgen(js_name = add)]
    pub fn add(
        &mut self,
        id: &str,
        name: String,
        excel_name: String,
        column_ids: Vec<String>,
        column_names: Vec<String>,
    ) -> bool {
        let read_columns = column_ids
            .iter()
            .zip(column_names)
            .map(|(column_id, column_name)| {
                Some(TableColumn {
                    id: ColumnId::new(column_id)?,
                    name: column_name,
                })
            })
            .collect();
        let (Some(table_id), Some(columns)) = (ObjectId::new(id), read_columns) else {
            return false;
        };
        self.0.push(ModelTable {
            id: table_id,
            name,
            excel_name,
            columns,
        });
        true
    }
}

/// A table on its way into a store. It is read column by column, so a page can draw in between.
#[wasm_bindgen]
#[derive(Debug)]
pub struct StoredTableImport {
    layout: TableLayout,
    /// The id of each wanted column and its place in the layout.
    wanted: Vec<(String, usize)>,
    table: StoredTable,
}

pub(crate) const fn type_name(column_type: StoredColumnType) -> &'static str {
    match column_type {
        StoredColumnType::Text => "text",
        StoredColumnType::WholeNumber => "whole",
        StoredColumnType::Decimal => "decimal",
        StoredColumnType::Currency => "currency",
        StoredColumnType::Date => "date",
        StoredColumnType::Logical => "boolean",
    }
}

/// `unpacked_bytes_max` is the most that a file of the part, and all rows that are read, may take.
pub(crate) fn open_model(
    part: Vec<u8>,
    unpacked_bytes_max: usize,
) -> Result<ModelReader<Vec<u8>>, Error> {
    let bytes_max = u64::from(u32_from_usize(unpacked_bytes_max));
    let limits = Limits {
        inflated_bytes_max: bytes_max,
        part_bytes_max: bytes_max,
    };
    ModelReader::open(part, &limits)
}

#[wasm_bindgen]
impl ExcelModel {
    /// Fails for a part whose list of files can't be read. `unpacked_bytes_max` is the most that
    /// a file of it, and all rows that are read, may take.
    #[wasm_bindgen(constructor)]
    pub fn new(part: Vec<u8>, unpacked_bytes_max: usize) -> Result<Self, JsError> {
        Ok(Self(open_model(part, unpacked_bytes_max)?))
    }

    /// First the relationships, measures, calculated columns, date tables and hierarchies, as the
    /// changes that `changeObjects` takes. Then a sentence for each one that can't be used. `saved` has the objects that Sheetwrite wrote beside the model, as changes too.
    /// `undefined` while the families `dax` and `objects` aren't loaded.
    #[wasm_bindgen(js_name = objects)]
    pub fn objects(
        &self,
        tables: &ExcelModelTables,
        saved: &str,
    ) -> Result<Option<Vec<String>>, JsError> {
        let definitions = self.0.definitions()?.definitions;
        let Some(read) = model_from_excel(&definitions, &tables.0, saved) else {
            return Ok(None);
        };
        let (document, problems) = read.map_err(|error| JsError::new(&refusal_answer(&error)))?;
        let messages = problems.into_iter().map(|problem| problem.message);
        let changes = std::iter::once(document_as_changes(&document));
        Ok(Some(changes.chain(messages).collect()))
    }

    /// The path of each file in the part, with `\\` between the folders.
    #[wasm_bindgen(js_name = paths)]
    #[must_use]
    pub fn paths(&self) -> Vec<String> {
        self.0.paths().map(str::to_owned).collect()
    }

    /// The file at `index` of `paths`.
    #[wasm_bindgen(js_name = file)]
    pub fn file(&self, index: usize) -> Result<Vec<u8>, JsError> {
        Ok(self.0.file(index)?)
    }

    /// Whether Sheetwrite wrote the model and Excel hasn't loaded it since.
    #[wasm_bindgen(js_name = isFromSheetwrite)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn is_from_sheetwrite(&self) -> bool {
        self.0.is_from_sheetwrite()
    }

    /// Fails if a row of `table` can't be read.
    #[wasm_bindgen(js_name = checkRows)]
    pub fn check_rows(&mut self, table: &ExcelModelTable) -> Result<(), JsError> {
        Ok(self.0.check_rows(&table.0)?)
    }

    /// The table with Excel's id `excel_id`.
    #[wasm_bindgen(js_name = table)]
    pub fn table(&self, excel_id: &str) -> Result<ExcelModelTable, JsError> {
        Ok(ExcelModelTable(self.0.table(excel_id)?))
    }

    /// The column at `index` of `table`.
    #[wasm_bindgen(js_name = column)]
    pub fn column(
        &mut self,
        table: &ExcelModelTable,
        index: usize,
    ) -> Result<ExcelModelColumn, JsError> {
        Ok(ExcelModelColumn(self.0.column(&table.0, index)?))
    }

    /// Begins to read a table for a store, where it is `id` and `name`: the columns named
    /// `column_ids`, which are Excel's names of them.
    #[wasm_bindgen(js_name = readTable)]
    pub fn read_table(
        &self,
        excel_id: &str,
        id: String,
        name: String,
        column_ids: Vec<String>,
    ) -> Result<StoredTableImport, JsError> {
        let layout = self.0.table(excel_id)?;
        let mut wanted = Vec::with_capacity(column_ids.len());
        for column_id in column_ids {
            let Some(place) = layout.columns().position(|(name, _)| name == column_id) else {
                return Err(Error::from(ModelFault::MissingFile).about(column_id).into());
            };
            wanted.push((column_id, place));
        }

        let table = StoredTable {
            id: id.into(),
            name: name.into(),
            rows: layout.row_count(),
            columns: Vec::with_capacity(wanted.len()),
        };
        Ok(StoredTableImport {
            layout,
            wanted,
            table,
        })
    }
}

#[wasm_bindgen]
impl ExcelModelTable {
    #[wasm_bindgen(js_name = rowCount)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn row_count(&self) -> u32 {
        self.0.row_count()
    }

    #[wasm_bindgen(js_name = columnNames)]
    #[must_use]
    pub fn column_names(&self) -> Vec<String> {
        let columns = self.0.columns();
        columns.map(|(name, _)| name.to_owned()).collect()
    }

    /// `text`, `whole`, `decimal`, `currency`, `date` or `boolean` for each column.
    #[wasm_bindgen(js_name = columnTypes)]
    #[must_use]
    pub fn column_types(&self) -> Vec<String> {
        let columns = self.0.columns();
        columns
            .map(|(_, column_type)| type_name(column_type).to_owned())
            .collect()
    }
}

#[wasm_bindgen]
impl ExcelModelColumn {
    /// One number for each row: less than 3 is blank, 3 is the first value.
    #[wasm_bindgen(js_name = ids)]
    #[must_use]
    pub fn ids(&self) -> Int32Array {
        Int32Array::from(self.0.ids())
    }

    #[wasm_bindgen(js_name = texts)]
    #[must_use]
    pub fn texts(&self) -> Option<Vec<String>> {
        match self.0.values() {
            PackedValues::Texts(texts) => Some(texts.iter().map(|text| text.to_string()).collect()),
            PackedValues::Numbers(_) | PackedValues::Scaled { .. } => None,
        }
    }

    #[wasm_bindgen(js_name = numbers)]
    #[must_use]
    pub fn numbers(&self) -> Option<Float64Array> {
        match self.0.values() {
            PackedValues::Numbers(numbers) => Some(Float64Array::from(&**numbers)),
            PackedValues::Texts(_) | PackedValues::Scaled { .. } => None,
        }
    }

    /// Two numbers, if `(id + first) / second` is a row's value.
    #[wasm_bindgen(js_name = scale)]
    #[must_use]
    pub fn scale(&self) -> Option<Vec<f64>> {
        match self.0.values() {
            PackedValues::Scaled { base, magnitude } => Some(vec![*base, *magnitude]),
            PackedValues::Texts(_) | PackedValues::Numbers(_) => None,
        }
    }
}

#[wasm_bindgen]
impl StoredTableImport {
    /// Reads one more column of `model`. `false` if all are read.
    #[wasm_bindgen(js_name = readColumn)]
    pub fn read_column(&mut self, model: &mut ExcelModel) -> Result<bool, JsError> {
        let Some((id, place)) = self.wanted.get(self.table.columns.len()) else {
            return Ok(false);
        };

        self.table.columns.push(StoredColumn {
            id: id.as_str().into(),
            rows: model.0.column(&self.layout, *place)?,
        });
        Ok(true)
    }

    /// Reads what is left and gives the table to `store`, in place of the one with its id.
    #[wasm_bindgen(js_name = fill)]
    pub fn fill(mut self, model: &mut ExcelModel, store: &mut CellStore) -> Result<(), JsError> {
        while self.read_column(model)? {}

        store.0.store_for_old_calls().add_stored_table(self.table);
        Ok(())
    }
}
