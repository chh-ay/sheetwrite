//! When a pivot is out of date: what it was built from is compared with what is there now, so
//! nobody has to report a change. Changed cells are the exception, because a pivot updates
//! single rows; see [`super::changed_rows`].

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use sheetwrite_document::{ModelColumn, ObjectType};

use super::source::{PivotSourceArea, SourceRect};
use super::{Pivot, SourceRef};
use crate::eval::date::host_clock_year;
use crate::store::CellStore;
use crate::tables::TableColumn;
use crate::types::FormulaError;

/// Everything besides cells that a build reads. Who reads something new names it here.
#[derive(Debug)]
pub(super) struct BuiltFrom {
    place: Result<SourcePlace, FormulaError>,
    /// All pivots of one calculation share it.
    model: Option<Rc<ModelInputs>>,
}

#[derive(Debug, PartialEq)]
struct SourcePlace {
    rect: SourceRect,
    /// Of a table.
    columns: Option<Box<[TableColumn]>>,
}

impl SourcePlace {
    fn area(&self) -> PivotSourceArea<'_> {
        PivotSourceArea {
            rect: self.rect,
            names: self.columns.as_deref(),
        }
    }
}

/// The lists of objects that make a data model.
const MODEL_TYPES: [ObjectType; 5] = [
    ObjectType::Table,
    ObjectType::Relationship,
    ObjectType::Measure,
    ObjectType::CalculatedColumn,
    ObjectType::DateTable,
];

#[derive(Debug)]
struct ModelInputs {
    revision: u64,
    stored_table_arrivals: u64,
    /// The formats of cells say which keys are dates. Reading them takes long, so it's only done
    /// when `keys_changed_at` is another one.
    date_columns: OnceCell<Vec<ModelColumn>>,
    keys_changed_at: Cell<u64>,
    /// DAX reads a text such as `15 Jan` as a day of this year. The clock belongs to nobody, so
    /// the compiler can't find another reader of it: who reads the time in a new place names it
    /// here.
    year: Option<i64>,
}

impl CellStore {
    fn model_inputs(&self) -> Rc<ModelInputs> {
        Rc::new(ModelInputs {
            revision: self.document().objects().revision_of_types(&MODEL_TYPES),
            stored_table_arrivals: self.stored_table_arrivals(),
            date_columns: OnceCell::new(),
            keys_changed_at: Cell::new(self.model_rows().keys_changed_at()),
            year: host_clock_year(),
        })
    }

    fn date_columns<'m>(&self, model: &'m ModelInputs) -> &'m [ModelColumn] {
        model
            .date_columns
            .get_or_init(|| self.model_rows().date_columns())
    }

    fn is_same_model(&self, built: &ModelInputs, now: &ModelInputs) -> bool {
        let is_same_so_far = built.revision == now.revision
            && built.stored_table_arrivals == now.stored_table_arrivals
            && built.year == now.year;
        if !is_same_so_far || built.keys_changed_at == now.keys_changed_at {
            return is_same_so_far;
        }

        let has_same_dates = self.date_columns(built) == self.date_columns(now);
        if has_same_dates {
            built.keys_changed_at.set(now.keys_changed_at.get());
        }
        has_same_dates
    }

    fn is_current(&self, pivot: &Pivot, model: &OnceCell<Rc<ModelInputs>>) -> bool {
        let Some(built_from) = &pivot.built_from else {
            return false;
        };

        let place = built_from.place.as_ref();
        let has_same_place = place.map(SourcePlace::area).map_err(|error| *error)
            == self.resolve_pivot_source(&pivot.saved.source);

        !pivot.awaited.has_a_loaded_one()
            && has_same_place
            && built_from.model.as_ref().is_none_or(|built| {
                self.is_same_model(built, model.get_or_init(|| self.model_inputs()))
            })
    }

    /// The only place that says which pivots have to be built again, besides those whose cells
    /// changed.
    pub(super) fn find_pivots_out_of_date(&mut self) {
        let Some(mut registry) = self.pivots.take() else {
            return;
        };

        let model = OnceCell::new();
        for pivot in registry.pivots_mut() {
            if !pivot.pending.rebuild && self.is_current(pivot, &model) {
                continue;
            }

            let area = self.resolve_pivot_source(&pivot.saved.source);
            let reads_model = matches!(pivot.saved.source, SourceRef::Model { .. });
            let read_model = || {
                let now = model.get_or_init(|| self.model_inputs());
                self.date_columns(now);
                Rc::clone(now)
            };
            pivot.pending.rebuild = true;
            pivot.built_from = Some(Rc::new(BuiltFrom {
                place: area.map(|found| SourcePlace {
                    rect: found.rect,
                    columns: found.names.map(Box::from),
                }),
                model: reads_model.then(read_model),
            }));
        }
        self.pivots = Some(registry);
    }
}
