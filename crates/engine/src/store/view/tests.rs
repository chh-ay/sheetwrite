use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    from_json, Change, DocumentChanges, ProblemCode, SettingsChange, SheetArea, SheetId, Style,
};

use super::{View, ViewMemory, ViewedPart, ViewedValue, CELLS_MAX};
use crate::eval::number_locale::NumberLocales;
use crate::store::CellStore;

const DOLLARS: u32 = 1;
const TEXT_COLUMN: u32 = 2;
const LINKED: u32 = 3;
const FOUR_SECTIONS: u32 = 4;
const ERRORS: u32 = 5;
const GERMAN: u32 = 6;
const BOOLEANS: u32 = 7;

/// Two rows with a cell of each kind, and a merge over A5:B6.
fn store() -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 12);
    store.set_sheet_name(sheet, "s1", "Data");
    set_columns(
        &mut store,
        r##"[
            {"firstIndex":1,"lastIndex":1,"settings":{"format":{"numberFormat":{"code":"$0.00"}}}},
            {"firstIndex":2,"lastIndex":2,"settings":{"format":{"numberFormat":{"code":"@"}}}},
            {"firstIndex":4,"lastIndex":4,"settings":{"format":{"numberFormat":{"code":"0;[Red]-0;0;\"<\"@\">\""}}}},
            {"firstIndex":6,"lastIndex":6,"settings":{"numberLocale":"de-DE"}}
        ]"##,
    );
    let answer = store.change_objects(
        r#"[
            {"type":"link","sheetId":"s1","put":{"id":"l1","areas":["D1"],"target":{"web":"https://example.com"}}},
            {"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A5:B6"}}
        ]"#,
    );
    assert!(!answer.contains("\"code\""), "{answer}");

    store.set_number(sheet, 0, 0, 1234.5, 0);
    store.set_number(sheet, 0, 1, 1.5, 0);
    store.set_string(sheet, 0, 2, "5%", 0);
    store.set_string(sheet, 0, 3, "a link", 0);
    store.set_string(sheet, 0, 4, "x", 0);
    store.set_number(sheet, 1, 4, -3.0, 0);
    store.set_formula(sheet, 0, 5, "=1/0", 0);
    store.set_number(sheet, 0, 6, 1.5, 0);
    store.set_formula(sheet, 0, 7, "=1=1", 0);
    store.set_string(sheet, 4, 0, "merged", 0);
    store.commit_sources();
    store
}

fn set_columns(store: &mut CellStore, columns: &str) {
    let settings = SettingsChange::Columns(from_json(columns).unwrap());
    let changes = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), settings)],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(changes)]).unwrap();
}

fn part(rows: &[u32], columns: &[u32]) -> ViewedPart {
    ViewedPart {
        sheet_id: SheetId::new("s1").unwrap(),
        rows: rows.iter().map(|&row| Row::new(row).unwrap()).collect(),
        columns: columns.iter().map(|&col| Col::new(col).unwrap()).collect(),
    }
}

fn text_of<'v>(view: &'v View<'_>, cell: usize) -> &'v str {
    let end = |at: usize| usize::try_from(view.cells[at].text_end).unwrap();
    let start = cell.checked_sub(1).map_or(0, end);
    &view.texts[start..end(cell)]
}

fn look_of<'v>(view: &'v View<'_>, cell: usize) -> &'v Style {
    &view.looks[usize::try_from(view.cells[cell].look).unwrap()]
}

#[test]
fn each_cell_has_the_text_and_the_look_of_its_place() {
    let store = store();
    let columns = [
        BOOLEANS,
        GERMAN,
        ERRORS,
        FOUR_SECTIONS,
        LINKED,
        TEXT_COLUMN,
        DOLLARS,
        0,
    ];
    let expected = [
        ("", ViewedValue::Blank),
        ("", ViewedValue::Blank),
        ("", ViewedValue::Blank),
        ("-3", ViewedValue::Number(-3.0)),
        ("", ViewedValue::Blank),
        ("", ViewedValue::Blank),
        ("", ViewedValue::Blank),
        ("", ViewedValue::Blank),
        ("TRUE", ViewedValue::Boolean(true)),
        ("1,5", ViewedValue::Number(1.5)),
        ("#DIV/0!", ViewedValue::Error),
        ("<x>", ViewedValue::Text),
        ("a link", ViewedValue::Text),
        ("5%", ViewedValue::Text),
        ("$1.50", ViewedValue::Number(1.5)),
        ("1234.5", ViewedValue::Number(1234.5)),
    ];

    let mut memory = ViewMemory::default();
    for _ in 0..2 {
        let views = store
            .view(
                &[part(&[1, 0], &columns)],
                &NumberLocales::default(),
                &mut memory,
            )
            .unwrap();
        let view = &views[0];
        let shown: Vec<_> = (0..view.cells.len())
            .map(|cell| (text_of(view, cell), view.cells[cell].value))
            .collect();

        assert_eq!(shown, expected);
        assert_eq!(view.cells[3].section_color, 3);
        let general = view.cells.iter().filter_map(|cell| cell.general_locale);
        let locales = general.map(|place| view.locales[usize::from(place)]);
        assert!(locales.eq(["de-DE", ""]), "of G1 and A1");
        assert!(
            look_of(view, 12).font.color.is_some(),
            "D1 looks like a link"
        );
        assert!(look_of(view, 4).font.color.is_none(), "D2 has no link");
    }
}

#[test]
fn a_merge_that_begins_outside_brings_its_first_cell() {
    let store = store();
    let mut memory = ViewMemory::default();
    let parts = [
        part(&[5, 6], &[1, 2]),
        part(&[4, 5], &[0, 1]),
        part(&[7], &[0]),
    ];
    let views = store
        .view(&parts, &NumberLocales::default(), &mut memory)
        .unwrap();

    let first_cells = views.iter().map(|view| {
        let merge = view.merges.first()?;
        let cell = usize::try_from(merge.first_cell).unwrap();
        Some((cell, text_of(view, cell)))
    });
    let expected = [Some((4, "merged")), Some((0, "merged")), None];
    assert!(first_cells.eq(expected));
}

/// Row, column and text, sorted.
fn texts_beside(store: &CellStore, asked: ViewedPart) -> Vec<(u32, u32, String)> {
    let mut memory = ViewMemory::default();
    let views = store
        .view(
            std::slice::from_ref(&asked),
            &NumberLocales::default(),
            &mut memory,
        )
        .unwrap();
    let view = &views[0];
    let mut texts: Vec<_> = view
        .beside
        .iter()
        .map(|beside| {
            let row = asked.rows[usize::try_from(beside.row).unwrap()];
            let cell = usize::try_from(beside.cell).unwrap();
            let text = text_of(view, cell).to_owned();
            (row.index(), beside.column.index(), text)
        })
        .collect();
    texts.sort_unstable();
    texts
}

#[test]
fn the_nearest_text_beside_a_part_comes_with_it() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, 12);
    store.set_sheet_name(sheet, "s1", "Data");
    // The part shows the columns 4 and 5.
    let texts = [
        (0, 1, "through blank cells"),
        (1, 1, "behind a number"),
        (2, 1, "behind a formula"),
        (3, 1, "behind a shown cell"),
        (3, 4, "shown"),
        (4, 9, "from the right"),
        (5, 1, "behind a merge"),
        (6, 1, "at a merge in the part"),
        (7, 2, "left"),
        (7, 7, "right"),
        (8, 0, "farther"),
        (8, 1, "nearer"),
        (9, 2, "merged itself"),
        (10, 9, "behind a merge on the right"),
    ];
    for (row, column, text) in texts {
        store.set_string(sheet, row, column, text, 0);
    }
    store.set_number(sheet, 1, 3, 1.0, 0);
    store.set_formula(sheet, 2, 3, "=\"\"", 0);
    store.commit_sources();
    let answer = store.change_objects(
        r#"[
            {"type":"merge","sheetId":"s1","put":{"id":"m1","area":"C6:D6"}},
            {"type":"merge","sheetId":"s1","put":{"id":"m2","area":"E7:F7"}},
            {"type":"merge","sheetId":"s1","put":{"id":"m3","area":"C10:D10"}},
            {"type":"merge","sheetId":"s1","put":{"id":"m4","area":"G11:H11"}}
        ]"#,
    );
    assert!(!answer.contains("\"code\""), "{answer}");

    let expected = [
        (0, 1, "through blank cells"),
        (2, 3, ""),
        (4, 9, "from the right"),
        (7, 2, "left"),
        (7, 7, "right"),
        (8, 1, "nearer"),
    ]
    .map(|(row, column, text)| (row, column, text.to_owned()));
    let rows: Vec<u32> = (0..12).rev().collect();
    assert_eq!(texts_beside(&store, part(&rows, &[4, 5])), expected);

    let far_apart = [11, 0];
    assert_eq!(
        texts_beside(&store, part(&far_apart, &[4, 5])),
        expected[..1]
    );

    let cells = &mut store.sheets[0].cells;
    cells.convert_to_local_paged().unwrap();
    assert_eq!(texts_beside(&store, part(&rows, &[4, 5])), expected);
}

#[test]
fn no_text_comes_through_a_cell_that_is_not_loaded() {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(5, 2, 0, 1 << 20, 100).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_page_load();
    store.set_string(sheet, 0, 1, "behind it", 0);
    store.set_string(sheet, 1, 1, "through a blank cell", 0);
    for (row, column) in [(0, 3), (1, 3), (1, 2)] {
        store.clear_cell(sheet, row, column, 0);
    }
    store.commit_sources();

    let expected = [(1, 1, "through a blank cell".to_owned())];
    assert_eq!(texts_beside(&store, part(&[0, 1], &[3])), expected);
}

#[test]
fn an_unknown_number_locale_is_named_and_shows_us_english() {
    let mut store = store();
    set_columns(
        &mut store,
        r#"[{"firstIndex":6,"lastIndex":6,"settings":{"numberLocale":"xx-XX"}}]"#,
    );
    let mut memory = ViewMemory::default();
    let views = store
        .view(
            &[part(&[0], &[GERMAN])],
            &NumberLocales::default(),
            &mut memory,
        )
        .unwrap();

    assert_eq!(text_of(&views[0], 0), "1.5");
    assert_eq!(views[0].locales, [""]);
    assert_eq!(views[0].unknown_locales, ["xx-XX"]);
}

struct Random(u32);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % limit
    }

    /// About two thirds of them, in any order.
    fn some_of(&mut self, count: u32) -> Vec<u32> {
        let mut lines: Vec<_> = (0..count)
            .filter_map(|line| {
                let order = self.below(1_500);
                (order < 1_000).then_some((order, line))
            })
            .collect();
        lines.sort_unstable();
        lines.into_iter().map(|(_, line)| line).collect()
    }
}

/// Edits ask `looks`, and readers ask `view`.
#[test]
fn a_view_shows_the_looks_that_edits_start_from() {
    let mut random = Random(7);
    let mut memory = ViewMemory::default();
    for _ in 0..20 {
        let mut store = store();
        let bold = from_json(r#"{"font":{"bold":true}}"#).unwrap();
        let styles = [0, store.styles.add(bold).number()];
        for row in 0..12 {
            for column in 0..8 {
                let style = styles[usize::from(random.below(3) == 0)];
                store.set_number(0, row, column, 1.0, style);
            }
        }
        let first = random.below(9) + 1;
        let link = format!(
            r#"[{{"type":"link","sheetId":"s1","put":{{"id":"l2","areas":["B{first}:F{}"],"target":{{"web":"https://example.com"}}}}}}]"#,
            first + 2
        );
        assert!(!store.change_objects(&link).contains("\"code\""));

        let asked = part(&random.some_of(12), &random.some_of(8));
        let views = store
            .view(
                std::slice::from_ref(&asked),
                &NumberLocales::default(),
                &mut memory,
            )
            .unwrap();
        let shown: Vec<Style> = (0..views[0].cells.len())
            .map(|cell| look_of(&views[0], cell).clone())
            .collect();

        let cells = asked
            .rows
            .iter()
            .flat_map(|&row| asked.columns.iter().map(move |&col| CellPos { row, col }));
        for (cell, look) in cells.zip(shown) {
            let alone = SheetArea {
                sheet_id: asked.sheet_id.clone(),
                area: Area::new(cell, cell),
            };
            let id = store.looks(&alone, cell.col)[0].look.shown;
            let shown_alone = store.styles.get(id);
            let expected = shown_alone.unwrap_or_else(|| store.styles.plain());
            assert_eq!(&look, expected, "{cell:?}");
        }
    }
}

#[test]
fn a_view_is_refused_with_the_reason() {
    let store = store();
    let lines: Vec<u32> = (0..1_000).collect();
    let mut elsewhere = part(&[0], &[0]);
    elsewhere.sheet_id = SheetId::new("s9").unwrap();
    let cases = [
        (elsewhere, ProblemCode::SheetNotFound),
        (part(&lines, &lines), ProblemCode::TooManyCells),
    ];
    assert!(lines.len() * lines.len() > CELLS_MAX);

    for (asked, code) in cases {
        let mut memory = ViewMemory::default();
        let problem = store
            .view(&[asked], &NumberLocales::default(), &mut memory)
            .unwrap_err();
        assert_eq!(problem.code, code);
    }
}
