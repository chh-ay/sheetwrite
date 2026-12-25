//! Pasted copies, on a real store. The results are Excel's.

use sheetwrite_base::{Area, Axis};
use sheetwrite_document::{
    from_json, Change, DocumentChanges, EditStatus, ProblemCode, SettingsChange, SheetId,
};

use super::{apply, codes, store};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;

fn copy(source: &str, target: &str, more: &str) -> String {
    format!(r#"[{{"action":"copyCells","source":"Data!{source}","target":"Data!{target}"{more}}}]"#)
}

/// One edit of a list.
fn write(target: &str, values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"Data!{target}","values":{values}}}"#)
}

/// Every filled cell of the area as `D2:3`, with its formula behind.
fn shown(store: &CellStore, area: &str) -> String {
    let area: Area = from_json(&format!("\"{area}\"")).unwrap();
    let mut cells = Vec::new();
    for row in area.lines(Axis::Row).first()..=area.lines(Axis::Row).last() {
        for column in area.lines(Axis::Column).first()..=area.lines(Axis::Column).last() {
            let place = (
                usize::try_from(row).unwrap(),
                usize::try_from(column).unwrap(),
            );
            let cell = store.get_cell(0, place.0, place.1);
            let letter = char::from(b'A' + u8::try_from(column).unwrap());
            let formula = store.formula_source(0, place.0, place.1);
            if cell.num() != 0.0 {
                let behind = formula.map_or(String::new(), |text| format!(" {text}"));
                cells.push(format!("{letter}{}:{}{behind}", row + 1, cell.num()));
            }
        }
    }
    cells.join("; ")
}

#[test]
fn a_copy_repeats_where_the_target_has_room_for_whole_ones() {
    let block = [write("A1:B1", "[[1,2]]"), write("A2", "3")].join(",");
    let formula = write("B2", r#"{"formula":"=A1+1"}"#);
    let areas = write("A1:D3", "[[11,12,13,14],[21,22,23,24],[31,32,33,34]]");
    let square = format!("[{block},{formula}]");
    let several = format!("[{areas}]");
    let once = "D1:1; E1:2; D2:3; E2:2 =D1+1";
    let below = "D1:1; E1:2; D2:3; E2:2 =D1+1; D3:1; E3:2; D4:3; E4:2 =D3+1";
    let beside = "D1:1; E1:2; F1:1; G1:2; D2:3; E2:2 =D1+1; F2:3; G2:2 =F1+1";

    for (filled, source, target, expected) in [
        (&square, "A1:B2", "D1", once),
        (&square, "A1:B2", "D1:G2", beside),
        (&square, "A1:B2", "D1:D4", below),
        // One direction doesn't fit, so neither repeats.
        (&square, "A1:B2", "D1:F3", once),
        (&square, "A1:B2", "D1:G3", once),
        (&several, "A1:B1,A3:B3", "F1", "F1:11; G1:12; F2:31; G2:32"),
        (
            &several,
            "A1:A3,C1:C3",
            "F1",
            "F1:11; G1:13; F2:21; G2:23; F3:31; G3:33",
        ),
    ] {
        let mut store = store();
        apply(&mut store, filled);
        store.recompute(0);
        let before = whole_store(&store);

        let (result, made) = apply(&mut store, &copy(source, target, ""));
        assert_eq!(codes(&result), [], "{source} to {target}");
        store.recompute(0);
        let written = if source.len() > 5 { "F1:H12" } else { "D1:H12" };
        assert_eq!(shown(&store, written), expected, "{source} to {target}");

        store.make_undo(&made.unwrap().changes.undo).unwrap();
        store.recompute(0);
        assert_eq!(
            whole_store(&store)[1..],
            before[1..],
            "undo {source} to {target}"
        );
    }

    let mut store = store();
    apply(&mut store, &several);
    let refused = apply(&mut store, &copy("A1:B1,C3:D3", "F1", "")).0;
    assert_eq!(codes(&refused)[0].0, ProblemCode::InvalidEdit);
}

#[test]
fn values_come_without_their_formulas_and_a_part_of_a_spill_as_values() {
    let formulas = [
        write("A1", r#"{"formula":"=SEQUENCE(3)"}"#),
        write("B1", r#"{"formula":"=A2*10"}"#),
    ];
    for (source, more, expected) in [
        ("A1:A3", r#","parts":["values"]"#, "D1:1; D2:2; D3:3"),
        ("B1", r#","parts":["values"]"#, "D1:20"),
        ("A2:A3", "", "D1:2; D2:3"),
    ] {
        let mut store = store();
        apply(&mut store, &format!("[{}]", formulas.join(",")));
        let result = apply(&mut store, &copy(source, "D1", more)).0;
        assert_eq!(codes(&result), [], "{source}");
        store.recompute(0);
        assert_eq!(shown(&store, "D1:D12"), expected, "{source}{more}");
    }
}

/// A1 is bold with two decimals and locked, B2 is open.
fn with_formats(protection: Option<&str>) -> CellStore {
    let mut store = store();
    let bold = r#"{"action":"setCellStyle","target":"Data!A1","style":{"font":{"bold":true},"numberFormat":{"code":"0.00"}}}"#;
    let open =
        r#"{"action":"setCellStyle","target":"Data!B2","style":{"protection":{"locked":false}}}"#;
    apply(
        &mut store,
        &format!("[{},{bold},{open}]", write("A1", "1.5")),
    );

    if let Some(json) = protection {
        let protect = SettingsChange::Protection(Some(Box::new(from_json(json).unwrap())));
        let of_sheet = DocumentChanges {
            settings: vec![(SheetId::new("s1").unwrap(), protect)],
            ..DocumentChanges::default()
        };
        store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
    }
    store
}

#[test]
fn a_protected_sheet_can_leave_out_the_formats_and_never_takes_the_lock() {
    let bold = r#"[{"numberFormat":{"code":"0.00"},"font":{"bold":true}"#;
    let open = r#","protection":{"locked":false}}]"#;
    let bold_and_open = format!("{bold}{open}");
    let bold_and_locked = format!("{bold}}}]");
    let only_open = r#"[{"protection":{"locked":false}}]"#;
    let no_formats = Some("{}");
    let formats = Some(r#"{"allowsFormattingCells":true}"#);

    for (protection, parts, value, style, reported) in [
        (None, "", 1.5, bold_and_locked.as_str(), false),
        (
            None,
            r#","parts":["styles"]"#,
            0.0,
            bold_and_locked.as_str(),
            false,
        ),
        (formats, "", 1.5, bold_and_open.as_str(), false),
        (
            formats,
            r#","parts":["styles"]"#,
            0.0,
            bold_and_open.as_str(),
            false,
        ),
        (no_formats, "", 1.5, only_open, true),
        (no_formats, r#","parts":["values"]"#, 1.5, only_open, false),
        (no_formats, r#","parts":["styles"]"#, 0.0, only_open, true),
    ] {
        let mut store = with_formats(protection);
        let result = apply(&mut store, &copy("A1", "B2", parts)).0;
        let case = format!("{protection:?} {parts}");
        assert_ne!(result.status, EditStatus::Refused, "{case}");
        assert_eq!(!codes(&result).is_empty(), reported, "{case}");

        let cell = store.get_cell(0, 1, 1);
        assert_eq!(cell.num().to_bits(), f64::to_bits(value), "{case}");
        assert_eq!(store.styles_as_json(&[cell.style()]), style, "{case}");
    }

    // The locked C2 stays as it is.
    let mut store = with_formats(formats);
    let result = apply(&mut store, &copy("A1", "B2:C2", "")).0;
    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(store.get_cell(0, 1, 1).num().to_bits(), 0.0f64.to_bits());
}
