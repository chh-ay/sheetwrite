//! A spill can make a sheet larger in the middle of a calculation. What formulas after it read of
//! that sheet must not depend on where its cells lay before.

use crate::store::CellStore;

const ROWS: usize = 64;
const SPILL_ROWS: usize = 5_000;

/// Each keeps something about its range for the formulas that read the same one.
const READERS: [&str; 30] = [
    "VLOOKUP(40,Data!A1:B64,2,FALSE)",
    "VLOOKUP(40.5,Data!A1:B64,2,TRUE)",
    "HLOOKUP(100,Data!A1:C64,40,FALSE)",
    "XLOOKUP(40,Data!A1:A64,Data!B1:B64)",
    "LOOKUP(40,Data!A1:A64,Data!B1:B64)",
    "INDEX(Data!A1:C64,MATCH(40,Data!A1:A64,0),3)",
    "MATCH(\"t40\",Data!C1:C64,0)",
    "XMATCH(4000,Data!B:B)",
    "SUM(Data!A1:C64)",
    "SUM(Data!B$1:B40)",
    "SUM(Data!A:B)",
    "SUMIF(Data!A1:A64,\">40\",Data!B1:B64)",
    "SUMIFS(Data!B1:B64,Data!A1:A64,\">10\",Data!C1:C64,\"t4*\")",
    "COUNTIF(Data!C1:C64,\"t4*\")",
    "COUNTIFS(Data!A:A,\">40\",Data!B:B,\"<5000\")",
    "AVERAGEIF(Data!A1:A64,\"<9\",Data!B1:B64)",
    "MAXIFS(Data!B1:B64,Data!A1:A64,\"<40\")",
    "COUNTBLANK(Data!A1:B80)",
    "SUMPRODUCT((Data!A1:A64=40)*Data!B1:B64)",
    "LARGE(Data!B1:B64,25)",
    "RANK(4000,Data!B1:B64)",
    "MEDIAN(Data!A1:B64)",
    "PERCENTILE(Data!B1:B64,0.3)",
    "MODE(Data!A1:B64,40)",
    "STDEV(Data!B1:B64)",
    "CORREL(Data!A1:A64,Data!B1:B64)",
    "SUBTOTAL(9,Data!B1:B64)",
    "SUM(UNIQUE(Data!B1:B64))",
    "SUM(FILTER(Data!B1:B64,Data!A1:A64>40))",
    "SUM(OFFSET(Data!A1,9,1,20,1))",
];

/// What two equal formulas show, one from before and one from after the spill on their sheet.
fn shown_around_a_spill(formula: &str, stored_rows: usize, data_first: bool) -> [String; 2] {
    let mut store = CellStore::new();
    let sheets = [0, 1].map(|sheet| {
        let is_data = (sheet == 0) == data_first;
        store.add_sheet(4, if is_data { stored_rows } else { 8 })
    });
    let [data, readers] = if data_first {
        sheets
    } else {
        [sheets[1], sheets[0]]
    };
    store.set_sheet_name(data, "data", "Data");
    store.set_sheet_name(readers, "readers", "Readers");
    for (row, number) in (0..ROWS).zip(1_u32..) {
        store.set_number(data, row, 0, f64::from(number), 0);
        store.set_number(data, row, 1, f64::from(number * 100), 0);
        store.set_string(data, row, 2, &format!("t{number}"), 0);
    }

    store.begin_mutation();
    // The spill waits for the first formula, and the second one for the spill's last cell.
    store.set_formula(readers, 0, 0, &format!("={formula}"), 0);
    store.set_formula(data, 0, 3, "=SEQUENCE(5000)+0*COUNTA(Readers!A1)", 0);
    store.set_formula(readers, 1, 0, &format!("=IF(Data!D5000>0,{formula})"), 0);
    store.commit_sources();

    let shown = [0, 1].map(|row| {
        let cell = store.get_cell(readers, row, 0);
        format!("{} {} {:?}", cell.kind(), cell.num(), cell.string())
    });
    let last_of_spill = store.get_cell(data, SPILL_ROWS - 1, 3).num();
    assert_eq!(last_of_spill, 5_000.0, "{formula}: {shown:?}");
    shown
}

#[test]
fn readers_after_a_growing_spill_show_what_they_show_on_a_large_sheet() {
    let mut wrong = Vec::new();
    for formula in READERS {
        for data_first in [true, false] {
            let growing = shown_around_a_spill(formula, ROWS, data_first);
            let large = shown_around_a_spill(formula, SPILL_ROWS, data_first);
            if growing != large || large[0] != large[1] {
                wrong.push(format!("{formula}: {growing:?} for {large:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
