use crate::store::CellStore;
use crate::tests::support::test_clock;

#[test]
fn a_change_starts_from_what_each_cell_shows() {
    let mut store = CellStore::new();
    let red = store
        .style_number(r##"{"font":{"color":"#ff0000"}}"##)
        .unwrap();
    let bold = store.style_number(r#"{"font":{"bold":true}}"#).unwrap();

    let shown = [0, red, bold, red];
    let changed = store
        .changed_styles(&shown, r#"{"font":{"bold":true}}"#)
        .unwrap();
    assert_eq!(changed[0], bold);
    assert_eq!(changed[2], bold);
    assert_eq!(changed[1], changed[3]);
    assert_eq!(
        store.styles_as_json(&changed[..2]),
        r##"[{"font":{"bold":true}},{"font":{"color":"#ff0000","bold":true}}]"##
    );

    assert!(store.changed_styles(&shown, r#"{"bold":true}"#).is_err());
}

#[test]
fn painted_styles_have_the_colors_of_the_workbooks_theme() {
    let names = [
        "text1",
        "background1",
        "text2",
        "background2",
        "accent1",
        "accent2",
        "accent3",
        "accent4",
        "accent5",
        "accent6",
        "hyperlink",
        "followedHyperlink",
    ];
    let theme: Vec<u32> = (1..=12).collect();
    let mut store = CellStore::new();

    for (name, color) in names.into_iter().zip(&theme) {
        let format = format!(r#"{{"font":{{"color":{{"theme":"{name}"}}}}}}"#);
        let number = store.style_number(&format).unwrap();
        let painted = format!(r##"[{{"color":"#{color:06x}","verticalAlign":"bottom"}}]"##);
        assert_eq!(
            store.painted_styles_as_json(&[number], &theme),
            painted,
            "{name}"
        );
    }

    let accent = store
        .style_number(r#"{"font":{"color":{"theme":"accent1"}}}"#)
        .unwrap();
    let office = store.painted_styles_as_json(&[accent], &[]);
    assert!(office.contains("#4472c4"), "{office}");
}

#[test]
fn the_plain_style_moves_to_a_new_engine() {
    let mut store = CellStore::new();
    let centered = r#"{"alignment":{"vertical":"center"}}"#;
    store.set_plain_style(centered).unwrap();
    let bottom = store.style_number("{}").unwrap();
    assert!(store.set_plain_style(r#"{"bold":true}"#).is_err());

    let bytes = store.export_memory_state();
    let mut moved = CellStore::read_memory_state(test_clock(), &bytes).unwrap();
    assert_eq!(
        moved.styles_as_json(&[0, 1, bottom]),
        format!("[{centered},{centered},{{}}]")
    );
    assert_eq!(moved.style_number(centered).unwrap(), 1);
    assert_eq!(moved.style_number("{}").unwrap(), bottom);
}

/// The painter and undo steps keep numbers while the store moves to a new engine.
#[test]
fn numbers_keep_their_style_in_a_new_engine() {
    let mut store = CellStore::new();
    let numbers: Vec<u32> = (1..=50)
        .map(|size| {
            let format = format!(r#"{{"font":{{"size":{size}}}}}"#);
            store.style_number(&format).unwrap()
        })
        .collect();
    let before = store.styles_as_json(&numbers);

    let bytes = store.export_memory_state();
    let mut moved = CellStore::read_memory_state(test_clock(), &bytes).unwrap();
    assert_eq!(moved.styles_as_json(&numbers), before);
    assert_eq!(
        moved.style_number(r#"{"font":{"size":50}}"#).unwrap(),
        numbers[49]
    );
}
