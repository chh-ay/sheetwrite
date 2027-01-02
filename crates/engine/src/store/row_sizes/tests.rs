use sheetwrite_document::{HeightInPoints, HeightSource, RowHeight, SheetId};

use super::RowSize;
use crate::store::CellStore;

const ROW_COUNT: u32 = 24;

#[derive(Clone, Copy, Default)]
struct Row {
    /// Points, and whether somebody has set them.
    height: Option<(u32, bool)>,
    is_hidden: bool,
    has_format: bool,
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0 * 48_271 % 2_147_483_647;
        u32::try_from(self.0).unwrap() % limit
    }
}

fn settings_json(index: usize, row: Row) -> String {
    let height = row.height.map_or_else(String::new, |(points, is_set)| {
        let source = if is_set { "set" } else { "fitsText" };
        format!(r#""height":{{"points":{points},"source":"{source}"}},"#)
    });
    let format = if row.has_format {
        r#""format":{"font":{"bold":true}},"#
    } else {
        ""
    };
    format!(
        r#"{{"firstIndex":{index},"lastIndex":{index},"settings":{{{height}{format}"isHidden":{}}}}}"#,
        row.is_hidden
    )
}

/// What one row shows, by the plain rule. `None` when it isn't in the list.
fn expected(row: Row, is_filtered: bool, hides_rows: bool) -> Option<RowSize> {
    let is_named = row.height.is_some() || row.is_hidden || row.has_format;
    if row.is_hidden || is_filtered {
        return (!hides_rows).then_some(RowSize::Hidden);
    }

    let own = row.height.map(|(points, is_set)| {
        let source = if is_set {
            HeightSource::Set
        } else {
            HeightSource::FitsText
        };
        let points = HeightInPoints::new(f64::from(points)).unwrap();
        RowSize::Own(RowHeight { points, source })
    });
    own.or_else(|| (hides_rows && is_named).then_some(RowSize::AsByDefault))
}

#[test]
fn every_row_is_as_high_as_its_settings_and_the_filter_say() {
    let mut random = Random(11);
    for turn in 0..400 {
        let mut rows = [Row::default(); ROW_COUNT as usize];
        for row in &mut rows {
            // 15 points is the usual height. A row that somebody has set to it is named, too.
            let height = [None, Some((15, true)), Some((30, true)), Some((30, false))];
            *row = Row {
                height: height[random.below(4) as usize],
                is_hidden: random.below(3) == 0,
                has_format: random.below(4) == 0,
            };
        }
        let is_kept: Vec<bool> = rows.iter().map(|_| random.below(3) > 0).collect();
        let has_filter = turn % 2 == 0;
        let hides_rows = turn % 4 > 1;

        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, ROW_COUNT as usize);
        store.set_sheet_name(sheet, "s1", "Data");
        let lists: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| settings_json(index, *row))
            .collect();
        let put = format!(
            r#"[{{"type":"settings","sheetId":"s1","put":{{"rows":[{}]}}}},
                {{"type":"settings","sheetId":"s1","put":{{"lineDefaults":{{"hidesRows":{hides_rows}}}}}}}]"#,
            lists.join(",")
        );
        let answer = store.change_objects(&put);
        assert!(answer.starts_with(r#"{"changed""#), "{answer}");
        if has_filter {
            let kept: Vec<u32> = (0..ROW_COUNT)
                .zip(&is_kept)
                .filter_map(|(row, kept)| kept.then_some(row))
                .collect();
            assert!(store.set_filtered_rows(sheet, Some(&kept)));
        }

        let sizes = store.row_sizes(&SheetId::new("s1").unwrap());
        let mut shown = [const { None }; ROW_COUNT as usize];
        for (lines, size) in &sizes {
            for place in &mut shown[lines.first() as usize..=lines.last() as usize] {
                assert!(place.replace(size.clone()).is_none(), "{sizes:?}");
            }
        }
        for (index, row) in rows.into_iter().enumerate() {
            let is_filtered = has_filter && !is_kept[index];
            let own = expected(row, is_filtered, hides_rows);
            assert_eq!(shown[index], own, "turn {turn}, row {index}: {sizes:?}");
        }
        for pair in sizes.windows(2) {
            let [(one, its), (next, other)] = pair else {
                unreachable!()
            };
            assert!(one.last() < next.first(), "{sizes:?}");
            let touch = one.last() + 1 == next.first();
            assert!(!touch || its != other, "{sizes:?}");
        }
    }
}

#[test]
fn a_missing_sheet_has_no_rows() {
    let store = CellStore::new();
    assert!(store.row_sizes(&SheetId::new("s1").unwrap()).is_empty());
}
