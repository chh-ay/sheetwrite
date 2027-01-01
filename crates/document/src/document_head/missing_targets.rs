//! Objects of a saved document that need one that is gone, such as after two people have each
//! deleted something. An edit that makes such an object is refused, but a document opens without
//! it: nobody could repair it otherwise.

use std::collections::BTreeSet;

use sheetwrite_base::Area;

use super::{DocumentHead, StatedObject};
use crate::address::A1Reference;
use crate::ids::ObjectId;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::pivot::{Pivot, PivotSource};
use crate::problem::{Problem, ProblemCode, Problems};
use crate::rules::queries_without_their_joins;
use crate::saved_query::SavedQuery;

impl DocumentHead {
    /// Comes before [`Self::take_changes`], once all objects are there. Returns a problem for
    /// each object that is left out, and for each pivot whose source is gone. The pivot stays as
    /// it is, so that it still names its table when that comes back.
    pub fn leave_out_without_target(&mut self) -> Problems {
        let mut problems = self.pivots_without_source();

        let queries: Vec<&SavedQuery> = self.objects.0.iter().filter_map(query_of).collect();
        let left_out: BTreeSet<ObjectId> = queries_without_their_joins(&queries)
            .into_iter()
            .cloned()
            .collect();
        self.objects.0.retain(|own| {
            let Some(query) = query_of(own).filter(|query| left_out.contains(&query.id)) else {
                return true;
            };
            let name = query.name.as_str();
            let message =
                format!("The query \"{name}\" was left out, because one that it joins is gone.");
            problems.push(Problem::new(ProblemCode::ObjectLeftOut, message));
            false
        });
        problems
    }

    fn pivots_without_source(&self) -> Problems {
        let of_sheets = self.sheets.0.iter().flat_map(|sheet| &sheet.objects.0);
        let tables = ids_of(of_sheets, ObjectType::Table);
        let stored_tables = ids_of(&self.objects.0, ObjectType::StoredTable);
        let has_source = |pivot: &Pivot| match &pivot.source {
            PivotSource::Table(id) => tables.contains(id),
            PivotSource::Model(id) => tables.contains(id) || stored_tables.contains(id),
            PivotSource::Cells(_) | PivotSource::Broken(_) => true,
        };

        let pivots = self.objects.0.iter().filter_map(pivot_of);
        pivots
            .filter(|pivot| !has_source(pivot))
            .map(|pivot| self.lost_source(pivot))
            .collect()
    }

    fn lost_source(&self, pivot: &Pivot) -> Problem {
        let name = pivot.name.as_str();
        let message = format!("The source table of the pivot \"{name}\" is gone.");
        let problem = Problem::new(ProblemCode::PivotSourceGone, message);

        let start = &pivot.start_cell;
        let sheet = self
            .sheets
            .0
            .iter()
            .find(|own| own.sheet_id == start.sheet_id);
        match sheet {
            Some(own) => {
                let cell = Area::new(start.cell, start.cell);
                problem.at(A1Reference::new(Some(own.name.as_str()), cell))
            }
            None => problem,
        }
    }
}

fn ids_of<'o>(
    objects: impl IntoIterator<Item = &'o StatedObject>,
    object_type: ObjectType,
) -> BTreeSet<&'o ObjectId> {
    let of_type = objects.into_iter().map(|StatedObject(own)| own);
    of_type
        .filter(|own| own.object_type() == object_type)
        .map(DocumentObject::id)
        .collect()
}

fn query_of(StatedObject(object): &StatedObject) -> Option<&SavedQuery> {
    if let Some(OnDemandObject::SavedQuery(query)) = object.on_demand() {
        Some(query)
    } else {
        None
    }
}

fn pivot_of(StatedObject(object): &StatedObject) -> Option<&Pivot> {
    if let Some(OnDemandObject::Pivot(pivot)) = object.on_demand() {
        Some(pivot)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
