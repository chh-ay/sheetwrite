use std::collections::BTreeMap;

use sheetwrite_base::{Area, Axis, CellPos, Col};
use sheetwrite_document::{
    FileProblems, FilterColumn, FilterColumns, SheetFilter, SheetSettings, SheetSort, SortKey,
    SortKeys,
};

use super::FoundSettings;
use crate::filters::{
    write_filter, write_sort, FileFilter, FileSort, FilteredColumn, NewFilterColumn, NewSort,
    NewSortKey,
};
use crate::formats::NewFormats;
use crate::problem::{FILTER_SETTING, SORT_SETTING};
use crate::xml::writer::Element;

impl FoundSettings {
    /// Excel writes the sort that was made with a filter's buttons inside the filter.
    pub(crate) fn add_filter(
        &mut self,
        area: Option<Area>,
        written: FileFilter,
        problems: &mut FileProblems,
    ) {
        if let Some(sort) = written.sort {
            self.add_sort(sort, problems);
        }

        let filter =
            area.and_then(|own| SheetFilter::new(own, columns(own, written.columns, problems)?));
        if filter.is_none() {
            problems.report(FILTER_SETTING, None);
        }
        self.settings.filter = filter;
    }

    /// A sheet has one sort. Of two in a file, the first one counts: the one in the filter.
    pub(crate) fn add_sort(&mut self, written: FileSort, problems: &mut FileProblems) {
        // What couldn't be read is reported already.
        if written.keys.is_empty() {
            return;
        }

        let keys = written.keys.into_iter().map(|key| SortKey {
            column: key.column,
            by: key.by,
            is_descending: key.is_descending,
        });
        let sort = SortKeys::new(keys.collect())
            .zip(written.area)
            .and_then(|(known, area)| SheetSort::new(area, known));
        if sort.is_none() || self.settings.sort.is_some() {
            problems.report(SORT_SETTING, None);
            return;
        }
        self.settings.sort = sort;
    }
}

/// Of two conditions for one column, the first counts.
fn columns(
    area: Area,
    written: Vec<FilteredColumn>,
    problems: &mut FileProblems,
) -> Option<FilterColumns> {
    let own = area.lines(Axis::Column);
    let mut known = BTreeMap::new();
    for filtered in written {
        let index = own.first().saturating_add(filtered.place);
        let Some(column) = Col::new(index).filter(|_| own.contains(index)) else {
            problems.report(FILTER_SETTING, None);
            continue;
        };
        if filtered.condition.is_some() || filtered.hides_button {
            known.entry(index).or_insert(FilterColumn {
                column,
                condition: filtered.condition,
                hides_button: filtered.hides_button,
            });
        }
    }

    FilterColumns::new(known.into_values().collect())
}

/// `<autoFilter>` and `<sortState>`. With a filter, the sort stands inside it, as in Excel.
pub(super) fn write_filter_and_sort(
    sheet: &mut Element<'_>,
    settings: &SheetSettings,
    formats: &mut NewFormats,
) {
    let sort = settings.sort.as_ref().map(|own| NewSort {
        area: own.area(),
        keys: own
            .keys()
            .as_slice()
            .iter()
            .map(|key| new_key(own.area(), key))
            .collect(),
    });
    let Some(filter) = &settings.filter else {
        if let Some(own) = &sort {
            write_sort(sheet.child("sortState"), own, formats);
        }
        return;
    };

    let first = filter.area().lines(Axis::Column).first();
    let columns = filter.columns().as_slice().iter();
    let filtered: Vec<_> = columns
        .map(|own| NewFilterColumn {
            place: own.column.index() - first,
            condition: own.condition.as_ref(),
            hides_button: own.hides_button,
        })
        .collect();
    write_filter(
        sheet.child("autoFilter"),
        filter.area(),
        &filtered,
        sort.as_ref(),
        formats,
    );
}

fn new_key(area: Area, key: &SortKey) -> NewSortKey<'_> {
    let at = |corner: CellPos| CellPos {
        col: key.column,
        ..corner
    };
    NewSortKey {
        cells: Area::new(at(area.first()), at(area.last())),
        by: &key.by,
        is_descending: key.is_descending,
    }
}
