use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{SheetArea, SheetId, StyleId};

use crate::store::pivot_tests::{fixture, make_fixture_pivot};
use crate::store::CellStore;

const ROWS: u32 = 16;

fn column(sheet_id: &str, index: u32) -> (SheetArea, Col) {
    let col = Col::new(index).unwrap();
    let [first, last] = [0, ROWS - 1].map(|row| CellPos {
        row: Row::new(row).unwrap(),
        col,
    });
    let cells = SheetArea {
        sheet_id: SheetId::new(sheet_id).unwrap(),
        area: Area::new(first, last),
    };
    (cells, col)
}

/// Own and shown, one for each row.
fn looks(store: &mut CellStore, sheet_id: &str, index: u32) -> Vec<(u32, StyleId)> {
    let (cells, col) = column(sheet_id, index);
    let alike = store.looks(&cells, col).into_iter();
    alike
        .flat_map(|own| {
            let count = usize::try_from(own.cell_count()).unwrap();
            std::iter::repeat_n((own.look.own.number(), own.look.shown), count)
        })
        .collect()
}

/// Every kind of content in column A, with other styles, and rows that nobody stores below.
fn fill(store: &mut CellStore, sheet: u32) {
    store.set_number(sheet, 0, 0, 1.0, 3);
    store.set_string(sheet, 1, 0, "text", 3);
    store.set_bool(sheet, 2, 0, true, 4);
    store.set_formula(sheet, 3, 0, "=1/0", 5);
    store.set_formula(sheet, 4, 0, "=A1&\"x\"", 5);
    store.clear_cell(sheet, 5, 0, 6);
    store.set_formula(sheet, 6, 0, "=SEQUENCE(3)", 7);
    store.clear_cell(sheet, 7, 0, 8);
}

/// A cell's value takes no part in what it looks like, whatever it is and however it is stored.
#[test]
fn the_own_style_is_that_of_the_cell_in_every_kind_of_sheet() {
    let mut dense = CellStore::new();
    let sheet = dense.add_sheet(2, 10);
    dense.set_sheet_name(sheet, "s1", "Data");
    fill(&mut dense, sheet);

    // Its rows from the ninth on aren't loaded.
    let mut paged = CellStore::new();
    let in_pages = paged.new_paged_sheet(2, 10, 0, 1 << 20, 0).unwrap();
    paged.set_sheet_name(in_pages, "s1", "Data");
    paged.begin_page_load();
    fill(&mut paged, in_pages);

    let (mut with_pivot, source, output) = fixture(12);
    with_pivot.set_sheet_name(source, "s1", "Data");
    with_pivot.set_sheet_name(output, "s2", "Report");
    with_pivot.clear_cell(output, 1, 1, 9);
    make_fixture_pivot(&mut with_pivot, source, output);

    for (name, mut store, sheet_id, sheet) in [
        ("dense", dense, "s1", sheet),
        ("paged", paged, "s1", in_pages),
        ("pivot", with_pivot, "s2", output),
    ] {
        store.commit_sources();
        store.recompute(sheet);
        let mut styled_count = 0;
        for index in 0..3 {
            let found = looks(&mut store, sheet_id, index);
            let rows = 0..usize::try_from(ROWS).unwrap();
            let place = usize::try_from(index).unwrap();
            let own: Vec<_> = rows
                .map(|row| store.get_cell(sheet, row, place).style())
                .collect();
            let read: Vec<_> = found.iter().map(|look| look.0).collect();
            assert_eq!(read, own, "{name} {index}");
            styled_count += own.iter().filter(|style| **style != 0).count();
        }
        assert!(styled_count > 0, "{name}");
    }
}

/// A link begins and ends beneath cells with a style of their own, and goes on below the stored
/// rows.
#[test]
fn a_link_shows_only_where_a_cell_has_no_style_of_its_own() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 6);
    store.set_sheet_name(sheet, "s1", "Data");
    for row in [1, 2, 3] {
        store.clear_cell(sheet, row, 0, 50);
    }
    let links = r#"[{"type":"link","sheetId":"s1","put":{"id":"l1","areas":["A3:A5","A9:A10"],
        "target":{"web":"https://example.com"}}}]"#;
    let answer = store.change_objects(links);
    assert!(!answer.contains("\"code\""), "{answer}");

    let (cells, col) = column("s1", 0);
    let alike = store.looks(&cells, col);
    let (plain, own) = (StyleId::PLAIN, StyleId::from_number(50));
    let link = alike[2].look.shown;
    assert!(link != plain && link != own);

    let found: Vec<_> = alike
        .iter()
        .map(|cells| (cells.cell_count(), cells.look.shown))
        .collect();
    let expected = [
        (1, plain),
        (3, own),
        (1, link),
        (3, plain),
        (2, link),
        (6, plain),
    ];
    assert_eq!(found, expected);
}
