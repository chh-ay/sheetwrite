//! Row order of the engine sort against the sort order that Microsoft
//! documents for Excel ("Sort data in a range or table in Excel", section
//! "Learn about sort orders"). Each case sorts one column and checks the
//! data-row permutation ascending and, where the case gives one, descending.

use crate::convert::u32_from_usize;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::CellStore;

const SORT_COLUMN: usize = 0;

/// One cell value of a test column.
enum Entry {
    Number(f64),
    Text(&'static str),
    Bool(bool),
    Formula(&'static str),
    Blank,
}

fn column(entries: &[Entry]) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, entries.len());
    for (row, entry) in entries.iter().enumerate() {
        match entry {
            Entry::Number(value) => store.set_number(sheet, row, SORT_COLUMN, *value, 0),
            Entry::Text(text) => store.set_string(sheet, row, SORT_COLUMN, text, 0),
            Entry::Bool(value) => store.set_bool(sheet, row, SORT_COLUMN, *value, 0),
            Entry::Formula(source) => {
                store.set_formula(sheet, row, SORT_COLUMN, source, 0);
            }
            Entry::Blank => {}
        }
    }
    store.recompute(sheet);
    (store, sheet)
}

/// The single-key path and the multi-key path must give the same order.
fn sorted(store: &CellStore, sheet: u32, ascending: bool) -> Vec<u32> {
    let single = store.sort_rows(SheetHandle::from_raw(sheet), SORT_COLUMN, ascending);
    let candidates: Vec<u32> = (0..u32_from_usize(single.len())).collect();
    let multi = store.sort_rows_multi(
        sheet,
        &[u32_from_usize(SORT_COLUMN)],
        &[u8::from(ascending)],
        &candidates,
        &[],
        Vec::new(),
    );
    assert_eq!(single, multi, "single-key and multi-key order differ");
    single
}

/// A column, its row order ascending and, when checked, descending.
type SortCase<'a> = (&'a str, &'a [Entry], &'a [u32], Option<&'a [u32]>);

#[test]
fn columns_sort_in_the_documented_order() {
    use Entry::{Blank, Bool, Formula, Number, Text};
    let cases: &[SortCase<'_>] = &[
        (
            "numbers from the smallest negative to the largest positive",
            &[Number(3.0), Number(-10.0), Number(0.5), Number(-1.0)],
            &[1, 3, 2, 0],
            Some(&[0, 2, 3, 1]),
        ),
        (
            "text character by character",
            &[Text("A11"), Text("A100"), Text("A1")],
            &[2, 1, 0],
            Some(&[0, 1, 2]),
        ),
        (
            "text ignores case and keeps the original order of equal text",
            &[Text("b"), Text("B"), Text("a"), Text("A")],
            &[2, 3, 0, 1],
            Some(&[0, 1, 2, 3]),
        ),
        (
            "text ignores apostrophes and hyphens, the hyphen last on a tie",
            &[
                Text("co-op"),
                Text("cop"),
                Text("coop"),
                Text("o'clock"),
                Text("oak"),
            ],
            &[2, 0, 1, 4, 3],
            None,
        ),
        (
            "an accent decides only between texts with the same letters",
            &[
                Text("zebra"),
                Text("Ärger"),
                Text("arg"),
                Text("Arger"),
                Text("azur"),
            ],
            &[2, 3, 1, 4, 0],
            Some(&[0, 4, 1, 3, 2]),
        ),
        (
            "error values are equal",
            &[Formula("=NA()"), Formula("=1/0"), Formula("=SQRT(-1)")],
            &[0, 1, 2],
            Some(&[0, 1, 2]),
        ),
        (
            "numbers, text, logical values, errors, then blanks",
            &[
                Blank,
                Formula("=1/0"),
                Bool(false),
                Text("alpha"),
                Number(7.0),
                Formula("=\"beta\""),
                Formula("=TRUE"),
                Formula("=2+3"),
            ],
            &[7, 4, 3, 5, 2, 6, 1, 0],
            Some(&[1, 6, 2, 5, 3, 4, 7, 0]),
        ),
    ];
    for &(name, entries, ascending, descending) in cases {
        let (store, sheet) = column(entries);
        assert_eq!(sorted(&store, sheet, true), ascending, "{name}");
        if let Some(descending_rows) = descending {
            assert_eq!(sorted(&store, sheet, false), descending_rows, "{name}");
        }
    }
}

/// Space and punctuation sort before text digits, then letters: the order
/// Excel 16.0.20625 gives in Data › Sort (verified), not the digits-first
/// order of Microsoft's sort order table.
#[test]
fn text_characters_follow_excel_order() {
    let excel_order = [
        " ", "!", "\"", "#", "$", "%", "&", "(", ")", "*", ",", ".", "/", ":", ";", "?", "@", "[",
        "\\", "]", "^", "_", "`", "{", "|", "}", "~", "+", "<", "=", ">", "0", "1", "2", "3", "4",
        "5", "6", "7", "8", "9", "A", "B", "Z",
    ];
    let entries: Vec<Entry> = excel_order
        .iter()
        .rev()
        .map(|text| Entry::Text(text))
        .collect();
    let (store, sheet) = column(&entries);
    let ascending: Vec<u32> = (0..u32_from_usize(excel_order.len())).rev().collect();

    assert_eq!(sorted(&store, sheet, true), ascending);
}

/// The rows sorted by a custom list, through both the all-rows and the
/// candidate-rows paths, which must agree.
fn sorted_by_list(store: &CellStore, sheet: u32, list: &[&str], ascending: bool) -> Vec<u32> {
    let entries: Vec<String> = list.iter().map(|entry| (*entry).to_owned()).collect();
    let lengths = [u32_from_usize(list.len())];
    let columns = [u32_from_usize(SORT_COLUMN)];
    let directions = [u8::from(ascending)];
    let all = store.sort_rows_multi(sheet, &columns, &directions, &[], &lengths, entries.clone());
    let candidates: Vec<u32> = (0..u32_from_usize(all.len())).collect();
    let chosen =
        store.sort_rows_multi(sheet, &columns, &directions, &candidates, &lengths, entries);
    assert_eq!(all, chosen, "all-rows and candidate-rows order differ");
    all
}

/// Data › Sort with Order › Custom List…, verified in Excel 16.0.20625:
/// text equal to an entry, ignoring case, sorts by the entry's place and
/// before every other value; other values follow in the usual order, and
/// equal entries keep their order. Descending reverses all of that, with
/// blank cells still last.
#[test]
fn custom_lists_sort_their_entries_first_in_list_order() {
    use Entry::{Blank, Bool, Formula, Number, Text};
    let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let (store, sheet) = column(&[
        Text("Wed"),
        Text("mon"),
        Text("pear"),
        Text("Fri"),
        Text("Sunday"),
        Text("apple"),
        Text("Tue"),
        Text("MON"),
        Text("Mon"),
        Text("Thu"),
        Text("Sat"),
        Text("Sun"),
        Text("Banana"),
        Number(3.0),
        Blank,
    ]);
    assert_eq!(
        sorted_by_list(&store, sheet, &days, true),
        [11, 1, 7, 8, 6, 0, 9, 3, 10, 13, 5, 12, 2, 4, 14]
    );
    assert_eq!(
        sorted_by_list(&store, sheet, &days, false),
        [4, 2, 12, 5, 13, 10, 3, 9, 0, 6, 1, 7, 8, 11, 14]
    );

    let levels = ["High", "Medium", "Low"];
    let (store, sheet) = column(&[
        Text("High"),
        Text("zeta"),
        Text("low"),
        Text("Medium"),
        Text("alpha"),
        Text("HIGH"),
        Text("Low"),
        Number(5.0),
        Text("medium "),
        Blank,
        Text("Mid"),
        Bool(true),
        Formula("=NA()"),
    ]);
    assert_eq!(
        sorted_by_list(&store, sheet, &levels, true),
        [0, 5, 3, 2, 6, 7, 4, 8, 10, 1, 11, 12, 9]
    );
    assert_eq!(
        sorted_by_list(&store, sheet, &levels, false),
        [12, 11, 1, 10, 8, 4, 7, 2, 6, 3, 0, 5, 9]
    );
}
