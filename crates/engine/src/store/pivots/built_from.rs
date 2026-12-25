//! When a pivot is out of date: what it was built from is compared with what is there now, so
//! nobody has to report a change. Changed cells are the exception, because a pivot updates
//! single rows; see [`super::changed_rows`].

use std::cell::OnceCell;
use std::rc::Rc;

use sheetwrite_document::{ModelColumn, ObjectType};

use super::source::{PivotSourceArea, SourceRect};
use super::{Pivot, PivotRegistry, SourceRef};
use crate::eval::date::host_clock_year;
use crate::store::CellStore;
use crate::tables::TableColumn;
use crate::types::FormulaError;

/// Everything besides cells that a build reads. Who reads something new names it here.
#[derive(Debug, PartialEq)]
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

#[derive(Debug, PartialEq)]
struct ModelInputs {
    revision: u64,
    stored_table_arrivals: u64,
    /// The formats of cells say which keys are dates.
    date_columns: Vec<ModelColumn>,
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
            date_columns: self.model_rows().date_columns(),
            year: host_clock_year(),
        })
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
            && built_from
                .model
                .as_ref()
                .is_none_or(|built| built == model.get_or_init(|| self.model_inputs()))
    }

    /// The only place that says which pivots have to be built again, besides those whose cells
    /// changed.
    pub(super) fn find_pivots_out_of_date(&self, registry: &mut PivotRegistry) {
        let model = OnceCell::new();
        for pivot in registry.pivots_mut() {
            if !pivot.pending.rebuild && self.is_current(pivot, &model) {
                continue;
            }

            let area = self.resolve_pivot_source(&pivot.saved.source);
            let reads_model = matches!(pivot.saved.source, SourceRef::Model { .. });
            pivot.pending.rebuild = true;
            pivot.built_from = Some(Rc::new(BuiltFrom {
                place: area.map(|found| SourcePlace {
                    rect: found.rect,
                    columns: found.names.map(Box::from),
                }),
                model: reads_model.then(|| Rc::clone(model.get_or_init(|| self.model_inputs()))),
            }));
        }
    }
}
