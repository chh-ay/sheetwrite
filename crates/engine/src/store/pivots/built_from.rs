//! When a pivot is out of date: what it was built from is compared with what is there now, so
//! nobody has to report a change. Changed cells are the exception, because a pivot updates
//! single rows; see [`super::changed_rows`].

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use sheetwrite_document::{ModelColumn, ObjectType};

use super::shown::note_pivot;
use super::source::{PivotSourceArea, SourceRect};
use super::{Pivot, PivotCalculation, SourceRef};
use crate::eval::date::host_clock_year;
use crate::pivot::PivotDefinition;
use crate::store::model_rows::KeysSeen;
use crate::store::CellStore;
use crate::tables::TableColumn;
use crate::types::FormulaError;

/// What a pivot reads, and what it shows of that.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PivotPlan {
    pub(super) source: SourceRef,
    pub(super) definition: PivotDefinition,
}

impl PivotPlan {
    /// Of a pivot whose own plan is made before the next calculation.
    pub(super) fn nothing() -> Self {
        Self {
            source: SourceRef::Invalid,
            definition: PivotDefinition::default(),
        }
    }

    /// Whether the cache only has to add or drop the rows that other row filters keep, as after a
    /// click on a slicer.
    fn refilters_to(&self, next: &Self) -> bool {
        self.source == next.source && self.definition.same_but_row_filters(&next.definition)
    }
}

/// Everything besides cells that a build reads. A build gets this and the rows, never the store,
/// so who reads something new names it here.
#[derive(Clone, Debug)]
pub(super) struct BuiltFrom {
    pub(super) plan: Rc<PivotPlan>,
    place: Result<SourcePlace, FormulaError>,
    /// All pivots of one calculation share it.
    model: Option<Rc<ModelInputs>>,
}

impl BuiltFrom {
    pub(super) const fn nothing(plan: Rc<PivotPlan>) -> Self {
        Self {
            plan,
            place: Err(FormulaError::Ref),
            model: None,
        }
    }

    pub(super) fn area(&self) -> Result<PivotSourceArea<'_>, FormulaError> {
        let place = self.place.as_ref();
        place.map(SourcePlace::area).map_err(|error| *error)
    }
}

#[derive(Clone, Debug, PartialEq)]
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

#[derive(Debug)]
pub(super) struct ModelInputs {
    revision: u64,
    stored_table_arrivals: u64,
    /// The formats of cells say which keys are dates. Reading them takes long, so it's only done
    /// when `keys` have changed.
    date_columns: OnceCell<Vec<ModelColumn>>,
    keys: RefCell<KeysSeen>,
    /// DAX reads a text such as `15 Jan` as a day of this year. The clock belongs to nobody, so
    /// the compiler can't find another reader of it: who reads the time in a new place names it
    /// here.
    year: Option<i64>,
}

/// What a calculation has to do again.
pub(super) enum OutOfDate {
    RowFilters,
    Everything,
}

impl PivotCalculation {
    pub(super) fn filter_again(&mut self) {
        self.pending.refilter = true;
        self.built_from = Rc::new(BuiltFrom {
            plan: Rc::clone(&self.plan),
            ..(*self.built_from).clone()
        });
    }
}

impl CellStore {
    fn model_inputs(&self) -> Rc<ModelInputs> {
        let objects = self.document().objects();
        Rc::new(ModelInputs {
            revision: objects.revision_of_types(|object_type| {
                object_type == ObjectType::Table || object_type.is_in_data_model()
            }),
            stored_table_arrivals: self.stored_table_arrivals(),
            date_columns: OnceCell::new(),
            keys: RefCell::new(self.model_rows().keys_seen()),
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
        if !is_same_so_far || built.keys == now.keys {
            return is_same_so_far;
        }

        let has_same_dates = self.date_columns(built) == self.date_columns(now);
        if has_same_dates {
            built.keys.replace(now.keys.borrow().clone());
        }
        has_same_dates
    }

    /// `None` when nothing but cells has changed since.
    pub(super) fn out_of_date(
        &self,
        calculation: &PivotCalculation,
        model: &OnceCell<Rc<ModelInputs>>,
    ) -> Option<OutOfDate> {
        let PivotCalculation {
            plan, built_from, ..
        } = calculation;
        let is_same_plan = Rc::ptr_eq(plan, &built_from.plan) || *plan == built_from.plan;
        let takes_plan =
            is_same_plan || (calculation.cache.is_some() && built_from.plan.refilters_to(plan));
        let can_stay = takes_plan
            && !calculation.pending.rebuild
            && !calculation.awaited.has_a_loaded_one()
            && built_from.area() == self.resolve_pivot_source(&plan.source)
            && built_from.model.as_ref().is_none_or(|built| {
                self.is_same_model(built, model.get_or_init(|| self.model_inputs()))
            });
        match (can_stay, is_same_plan) {
            (true, true) => None,
            (true, false) => Some(OutOfDate::RowFilters),
            (false, _) => Some(OutOfDate::Everything),
        }
    }

    /// `failure` says why there is no newer plan.
    pub(super) fn begin_anew(
        &self,
        calculation: &mut PivotCalculation,
        failure: Option<FormulaError>,
        model: &OnceCell<Rc<ModelInputs>>,
    ) {
        let plan = &calculation.plan;
        let resolved = self.resolve_pivot_source(&plan.source);
        let area = failure.map_or(resolved, Err);
        let reads_model = matches!(plan.source, SourceRef::Model { .. });
        let read_model = || {
            let now = model.get_or_init(|| self.model_inputs());
            self.date_columns(now);
            Rc::clone(now)
        };

        calculation.pending.rebuild = true;
        calculation.built_from = Rc::new(BuiltFrom {
            plan: Rc::clone(plan),
            place: area.map(|found| SourcePlace {
                rect: found.rect,
                columns: found.names.map(Box::from),
            }),
            model: reads_model.then(read_model),
        });
    }

    /// The old plan stays when there is an error, which the pivot shows then.
    fn renew_plan(&self, pivot: &mut Pivot) -> Result<(), FormulaError> {
        let plan = self.plan_of_document(&pivot.saved.id)?;
        if plan != *pivot.calculation.plan {
            pivot.calculation.plan = Rc::new(plan);
        }
        Ok(())
    }

    /// The only place that says which pivots have to be built again, besides those whose cells
    /// changed.
    pub(super) fn find_pivots_out_of_date(&mut self) {
        let Some(mut registry) = self.pivots.take() else {
            return;
        };

        // A table says where the columns are that a pivot names.
        let revision = self.document().objects().revision_of_types(|object_type| {
            matches!(object_type, ObjectType::Pivot | ObjectType::Table)
        });
        let has_old_plans = registry.planned_revision != Some(revision);
        registry.planned_revision = Some(revision);

        let model = OnceCell::new();
        let places = registry.sheets.iter_mut().flat_map(|(&owner, pivots)| {
            let own = pivots.iter_mut();
            own.map(move |pivot| (owner, pivot))
        });
        for (owner, pivot) in places {
            let failure = if has_old_plans && pivot.saved.is_of_document {
                self.renew_plan(pivot).err()
            } else {
                None
            };
            if failure.is_some() {
                registry.planned_revision = None;
            }

            let found = match failure {
                Some(_) => Some(OutOfDate::Everything),
                None => self.out_of_date(&pivot.calculation, &model),
            };
            let Some(out_of_date) = found else {
                continue;
            };

            let was_waiting = pivot.is_waiting();
            note_pivot(registry.before_edit.as_mut(), owner, pivot, was_waiting);
            let calculation = &mut pivot.calculation;
            match out_of_date {
                OutOfDate::RowFilters => calculation.filter_again(),
                OutOfDate::Everything => {
                    self.begin_anew(calculation, failure, &model);
                }
            }
        }
        self.pivots = Some(registry);
    }
}
