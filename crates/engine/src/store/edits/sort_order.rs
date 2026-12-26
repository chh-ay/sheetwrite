//! The order that a sort gives the rows of a range.

use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_document::address::SheetArea;
use sheetwrite_document::document::ObjectType;
use sheetwrite_document::edit::ChangeRefusal;
use sheetwrite_document::edit::NoOrder;
use sheetwrite_document::table::RowOrder;
use sheetwrite_document::table::SortBy;
use sheetwrite_document::table::SortKeys;

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::store::CellStore;

impl CellStore {
    /// As in Excel, hidden rows and those of a group, also an open one, keep their place,
    /// and rows that are merged stay together.
    pub(super) fn sorted_rows(
        &self,
        rows: &SheetArea,
        keys: &SortKeys,
    ) -> Result<RowOrder, NoOrder> {
        let merged = self.objects_on(&rows.sheet_id, ObjectType::Merge, &[rows.area]);
        let merges: Vec<Area> = merged
            .into_iter()
            .filter_map(|merge| merge.only_place())
            .collect();
        let height = record_height(&merges, rows.area).ok_or(NoOrder::MergedCells)?;
        let sheet = self
            .tabs
            .with_id(&rows.sheet_id)
            .ok_or_else(|| NoOrder::Refused(ChangeRefusal::NoSuchSheet(rows.sheet_id.clone())))?;

        let lines = rows.area.lines(Axis::Row);
        let settings = self.objects.document().settings(&rows.sheet_id);
        let is_grouped = |row: u32| {
            let own = settings.and_then(|of_sheet| of_sheet.rows.get(row));
            own.is_some_and(|line| line.group_depth.is_some())
        };
        let mut hidden = self.sheets[sheet].visibility.all_hidden_rows();
        let starts: Vec<u32> = (lines.first()..=lines.last())
            .step_by(usize_from_u32(height))
            .filter(|&row| !hidden.skips(row) && !is_grouped(row))
            .collect();

        let mut order: Vec<u32> = (0..lines.count()).collect();
        let sorted = self.sorted_starts(sheet.raw(), &starts, keys);
        for (place, from) in starts.iter().zip(sorted) {
            let (to, source) = (place - lines.first(), from - lines.first());
            for offset in 0..height {
                order[usize_from_u32(to + offset)] = source + offset;
            }
        }

        RowOrder::from_permutation(order).ok_or(NoOrder::Refused(ChangeRefusal::Fault(
            "the order of sorted rows",
        )))
    }

    fn sorted_starts(&self, sheet: u32, starts: &[u32], keys: &SortKeys) -> Vec<u32> {
        // `sort_rows_multi` would take the whole sheet.
        if starts.is_empty() {
            return Vec::new();
        }

        let columns: Vec<u32> = keys
            .as_slice()
            .iter()
            .map(|key| key.column.index())
            .collect();
        let ascending: Vec<u8> = keys
            .as_slice()
            .iter()
            .map(|key| u8::from(!key.is_descending))
            .collect();

        let mut list_lengths = Vec::with_capacity(columns.len());
        let mut list_entries = Vec::new();
        for key in keys.as_slice() {
            let list = match &key.by {
                SortBy::Value(by_value) => by_value.custom_list.as_ref(),
                SortBy::FillColor(_) | SortBy::FontColor(_) => None,
            };
            let entries = list.map_or(&[][..], |own| own.as_slice());
            list_lengths.push(u32_from_usize(entries.len()));
            list_entries.extend(entries.iter().map(|entry| entry.as_str().to_owned()));
        }

        self.sort_rows_multi(
            sheet,
            &columns,
            &ascending,
            starts,
            &list_lengths,
            list_entries,
        )
    }
}

/// Excel sorts merged cells only when all have one size, lie inside the rows and repeat
/// in every record. See "An error message when you sort a range that contains merged
/// cells in Excel" on Microsoft Learn.
fn record_height(merges: &[Area], rows: Area) -> Option<u32> {
    let Some(first) = merges.first() else {
        return Some(1);
    };
    let count = |area: Area, axis| area.lines(axis).count();
    let (height, width) = (count(*first, Axis::Row), count(*first, Axis::Column));
    let first_row = rows.first().row.index();

    let mut columns: Vec<u32> = Vec::new();
    for merge in merges {
        let has_the_size =
            (count(*merge, Axis::Row), count(*merge, Axis::Column)) == (height, width);
        let is_inside = rows.covers(*merge);
        if !has_the_size
            || !is_inside
            || !(merge.first().row.index() - first_row).is_multiple_of(height)
        {
            return None;
        }
        columns.push(merge.first().col.index());
    }
    columns.sort_unstable();
    columns.dedup();

    let row_count = count(rows, Axis::Row);
    let merged_rows = merges.len() * usize_from_u32(height);
    let is_in_each_record = merged_rows == usize_from_u32(row_count) * columns.len();
    (row_count.is_multiple_of(height) && is_in_each_record).then_some(height)
}
