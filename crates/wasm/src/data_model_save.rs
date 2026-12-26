//! Excel's own data model on its way into an `.xlsx` file.

use std::cell::RefCell;
use std::rc::Rc;

use sheetwrite_document::{refusal_answer, write_string, ObjectWriter};
use sheetwrite_engine::files::xlsx::save::{
    plan_model, BuiltModel, ModelRows, OldModel, PivotMeasure, PlannedModel, Summary, TableQuery,
    WantedTable,
};
use sheetwrite_engine::files::xlsx::ColumnName;
use wasm_bindgen::prelude::*;

use crate::cell_store::{CellStore, Reader};
use crate::data_model::{open_model, type_name, ExcelModelTables};
use crate::xlsx_export::XlsxExport;

/// The rows of a workbook's model as they were when this was made. The store may change, and is
/// read only when somebody needs the rows or changes them.
///
/// @enginePublic Core saves Excel's data model with this.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ExcelModelRows(Rc<RefCell<Rows>>);

#[derive(Debug)]
enum Rows {
    OnSheets(Vec<WantedTable>),
    /// `None` if the code for calculated columns wasn't loaded.
    Taken(Option<ModelRows>),
}

impl Rows {
    fn take_from(&mut self, store: &sheetwrite_engine::CellStore) {
        if let Self::OnSheets(tables) = self {
            *self = Self::Taken(ModelRows::of(store, tables));
        }
    }
}

impl Reader for Rows {
    fn before_change(&mut self, store: &sheetwrite_engine::CellStore) {
        self.take_from(store);
    }
}

#[wasm_bindgen]
impl ExcelModelRows {
    /// `date_columns` has two texts for each column whose own format shows dates: the ids of its
    /// table and of the column.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(store: &mut CellStore, table_ids: Vec<String>, date_columns: Vec<String>) -> Self {
        let (pairs, _) = date_columns.as_chunks::<2>();
        let tables = table_ids.into_iter().map(|id| WantedTable {
            date_columns: pairs
                .iter()
                .filter(|[table, _]| *table == id)
                .map(|[_, column]| column.clone())
                .collect(),
            id,
        });
        let rows = Rc::new(RefCell::new(Rows::OnSheets(tables.collect())));
        store.0.add_reader(&rows);
        Self(rows)
    }
}

/// A new `xl/model/item.data`.
///
/// @enginePublic Core saves Excel's data model with this.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct NewExcelModel {
    old: Option<OldModel>,
    planned: Option<PlannedModel>,
    built: Option<BuiltModel>,
}

#[wasm_bindgen]
impl NewExcelModel {
    /// `old` is the model of the file that the workbook came from. `unpacked_bytes_max` is as for
    /// `ExcelModel`.
    #[wasm_bindgen(constructor)]
    pub fn new(old: Option<Vec<u8>>, unpacked_bytes_max: usize) -> Result<Self, JsError> {
        let old = old.map(|part| OldModel::read(open_model(part, unpacked_bytes_max)?));
        Ok(Self {
            old: old.transpose()?,
            ..Self::default()
        })
    }

    /// The queries that load the old model's tables.
    #[wasm_bindgen(js_name = queries)]
    #[must_use]
    pub fn queries(&self) -> Vec<String> {
        let old = self.old.iter();
        old.flat_map(OldModel::queries).map(str::to_owned).collect()
    }

    /// Decides the names and types of the new model, and says them as JSON: `{"refused":[…]}` if
    /// Excel can't hold it, else its `tables`, `relationships` and `measures`, and in `losses` what
    /// only the old model had. `written_queries` are all queries that the file will have. `undefined` while code for it
    /// isn't loaded.
    #[wasm_bindgen(js_name = plan)]
    pub fn plan(
        &mut self,
        rows: &ExcelModelRows,
        store: &CellStore,
        tables: &ExcelModelTables,
        changes: &str,
        written_queries: Vec<String>,
    ) -> Result<Option<String>, JsError> {
        let mut rows = rows.0.borrow_mut();
        rows.take_from(&store.0);
        let Rows::Taken(rows) = &mut *rows else {
            return Ok(None);
        };
        let Some(rows) = rows.take() else {
            return Ok(None);
        };

        let planned = plan_model(
            tables.0.clone(),
            changes,
            rows,
            self.old.take(),
            &written_queries,
        );
        let Some(planned) = planned else {
            return Ok(None);
        };
        let answer = match planned.map_err(|error| JsError::new(&refusal_answer(&error)))? {
            Ok(model) => {
                let answer = described(&model);
                self.planned = Some(model);
                answer
            }
            Err(problems) => {
                let reasons = problems.iter().map(|problem| text(&problem.message));
                let mut answer = String::new();
                let mut object = ObjectWriter::open(&mut answer);
                object.json("refused", &list(reasons));
                object.close();
                answer
            }
        };
        Ok(Some(answer))
    }

    /// Packs all rows. `pivot_measures` has four texts for each column that a pivot summarizes: the
    /// measure's name, Excel's names of the table and the column, and `Sum`, `Count`, `Average`,
    /// `Min` or `Max`. `queries` has four texts for each table that another query loads than in the
    /// old model: Excel's name of the table, the query, its connection and its data source. After
    /// `plan`, and only if that refused nothing.
    #[wasm_bindgen(js_name = build)]
    pub fn build(
        &mut self,
        pivot_measures: Vec<String>,
        queries: Vec<String>,
    ) -> Result<(), JsError> {
        let (measures, _) = pivot_measures.as_chunks::<4>();
        let measures = measures.iter().map(|[name, table, column, summary]| {
            let summary = match summary.as_str() {
                "Sum" => Summary::Sum,
                "Count" => Summary::Count,
                "Average" => Summary::Average,
                "Min" => Summary::Min,
                "Max" => Summary::Max,
                _ => return Err(JsError::new("unknown summary of a pivot")),
            };
            Ok(PivotMeasure {
                name: name.clone(),
                column: ColumnName {
                    table: table.clone(),
                    column: column.clone(),
                },
                summary,
            })
        });
        let measures = measures.collect::<Result<Vec<_>, _>>()?;
        let planned = self.planned.take();
        let mut planned = planned.ok_or_else(|| JsError::new("the data model has no plan"))?;
        let (queries, _) = queries.as_chunks::<4>();
        for [table, name, connection, data_source] in queries {
            let query = TableQuery {
                name: name.clone(),
                connection: connection.clone(),
                data_source: data_source.clone(),
            };
            planned.set_query(table, query);
        }
        self.built = Some(planned.build(&measures)?);
        Ok(())
    }

    /// Adds the part `name` to `file`. After `build`.
    #[wasm_bindgen(js_name = writeInto)]
    pub fn write_into(
        &self,
        file: &mut XlsxExport,
        name: &str,
        content_type: &str,
    ) -> Result<(), JsValue> {
        let built = self.built.as_ref();
        let built = built.ok_or_else(|| JsError::new("the data model isn't built"))?;
        file.add_data_model(name, content_type, built)
    }
}

fn text(text: &str) -> String {
    let mut out = String::new();
    write_string(&mut out, text);
    out
}

fn list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

fn object(fill: impl FnOnce(&mut ObjectWriter<'_>)) -> String {
    let mut out = String::new();
    let mut writer = ObjectWriter::open(&mut out);
    fill(&mut writer);
    writer.close();
    out
}

fn described(model: &PlannedModel) -> String {
    let tables = model.tables.iter().map(|table| {
        object(|out| {
            if let Some(id) = &table.id {
                out.string("id", id);
            }
            out.string("name", &table.name);
            if let Some(query) = &table.query {
                let query = object(|out| {
                    out.string("name", &query.name);
                    out.string("connection", &query.connection);
                    out.string("dataSource", &query.data_source);
                });
                out.json("query", &query);
            }
            let columns = table.columns.iter().map(|column| {
                object(|out| {
                    if let Some(id) = &column.id {
                        out.string("id", id);
                    }
                    out.string("name", &column.name);
                    out.string("type", type_name(column.column_type));
                })
            });
            out.json("columns", &list(columns));
        })
    });
    let relationships = model.definitions.relationships.iter().map(|relationship| {
        object(|out| {
            out.string("fromTable", &relationship.foreign_key.table);
            out.string("fromColumn", &relationship.foreign_key.column);
            out.string("toTable", &relationship.primary_key.table);
            out.string("toColumn", &relationship.primary_key.column);
            let is_active = if relationship.is_inactive {
                "false"
            } else {
                "true"
            };
            out.json("active", is_active);
        })
    });
    let measures = model.definitions.measures.iter().map(|measure| {
        object(|out| {
            out.string("table", &measure.table);
            out.string("name", &measure.name);
        })
    });
    object(|out| {
        out.json("tables", &list(tables));
        out.json("relationships", &list(relationships));
        out.json("measures", &list(measures));
        out.json("losses", &list(model.losses.iter().map(|loss| text(loss))));
    })
}
