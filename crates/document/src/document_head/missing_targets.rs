//! Objects of a saved document that need a sheet or another object that is gone, such as after two
//! people have each deleted something. An edit that makes such an object is refused, but a
//! document opens all the same: nobody could repair it otherwise.

use std::collections::BTreeSet;

use sheetwrite_base::Area;

use super::{DocumentHead, StatedObject};
use crate::address::A1Reference;
use crate::ids::ObjectId;
use crate::moved_cells::WithoutMissingSheets;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::own_name;
use crate::on_demand_object::OnDemandObject;
use crate::pivot::{Pivot, PivotSource};
use crate::problem::{Problem, ProblemCode, ProblemObject, Problems};
use crate::rules::queries_without_their_joins;
use crate::saved_query::SavedQuery;
use crate::tabs::Tabs;

impl DocumentHead {
    /// Comes before [`Self::take_changes`], once all objects are there. Each object that is left
    /// out or has lost something gets a problem. A pivot whose source table is gone stays as it
    /// is, so that it still names the table when that comes back.
    pub fn leave_out_without_target(&mut self) -> Problems {
        let mut tabs = Tabs::default();
        if tabs.change(self.tabs_to_add()).is_err() {
            // The document refuses these sheets, and says why.
            return Problems::new();
        }

        let mut problems = Problems::new();
        for sheet in &mut self.sheets.0 {
            let name = Some(sheet.name.as_str());
            let objects = &mut sheet.objects.0;
            objects.retain_mut(|own| stays_without_sheets(own, name, &tabs, &mut problems));
        }
        let of_workbook = &mut self.objects.0;
        of_workbook.retain_mut(|own| stays_without_sheets(own, None, &tabs, &mut problems));

        problems.extend(self.pivots_without_table());
        self.leave_out_queries(&mut problems);
        problems
    }

    fn leave_out_queries(&mut self, problems: &mut Problems) {
        let queries: Vec<&SavedQuery> = self.objects.0.iter().filter_map(query_of).collect();
        let left_out: BTreeSet<ObjectId> = queries_without_their_joins(&queries)
            .into_iter()
            .cloned()
            .collect();

        self.objects.0.retain(|own| {
            let stays = query_of(own).is_none_or(|query| !left_out.contains(&query.id));
            if !stays {
                let outcome = "was left out, because one that it joins is gone";
                problems.push(problem_of(
                    &own.0,
                    None,
                    ProblemCode::ObjectLeftOut,
                    outcome,
                ));
            }
            stays
        });
    }

    fn pivots_without_table(&self) -> Problems {
        let of_sheets = self.sheets.0.iter().flat_map(|sheet| &sheet.objects.0);
        let tables = ids_of(of_sheets, ObjectType::Table);
        let stored_tables = ids_of(&self.objects.0, ObjectType::StoredTable);
        let has_table = |pivot: &Pivot| match &pivot.source {
            PivotSource::Table(id) => tables.contains(id),
            PivotSource::Model(id) => tables.contains(id) || stored_tables.contains(id),
            PivotSource::Cells(_) | PivotSource::Broken(_) => true,
        };

        let objects = self.objects.0.iter();
        let pivots = objects.filter_map(|own| Some((&own.0, pivot_of(&own.0)?)));
        pivots
            .filter(|(_, pivot)| !has_table(pivot))
            .map(|(object, pivot)| {
                let outcome = "has lost its source table";
                let problem = problem_of(object, None, ProblemCode::PivotSourceGone, outcome);
                match self.first_cell(pivot) {
                    Some(cell) => problem.at(cell),
                    None => problem,
                }
            })
            .collect()
    }

    fn first_cell(&self, pivot: &Pivot) -> Option<A1Reference> {
        let start = &pivot.start_cell;
        let mut sheets = self.sheets.0.iter();
        let sheet = sheets.find(|own| own.sheet_id == start.sheet_id)?;
        let cell = Area::new(start.cell, start.cell);
        Some(A1Reference::new(Some(sheet.name.as_str()), cell))
    }
}

/// Whether the object stays when sheets are missing that it points to. It loses what it had
/// there, as when such a sheet is removed.
fn stays_without_sheets(
    StatedObject(object): &mut StatedObject,
    sheet_name: Option<&str>,
    tabs: &Tabs,
    problems: &mut Problems,
) -> bool {
    let (left, code, outcome) = match object.without_missing_sheets(tabs) {
        WithoutMissingSheets::Same => return true,
        WithoutMissingSheets::Changed(left) => {
            let (code, outcome) = if left.object_type() == ObjectType::Pivot {
                (
                    ProblemCode::PivotSourceGone,
                    "has lost its source, because that sheet is gone",
                )
            } else {
                (
                    ProblemCode::ObjectLostSheet,
                    "has lost what it read on a sheet that is gone",
                )
            };
            (Some(left), code, outcome)
        }
        WithoutMissingSheets::OnMissingSheet {
            left: Some(left), ..
        } => (
            Some(left),
            ProblemCode::ObjectLostSheet,
            "has no place for its result, because that sheet is gone",
        ),
        WithoutMissingSheets::OnMissingSheet { left: None, .. } => (
            None,
            ProblemCode::ObjectLeftOut,
            "was left out, because its sheet is gone",
        ),
    };

    problems.push(problem_of(object, sheet_name, code, outcome));
    let stays = left.is_some();
    if let Some(changed) = left {
        *object = changed;
    }
    stays
}

/// `outcome` is the rest of a sentence that starts with the object.
fn problem_of(
    object: &DocumentObject,
    sheet_name: Option<&str>,
    code: ProblemCode,
    outcome: &str,
) -> Problem {
    let object_type = object.object_type();
    let kind = if object_type == ObjectType::SavedQuery {
        "query"
    } else if object_type == ObjectType::SparklineGroup {
        "sparkline group"
    } else {
        object_type.word()
    };
    // Two pivots can have one name, so nothing finds a pivot by it.
    let of_pivot = pivot_of(object).map(|pivot| pivot.name.as_str());
    let name = own_name(object).or(of_pivot);
    let called = name.map_or_else(String::new, |own| format!(" \"{own}\""));
    let place = sheet_name.map_or_else(String::new, |own| format!(" on {own}"));

    let message = format!("The {kind}{called}{place} {outcome}.");
    Problem::new(code, message).about(ProblemObject {
        object_type,
        id: object.id().clone(),
        name: name.map(str::to_owned),
    })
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

fn pivot_of(object: &DocumentObject) -> Option<&Pivot> {
    if let Some(OnDemandObject::Pivot(pivot)) = object.on_demand() {
        Some(pivot)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
