//! Excel's own data model on its way into an `.xlsx` file.

use std::cell::RefCell;
use std::rc::Rc;

use sheetwrite_document::{refusal_answer, write_string, ObjectWriter};
use sheetwrite_engine::files::xlsx::save::{
    change_measures, plan_model, BuiltModel, ModelRows, OldModel, PivotMeasure, PlannedModel,
    PlannedTable, Summary, TableQuery, WantedTable,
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
        Ok(Self {
            old: old
                .map(|part| OldModel::read(open_model(part, unpacked_bytes_max)?))
                .transpose()?,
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

    /// Changes the measures of the old model, if nothing else of it was changed since the file was
    /// opened. Everything else in it stays as Excel wrote it. Gives the measures that lose their
    /// key performance indicator, or `undefined` if `plan` has to make the model. Takes what `plan`
    /// and `build` take.
    #[wasm_bindgen(js_name = changeMeasures)]
    pub fn change_measures(
        &mut self,
        rows: &ExcelModelRows,
        store: &CellStore,
        tables: &ExcelModelTables,
        changes: &str,
        written_queries: Vec<String>,
        pivot_measures: Vec<String>,
    ) -> Result<Option<Vec<String>>, JsError> {
        let measures = read_pivot_measures(&pivot_measures)?;
        let mut state = rows.0.borrow_mut();
        state.take_from(&store.0);
        let (Rows::Taken(Some(model_rows)), Some(old)) = (&*state, &self.old) else {
            return Ok(None);
        };
        let tables = tables.0.clone();
        let changed =
            change_measures(old, tables, changes, model_rows, &written_queries, &measures);
        let Some(change) = changed else {
            return Ok(None);
        };

        let lost_kpis = change.lost_kpis.clone();
        self.built = self.old.take().map(|model| model.with(change));
        Ok(Some(lost_kpis))
    }

    /// Decides the names and types of the new model, and says them as JSON: `{"refused":[…]}` if
    /// Excel can't hold it, else its `tables`, `relationships` and `measures`, and in `losses` what
    /// only the old model had. `written_queries` are all queries that the file will have.
    /// `undefined` while code for it isn't loaded.
    #[wasm_bindgen(js_name = plan)]
    pub fn plan(
        &mut self,
        rows: &ExcelModelRows,
        store: &CellStore,
        tables: &ExcelModelTables,
        changes: &str,
        written_queries: Vec<String>,
    ) -> Result<Option<String>, JsError> {
        let mut state = rows.0.borrow_mut();
        state.take_from(&store.0);
        let Rows::Taken(taken) = &mut *state else {
            return Ok(None);
        };
        let Some(model_rows) = taken.take() else {
            return Ok(None);
        };

        let Some(plan) = plan_model(
            tables.0.clone(),
            changes,
            model_rows,
            self.old.take(),
            &written_queries,
        ) else {
            return Ok(None);
        };
        let answer = match plan.map_err(|error| JsError::new(&refusal_answer(&error)))? {
            Ok(model) => {
                let answer = described(&model);
                self.planned = Some(model);
                answer
            }
            Err(problems) => {
                let reasons = problems.iter().map(|problem| text(&problem.message));
                object(|out| out.json("refused", &list(reasons)))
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
        let measures = read_pivot_measures(&pivot_measures)?;
        let mut planned = self
            .planned
            .take()
            .ok_or_else(|| JsError::new("the data model has no plan"))?;
        for [table, name, connection, data_source] in queries.as_chunks().0 {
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
        let Some(built) = &self.built else {
            return Err(JsError::new("the data model isn't built").into());
        };
        file.add_data_model(name, content_type, built)
    }
}

fn read_pivot_measures(texts: &[String]) -> Result<Vec<PivotMeasure>, JsError> {
    texts.as_chunks().0.iter().map(pivot_measure).collect()
}

fn pivot_measure([name, table, column, summary]: &[String; 4]) -> Result<PivotMeasure, JsError> {
    Ok(PivotMeasure {
        name: name.clone(),
        column: ColumnName {
            table: table.clone(),
            column: column.clone(),
        },
        summary: match summary.as_str() {
            "Sum" => Summary::Sum,
            "Count" => Summary::Count,
            "Average" => Summary::Average,
            "Min" => Summary::Min,
            "Max" => Summary::Max,
            _ => return Err(JsError::new("unknown summary of a pivot")),
        },
    })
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
    let tables = model.tables.iter().map(described_table);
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
        let losses = model.losses.as_slice().iter();
        out.json("losses", &list(losses.map(|loss| text(&loss.message))));
    })
}

fn described_table(table: &PlannedTable) -> String {
    let columns = table.columns.iter().map(|column| {
        object(|out| {
            if let Some(id) = &column.id {
                out.string("id", id);
            }
            out.string("name", &column.name);
            out.string("type", type_name(column.column_type));
        })
    });
    object(|out| {
        if let Some(id) = &table.id {
            out.string("id", id);
        }
        out.string("name", &table.name);
        if let Some(query) = &table.query {
            out.json("query", &described_query(query));
        }
        out.json("columns", &list(columns));
    })
}

fn described_query(query: &TableQuery) -> String {
    object(|out| {
        out.string("name", &query.name);
        out.string("connection", &query.connection);
        out.string("dataSource", &query.data_source);
    })
}
