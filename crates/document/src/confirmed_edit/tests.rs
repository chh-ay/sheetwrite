use super::write::{write_edit, SentChanges};
use super::{ConfirmedEdit, EditKind, EditReadError};
use crate::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource, NewFormula};
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::change::{BlockCells, CellChange, Change, ChangeRefusal, NotSendable};
use crate::edits::locks::allowed_change::AllowedChange;
use crate::ids::SheetId;
use crate::moved_cells::MadeBy;
use crate::record::{from_json, OnDemandCode};
use crate::style::StyleTable;

/// One column with these cells. A style is a place in the edit's list, counted from 1.
fn column(cells: &[CellSource], styles: Option<&[u32]>) -> CellBlock {
    let rows = u32::try_from(cells.len()).unwrap();
    let parts = styles.map_or(BlockParts::Content, |_| BlockParts::ContentAndStyles);
    let mut builder = CellBlockBuilder::new(BlockSize::new(rows, 1).unwrap(), parts).unwrap();
    for (row, &source) in (0..rows).zip(cells) {
        let at = CellOffset { row, column: 0 };
        builder.set_content(at, source).unwrap();
    }
    for (row, &style) in (0..rows).zip(styles.unwrap_or_default()) {
        builder
            .set_style(CellOffset { row, column: 0 }, style)
            .unwrap();
    }
    builder.finish()
}

fn formula(text: &str, change: impl FnOnce(&mut NewFormula)) -> CellBlock {
    let size = BlockSize::ONE_CELL;
    let mut builder = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let mut new = NewFormula {
        text: builder.add_text(text).unwrap(),
        held_spill: None,
        saved: None,
    };
    change(&mut new);
    let added = builder.add_formula(new).unwrap();
    let at = CellOffset { row: 0, column: 0 };
    builder.set_content(at, CellSource::Formula(added)).unwrap();
    builder.finish()
}

fn entered_as_array() -> CellBlock {
    let mut builder = CellBlockBuilder::new(BlockSize::ONE_CELL, BlockParts::Content).unwrap();
    let text = builder.add_text("=A1:A3").unwrap();
    let formula = NewFormula {
        text,
        held_spill: None,
        saved: None,
    };
    let added = builder.add_formula(formula).unwrap();
    builder.set_array_area(added, BlockSize::ONE_CELL).unwrap();
    let at = CellOffset { row: 0, column: 0 };
    builder.set_content(at, CellSource::Formula(added)).unwrap();
    builder.finish()
}

/// The bytes of an edit as a server gets them.
fn bytes(json: &str, blocks: &[Vec<u8>]) -> Vec<u8> {
    let parts = std::iter::once(json.as_bytes()).chain(blocks.iter().map(Vec::as_slice));
    let behind_lengths = parts.flat_map(|part| {
        let length = u32::try_from(part.len()).unwrap().to_le_bytes();
        length.into_iter().chain(part.iter().copied())
    });
    behind_lengths.collect()
}

fn with_change(change: &str) -> String {
    format!(r#"{{"format":1,"styles":[{{}}],"changes":[{change}]}}"#)
}

fn write_one(block: CellBlock) -> Result<Vec<u8>, ChangeRefusal> {
    let change = Change::Cells(CellChange::Block {
        sheet: SheetId::new("s1").unwrap(),
        cells: BlockCells::at(from_json(r#""A1""#).unwrap(), block).unwrap(),
    });
    let sent = SentChanges::new(vec![change])?;
    Ok(write_edit(EditKind::Edit, &sent, &StyleTable::default()))
}

#[test]
fn an_edit_is_the_same_after_it_was_sent_and_made_elsewhere() {
    let numbers = [CellSource::Number(1.0), CellSource::Blank];
    let blocks = [
        column(&numbers, Some(&[1, 0])).to_bytes(),
        column(&[CellSource::Bool(true), CellSource::Blank], None).to_bytes(),
        formula("=A7", |_| ()).to_bytes(),
    ];
    let changes = [
        r#"{"type":"shift","sheetId":"s1","insert":"5:6"}"#,
        r#"{"type":"shift","sheetId":"s1","remove":"C:C"}"#,
        r#"{"type":"shift","sheetId":"s1","move":{"from":"5:6","to":"9:10"}}"#,
        r#"{"type":"shift","sheetId":"s1","insert":"5:6","across":"B:C"}"#,
        r#"{"type":"shift","sheetId":"s1","remove":"B:B","across":"2:1048576"}"#,
        r#"{"type":"cut","sheetId":"s1","source":"A1:B2","first":"D5"}"#,
        r#"{"type":"cut","sheetId":"s1","source":"A1:B2","targetSheetId":"s2","first":"D5"}"#,
        r#"{"type":"sort","sheetId":"s1","rows":"2:4","columns":["A:C","E:E"],"order":[2,0,1]}"#,
        r#"{"type":"cells","sheetId":"s1","first":"A5","rowCount":2,"columnCount":1,"block":0}"#,
        r#"{"type":"scatteredCells","sheetId":"s1","places":["A1","C7"],"block":1}"#,
        r#"{"type":"followedFormulas","sheetId":"s1","places":["D1"],"block":2}"#,
        r#"{"type":"clearCells","sheetId":"s1","area":"A1:B3"}"#,
        r#"{"type":"styles","sheetId":"s1","area":"A1:B3","styles":[[2,2],[1,0],[3,null]]}"#,
        r#"{"type":"document","changes":[{"type":"note","sheetId":"s1","remove":"n1"}]}"#,
    ]
    .join(",");

    for (head, kind, made_by) in [
        ("", EditKind::Edit, MadeBy::Peer),
        (r#","kind":"undo""#, EditKind::Undo, MadeBy::Undo),
        (r#","kind":"redo""#, EditKind::Redo, MadeBy::Undo),
    ] {
        let json = format!(
            r#"{{"format":1{head},"styles":[{{"font":{{"bold":true}}}},{{}}],"changes":[{changes}]}}"#
        );
        let sent = bytes(&json, &blocks);

        // Its numbers of styles are others than the places in the edit.
        let mut styles = StyleTable::default();
        styles.add(from_json(r#"{"font":{"italic":true}}"#).unwrap());
        let read = ConfirmedEdit::from_bytes(&sent, OnDemandCode::Loaded).unwrap();
        assert_eq!(read.kind(), kind);
        let allowed = read.into_allowed(&mut styles);
        assert!(allowed.iter().all(|own| own.made_by() == made_by));

        let made = allowed.into_iter().map(AllowedChange::into_change);
        let again = SentChanges::new(made.collect()).unwrap();
        assert_eq!(write_edit(kind, &again, &styles), sent, "{json}");
    }
}

#[test]
fn a_refusal_names_the_place_in_the_edit() {
    let cells = |more: &str| {
        format!(r#"{{"type":"cells","sheetId":"s1","first":"A1","rowCount":1,{more}}}"#)
    };
    let one = column(&[CellSource::Number(1.0)], None).to_bytes();
    let styled = column(&[CellSource::Blank], Some(&[2])).to_bytes();
    let saved = formula("=A1", |new| new.saved = Some(CellSource::Number(1.0))).to_bytes();
    let mut newer = one.clone();
    newer[4] = 2;
    let followed = r#"{"type":"followedFormulas","sheetId":"s1","places":["A1"],"block":0}"#;
    let whole = cells(r#""columnCount":1,"block":0"#);

    for (change, blocks, place) in [
        (r#"{"type":"paint","sheetId":"s1"}"#, vec![], "changes[0]"),
        (
            r#"{"type":"clearCells","sheetId":"s1","area":"A1","all":true}"#,
            vec![],
            "changes[0].all",
        ),
        (
            r#"{"type":"shift","sheetId":"s1","insert":"B2:C5"}"#,
            vec![],
            "changes[0].insert",
        ),
        (
            r#"{"type":"shift","sheetId":"s1","insert":"5:6","remove":"5:6"}"#,
            vec![],
            "changes[0]",
        ),
        (
            r#"{"type":"styles","sheetId":"s1","area":"A1","styles":[[1,2]]}"#,
            vec![],
            "changes[0].styles",
        ),
        (
            r#"{"type":"styles","sheetId":"s1","area":"A1","styles":[[0,1],[1,1]]}"#,
            vec![],
            "changes[0].styles[0]",
        ),
        // A server would see fewer cells than the edit writes.
        (
            &cells(r#""columnCount":2,"block":0"#),
            vec![one.clone()],
            "changes[0].block",
        ),
        (&whole, vec![], "changes[0].block"),
        (&whole, vec![styled], "changes[0].block"),
        (&whole, vec![saved], "changes[0].block"),
        (&whole, vec![newer], "changes[0].block"),
        // The engine would make an ordinary formula of it.
        (
            &whole,
            vec![entered_as_array().to_bytes()],
            "changes[0].block",
        ),
        (
            &format!("{whole},{whole}"),
            vec![one.clone()],
            "changes[1].block",
        ),
        (&whole, vec![one.clone(), one.clone()], "changes"),
        (followed, vec![one], "changes[0].block"),
    ] {
        let sent = bytes(&with_change(change), &blocks);
        let read = ConfirmedEdit::from_bytes(&sent, OnDemandCode::Loaded);
        let Err(EditReadError::Invalid(error)) = read else {
            panic!("{change}: {read:?}");
        };
        assert_eq!(error.field(), Some(place), "{change}: {error:?}");
    }

    let other_kind = r#"{"format":1,"kind":"edit","styles":[],"changes":[]}"#;
    let read = ConfirmedEdit::from_bytes(&bytes(other_kind, &[]), OnDemandCode::Loaded);
    assert!(matches!(read, Err(EditReadError::Invalid(error)) if error.field() == Some("kind")));
}

#[test]
fn lengths_that_do_not_fit_are_refused() {
    let block = column(&[CellSource::Number(1.0)], None).to_bytes();
    let change =
        r#"{"type":"cells","sheetId":"s1","first":"A1","rowCount":1,"columnCount":1,"block":0}"#;
    let whole = bytes(&with_change(change), &[block]);
    assert!(ConfirmedEdit::from_bytes(&whole, OnDemandCode::Loaded).is_ok());

    for end in 0..whole.len() {
        let read = ConfirmedEdit::from_bytes(&whole[..end], OnDemandCode::Loaded);
        assert!(read.is_err(), "{end}");
    }
    for more in [vec![0], vec![255; 4], vec![1, 0, 0, 0]] {
        let longer = [whole.clone(), more].concat();
        let read = ConfirmedEdit::from_bytes(&longer, OnDemandCode::Loaded);
        assert_eq!(read.unwrap_err(), EditReadError::Damaged);
    }
}

#[test]
fn an_edit_of_a_newer_version_is_told_from_a_broken_one() {
    let newer = r#"{"format":2,"changes":[{"type":"paint"}],"styles":[],"author":"x"}"#;
    let read = ConfirmedEdit::from_bytes(&bytes(newer, &[vec![1, 2, 3]]), OnDemandCode::Loaded);

    assert_eq!(read.unwrap_err(), EditReadError::NewerFormat(2));
}

/// The edit isn't broken: the same bytes are read once the code is there.
#[test]
fn an_edit_waits_for_the_code_of_its_objects() {
    let measure =
        r#"{"type":"measure","put":{"id":"m","name":"Total","tableId":"t","formula":"=1"}}"#;
    let note = r#"{"type":"note","sheetId":"s1","put":{"id":"n","cell":"A1","text":"a"}}"#;
    let edit = |object: &str| {
        let change = format!(r#"{{"type":"document","changes":[{object}]}}"#);
        bytes(&with_change(&change), &[])
    };

    let waiting = ConfirmedEdit::from_bytes(&edit(measure), OnDemandCode::NotLoaded);
    assert_eq!(waiting.unwrap_err(), EditReadError::CodeNotLoaded);
    assert!(ConfirmedEdit::from_bytes(&edit(measure), OnDemandCode::Loaded).is_ok());
    assert!(ConfirmedEdit::from_bytes(&edit(note), OnDemandCode::NotLoaded).is_ok());
}

#[test]
fn only_what_somebody_wrote_is_sent() {
    assert_eq!(
        write_one(column(&[CellSource::NotLoaded], None)),
        Err(ChangeRefusal::NotSendable(NotSendable::NotLoaded))
    );
    assert!(matches!(
        write_one(entered_as_array()),
        Err(ChangeRefusal::NotSendable(NotSendable::InvalidCell(_)))
    ));

    let calculated = formula("=A1:A3", |new| {
        new.held_spill = BlockSize::new(3, 1);
        new.saved = Some(CellSource::Number(1.0));
    });
    let plain = write_one(formula("=A1:A3", |_| ())).unwrap();
    assert_eq!(write_one(calculated).unwrap(), plain);
}
