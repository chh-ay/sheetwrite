use sheetwrite_base::{Axis, LineShift, Lines, Shift};

use super::{KeptFrame, NamedSheets, SealedFrame};
use crate::contents::ContentId;
use crate::ids::{ObjectScope, SheetId};
use crate::kept_part::{SealedLinks, SealedParts, SealedPiece};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells};
use crate::picture::Picture;
use crate::record::from_json;

const PLACE: &str = r#""anchor":{"cell":{"corner":{"cell":"B5","xOffsetInEmu":0,"yOffsetInEmu":0},"size":{"widthInEmu":9525,"heightInEmu":9525}}},"layer":0"#;

fn sheet(id: &str) -> SheetId {
    SheetId::new(id).unwrap()
}

/// A frame with a formula that reads the sheet `data`.
fn frame() -> SealedFrame {
    SealedFrame {
        piece: SealedPiece {
            content: ContentId::of(b"<xdr:sp/>"),
            links: SealedLinks::new(Vec::new()).unwrap(),
            parts: SealedParts::new(Vec::new()).unwrap(),
        },
        named_sheets: NamedSheets::new(vec![sheet("data")]).unwrap(),
        may_name_any_sheet: false,
    }
}

fn picture() -> Picture {
    let image_id = ContentId::of(b"image").to_text();
    from_json::<Picture>(&format!(
        r#"{{"id":"p1","imageId":"{image_id}",{PLACE},"name":"Logo"}}"#
    ))
    .unwrap()
    .with_original(frame())
}

/// After a row is inserted above everything on `edited`; the object is on the sheet `own`.
fn after_new_row<T: FollowsCells>(object: &T, edited: &str) -> AfterMove<T> {
    let inserted = Lines::between(Axis::Row, 0, 0).unwrap();
    let edited_id = sheet(edited);
    let moved = MovedCells::on_sheet(&edited_id, Shift::Lines(LineShift::Insert(inserted)));
    object.after_move(&ObjectScope::Sheet(sheet("own")), &moved)
}

#[test]
fn a_kept_frame_goes_only_when_cells_that_it_names_move() {
    let id = ContentId::of(b"<xdr:sp/>").to_text();
    let kept: KeptFrame = from_json(&format!(
        r#"{{"id":"k1",{PLACE},"frame":{{"piece":{{"content":"{id}","links":[],"parts":[]}},"namedSheets":["data"]}}}}"#
    ))
    .unwrap();

    assert_eq!(after_new_row(&kept, "other"), AfterMove::Same);
    assert_eq!(after_new_row(&kept, "data"), AfterMove::on_own_sheet(None));

    let AfterMove::Changed {
        on_own_sheet: Some(moved),
        ..
    } = after_new_row(&kept, "own")
    else {
        panic!("it follows its cells");
    };
    assert_eq!(moved.frame, kept.frame);
    assert_ne!(moved.anchor, kept.anchor);
}

#[test]
fn a_picture_loses_only_its_original_when_cells_that_it_names_move() {
    let before = picture();

    let without = Picture {
        original: None,
        ..before.clone()
    };
    let after = after_new_row(&before, "data");
    assert_eq!(after, AfterMove::on_own_sheet(Some(without)));
}

#[test]
fn an_original_is_saved_for_as_long_as_the_picture_says_the_same() {
    let before = picture();
    assert_eq!(before.unchanged_frame(), Some(&frame()));

    let moved_and_unlocked = Picture {
        layer: crate::layer::Layer(7),
        is_unlocked: true,
        is_left_out_of_print: true,
        ..before.clone()
    };
    assert!(moved_and_unlocked.unchanged_frame().is_some());

    let renamed = Picture {
        name: None,
        ..before
    };
    assert!(renamed.unchanged_frame().is_none());
}
