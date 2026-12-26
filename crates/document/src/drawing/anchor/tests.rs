use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::PartShift;
use sheetwrite_base::shift::Shift;

use super::{Anchor, AnchorAtCell, AnchorAtPosition, Corner, Size, Span};
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::drawing::emu::Emu;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::MovedCells;
use crate::record::{from_json, to_json};

fn cell(name: &str) -> CellPos {
    let (letter, digits) = name.split_at(1);
    CellPos {
        row: Row::new(digits.parse::<u32>().unwrap() - 1).unwrap(),
        col: Col::new(u32::from(letter.as_bytes()[0] - b'A')).unwrap(),
    }
}

/// `E5` is the corner of the cell itself, `E5+` a point inside the cell.
fn corner(name: &str) -> Corner {
    let offset = Emu::new(if name.ends_with('+') { 50_800 } else { 0 }).unwrap();
    Corner {
        cell: cell(name.trim_end_matches('+')),
        x_offset: offset,
        y_offset: offset,
    }
}

/// Two usual columns and nine usual rows.
fn size() -> Size {
    Size {
        width: Emu::new(1_219_200).unwrap(),
        height: Emu::new(1_714_500).unwrap(),
    }
}

fn span(places: &str) -> Anchor {
    let (from, to) = places.split_once(' ').unwrap();
    Anchor::Span(Span::new(corner(from), corner(to)).unwrap())
}

fn at_cell(place: &str) -> Anchor {
    Anchor::Cell(AnchorAtCell {
        corner: corner(place),
        size: size(),
    })
}

fn show_corner(corner: &Corner) -> String {
    let letter = char::from(b'A' + u8::try_from(corner.cell.col.index()).unwrap());
    let is_in = |offset: Emu| if offset == Emu::ZERO { "" } else { "+" };
    format!(
        "{letter}{}{}{}",
        is_in(corner.x_offset),
        corner.cell.row.index() + 1,
        is_in(corner.y_offset)
    )
}

fn show(anchor: Option<&Anchor>) -> String {
    match anchor {
        Some(Anchor::Span(span)) => {
            format!("{} {}", show_corner(span.from()), show_corner(span.to()))
        }
        Some(Anchor::Cell(cell)) => show_corner(&cell.corner),
        Some(Anchor::Fixed(_)) => String::from("fixed"),
        None => String::from("gone"),
    }
}

fn area(name: &str) -> Area {
    let (first, last) = name.split_once(':').unwrap();
    Area::new(cell(first), cell(last))
}

/// `delete rows A5:A14`, `insert columns F1:F1`, `delete up E5:H14`,
/// `insert down E5:H14`, `cut E5:H14 E40` or `move rows A5:A14 A30`, which puts
/// them before row 30.
fn edit(text: &str) -> Shift {
    let words: Vec<&str> = text.split(' ').collect();
    if let ["move", how, cells, before] = words.as_slice() {
        let axis = if *how == "rows" {
            Axis::Row
        } else {
            Axis::Column
        };
        let lines = area(cells).lines(axis);
        let gap = Area::new(cell(before), cell(before)).lines(axis).first();
        let is_down = gap > lines.first();
        let to = gap - if is_down { lines.count() } else { 0 };

        return Shift::Lines(LineShift::Move(LineMove::new(lines, to).unwrap()));
    }
    if let ["cut", source, target] = words.as_slice() {
        return Shift::Cut(Cut::new(area(source), cell(target)).unwrap());
    }

    let [action, how, cells] = words.as_slice() else {
        panic!("{text}")
    };
    let axis = match *how {
        "rows" | "up" | "down" => Axis::Row,
        _ => Axis::Column,
    };
    let lines = area(cells).lines(axis);
    let shift = match *action {
        "insert" => LineShift::Insert(lines),
        _ => LineShift::Remove(lines),
    };

    match *how {
        "rows" | "columns" => Shift::Lines(shift),
        _ => {
            let across = area(cells).lines(axis.other());
            Shift::Part(PartShift::new(shift, across).unwrap())
        }
    }
}

fn after(anchor: &Anchor, text: &str) -> String {
    let sheet_id = SheetId::new("sheet").unwrap();
    let scope = ObjectScope::Sheet(sheet_id.clone());

    match MovedCells::on_sheet(&sheet_id, edit(text)).follow_anchor(&scope, anchor) {
        AfterMove::Same => String::from("same"),
        AfterMove::Changed { on_own_sheet, .. } => show(on_own_sheet.as_ref()),
        AfterMove::Refused(refusal) => format!("{refusal:?}"),
    }
}

/// Recorded in Excel 16 for a chart with each setting.
#[test]
fn follows_rows_and_columns_as_in_excel() {
    let cases = [
        ("E5+ G14+", "delete rows A5:A14", "gone", "E+5"),
        ("E5+ G14+", "delete rows A7:A9", "E+5+ G+11+", "same"),
        ("E5+ G14+", "delete rows A3:A6", "E+3 G+10+", "E+3"),
        ("E5+ G14+", "delete rows A12:A16", "E+5+ G+12", "same"),
        ("E5+ G14+", "delete rows A1:A2", "E+3+ G+12+", "E+3+"),
        ("E5+ G14+", "delete rows A2:A20", "gone", "E+2"),
        ("E5+ G14+", "insert rows A3:A4", "E+7+ G+16+", "E+7+"),
        ("E5+ G14+", "insert rows A5:A6", "E+7+ G+16+", "E+7+"),
        ("E5+ G14+", "insert rows A8:A9", "E+5+ G+16+", "same"),
        // It ends exactly at the bottom of row 14.
        ("E5 G15", "delete rows A5:A14", "gone", "same"),
        ("E5 G15", "delete rows A5:A13", "E5 G6", "same"),
        ("E5 G15", "insert rows A15:A16", "same", "same"),
        // Lines, which have no height.
        ("E5+ G5+", "delete rows A1:A4", "E+1+ G+1+", "E+1+"),
        ("E5+ G5+", "delete rows A5:A5", "gone", "E+5"),
        ("E5 G5", "delete rows A5:A5", "same", "same"),
        ("E15 G15", "delete rows A5:A14", "E5 G5", "E5"),
        ("E5+ G13+", "delete columns E1:G1", "gone", "E5+"),
        ("E5+ G13+", "delete columns F1:F1", "E+5+ F+13+", "same"),
        ("E5+ G13+", "delete columns D1:D1", "D+5+ F+13+", "D+5+"),
        ("E5+ G13+", "insert columns F1:F1", "E+5+ H+13+", "same"),
    ];

    for (places, text, span_after, cell_after) in cases {
        let from = places.split(' ').next().unwrap();
        assert_eq!(after(&span(places), text), span_after, "{places}, {text}");
        assert_eq!(after(&at_cell(from), text), cell_after, "{from}, {text}");
    }
}

/// Recorded in Excel 16 with Insert Cut Cells, for a chart with each setting.
#[test]
fn follows_moved_rows_and_columns_as_in_excel() {
    let cases = [
        ("move rows A5:A14 A30", "E+20+ G+29+", "E+20+"),
        ("move rows A5:A5 A30", "E+5 G+13+", "E+5"),
        ("move rows A7:A8 A30", "E+5+ G+12+", "same"),
        ("move rows A14:A14 A30", "E+5+ G+14", "same"),
        ("move rows A10:A20 A40", "E+5+ G+10", "same"),
        ("move rows A1:A7 A30", "E+1 G+7+", "E+1"),
        ("move rows A30:A31 A8", "E+5+ G+16+", "same"),
        ("move rows A2:A3 A20", "E+3+ G+12+", "E+3+"),
        ("move columns G1:G1 K1", "E+5+ G14+", "same"),
        ("move columns E1:G1 M1", "J+5+ L+14+", "J+5+"),
    ];

    for (text, span_after, cell_after) in cases {
        assert_eq!(after(&span("E5+ G14+"), text), span_after, "{text}");
        assert_eq!(after(&at_cell("E5+"), text), cell_after, "{text}");
    }
}

#[test]
fn follows_cells_deleted_or_inserted_with_a_shift_as_in_excel() {
    let cases = [
        ("F7+ G12+", "gone", "F+5", "F+17+ G+22+", "F+17+"),
        ("F8+ J18+", "same", "F+5", "same", "F+18+"),
        ("F8+ G18+", "F+5 G+8+", "F+5", "F+18+ G+28+", "F+18+"),
        ("D4+ G12+", "same", "same", "same", "same"),
        ("F4+ G12+", "F+4+ G+5", "same", "F+4+ G+22+", "same"),
        ("D7+ G12+", "same", "same", "same", "same"),
        ("D3+ J18+", "same", "same", "same", "same"),
        ("F20+ G25+", "F+10+ G+15+", "F+10+", "F+30+ G+35+", "F+30+"),
        ("F20+ J25+", "same", "F+10+", "same", "F+30+"),
        ("D20+ G25+", "same", "same", "same", "same"),
    ];

    for (places, span_up, cell_up, span_down, cell_down) in cases {
        let from = places.split(' ').next().unwrap();
        let (up, down) = ("delete up E5:H14", "insert down E5:H14");
        assert_eq!(after(&span(places), up), span_up, "{places}");
        assert_eq!(after(&at_cell(from), up), cell_up, "{places}");
        assert_eq!(after(&span(places), down), span_down, "{places}");
        assert_eq!(after(&at_cell(from), down), cell_down, "{places}");
    }
}

#[test]
fn a_span_follows_a_cut_that_holds_its_last_corner_as_in_excel() {
    let cases = [
        ("F7+ G12+", "F+42+ G+47+"),
        ("F8+ J18+", "same"),
        ("F8+ G18+", "same"),
        ("F8+ J12+", "same"),
        ("D4+ G12+", "D+39+ G+47+"),
        ("F4+ G12+", "F+39+ G+47+"),
        ("D7+ G12+", "D+42+ G+47+"),
        ("D3+ J18+", "same"),
        ("E5 I15", "E40 I50"),
    ];

    for (places, moved) in cases {
        assert_eq!(after(&span(places), "cut E5:H14 E40"), moved, "{places}");
    }
}

#[test]
fn an_object_with_its_own_size_follows_a_cut_when_it_ends_in_it() {
    for (place, moved) in [("F5+", "F+40+"), ("F4+", "F+39+"), ("F6+", "same")] {
        let cut = after(&at_cell(place), "cut E5:H14 E40");
        assert_eq!(cut, moved, "{place}");
    }
}

#[test]
fn a_cut_to_another_sheet_takes_the_object_along() {
    let [source, target] = ["source", "target"].map(|id| SheetId::new(id).unwrap());
    let cut = Cut::new(area("E5:H14"), cell("E40")).unwrap();
    let moved = MovedCells::cut(&source, &target, cut);

    let on_source = moved.follow_anchor(&ObjectScope::Sheet(source.clone()), &span("F7+ G12+"));
    let AfterMove::Changed {
        on_own_sheet: None,
        on_target_sheet,
    } = on_source
    else {
        panic!("{on_source:?}")
    };
    assert_eq!(show(on_target_sheet.as_ref()), "F+42+ G+47+");

    let under_the_paste = span("F41+ G43+");
    let on_target = moved.follow_anchor(&ObjectScope::Sheet(target.clone()), &under_the_paste);
    assert_eq!(on_target, AfterMove::Same);
}

#[test]
fn a_fixed_object_never_moves() {
    let fixed = Anchor::Fixed(AnchorAtPosition {
        from_left: Emu::ZERO,
        from_top: Emu::ZERO,
        size: size(),
    });

    for text in ["delete rows A1:A20", "insert down A1:H14", "cut A1:H14 E40"] {
        assert_eq!(after(&fixed, text), "same", "{text}");
    }
}

#[test]
fn an_object_pushed_past_the_last_row_stays_on_the_sheet() {
    let rows = "insert rows A1:A1048570";

    assert_eq!(after(&span("E5+ G14+"), rows), "E+1048575+ G+1048576");
    assert_eq!(after(&span("E12+ G14+"), rows), "E+1048576 G+1048576");
}

#[test]
fn json_gives_back_the_same_anchor() {
    let fixed = concat!(
        r#"{"fixed":{"fromLeftInEmu":12700,"fromTopInEmu":0,"#,
        r#""size":{"widthInEmu":1,"heightInEmu":2}}}"#
    );
    let read: Anchor = from_json(fixed).unwrap();
    assert_eq!(to_json(&read), fixed);

    for anchor in [span("E5+ G14"), at_cell("C2+")] {
        assert_eq!(from_json(&to_json(&anchor)), Ok(anchor));
    }
}

#[test]
fn refuses_what_is_no_anchor() {
    let from = to_json(&corner("E5+"));
    let above = to_json(&corner("E4+"));

    for text in [
        String::from("{}"),
        format!(r#"{{"span":{{"from":{from},"to":{above}}}}}"#),
        format!(r#"{{"cell":{{"corner":{from},"size":{{"widthInEmu":1.5,"heightInEmu":1}}}}}}"#),
        format!(r#"{{"cell":{{"corner":{from},"size":{{"widthInEmu":-1,"heightInEmu":1}}}}}}"#),
    ] {
        assert!(from_json::<Anchor>(&text).is_err(), "{text}");
    }
}
