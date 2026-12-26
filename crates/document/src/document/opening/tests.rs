use crate::document::ids::SheetId;
use crate::document::opening::positions_of_merges_on_tables;
use crate::document::Document;

const NOTES: &str = r#"[
    {"type":"note","sheetId":"s1","put":{"id":"000000000007","cell":"B3","text":"a \"b\""}},
    {"type":"note","sheetId":"s1","put":{"id":"000000000008","cell":"A1","text":"c","shown":true}}
]"#;
const MERGES: &str = r#"[
    {"type":"merge","sheetId":"s1","put":{"id":"000000000001","area":"A1:B2"}},
    {"type":"merge","sheetId":"s1","put":{"id":"000000000002","area":"D:E"}}
]"#;

fn opened(open: impl FnOnce(&mut Document, &SheetId) -> bool) -> Option<Document> {
    let mut document = Document::with_sheets(&["s1"]);
    let is_open = open(&mut document, &SheetId::new("s1").unwrap());
    if !is_open {
        assert_eq!(document, Document::with_sheets(&["s1"]), "it adds none");
    }

    is_open.then_some(document)
}

#[test]
fn opening_a_list_gives_the_objects_that_changes_give() {
    let changed = |changes: &str| {
        let mut document = Document::with_sheets(&["s1"]);
        document.change_from_json(changes).unwrap();
        Some(document)
    };

    let texts = r#"["a \"b\"","c"]"#;
    let notes = opened(|document, sheet| document.open_notes(sheet, 7, &[2, 1, 0, 0], texts, &[1]));
    assert_eq!(notes, changed(NOTES));

    let areas = [0, 0, 1, 1, 0, 3, 1_048_575, 4];
    let merges = opened(|document, sheet| document.open_merges(sheet, 1, &areas));
    assert_eq!(merges, changed(MERGES));
}

#[test]
fn a_merge_that_touches_a_table_leaves_a_read_file() {
    let tables = [2, 1, 5, 2, 8, 0, 9, 3];
    let merges = [
        [0, 1, 1, 2], // Above the first table,
        [3, 1, 4, 1], // on it,
        [5, 2, 6, 4], // across its corner,
        [3, 3, 4, 4], // beside it,
        [7, 0, 9, 3], // and over the whole second one.
    ];

    let leaving = positions_of_merges_on_tables(&tables, merges.as_flattened());
    assert_eq!(leaving, Some(vec![1, 2, 4]));
    assert_eq!(positions_of_merges_on_tables(&tables[1..], &[]), None);
}

#[test]
fn a_list_with_one_object_that_cannot_be_there_is_refused() {
    let notes = [
        (&[0, 0, 0, 0][..], r#"["a","b"]"#), // Two on one cell.
        (&[0, 0], r#"[""]"#),
        (&[0, 0], r#"["a","b"]"#),
        (&[0, 0, 1], r#"["a"]"#),
        (&[1_048_576, 0], r#"["a"]"#),
        (&[0, 0], r#"["a""#),
    ];
    for (cells, texts) in notes {
        let open = |document: &mut Document, sheet: &SheetId| {
            document.open_notes(sheet, 1, cells, texts, &[])
        };
        assert_eq!(opened(open), None, "{cells:?} {texts}");
    }

    let merges = [
        &[0, 0, 0, 0][..], // A single cell.
        &[0, 0, 1, 1, 1, 1, 2, 2],
        &[0, 0, 1],
        &[0, 0, 0, 16_384],
    ];
    for areas in merges {
        let open = |document: &mut Document, sheet: &SheetId| document.open_merges(sheet, 1, areas);
        assert_eq!(opened(open), None, "{areas:?}");
    }
}
