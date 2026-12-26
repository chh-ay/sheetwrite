use super::write::{write_edit, NotWritable};
use super::{ConfirmedEdit, EditReadError};
use crate::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource};
use crate::cell_block::{BlockSize, CellOffset};
use crate::change::Change;
use crate::edits::allowed_change::AllowedChange;
use crate::ids::SheetId;
use crate::record::from_json;
use crate::style::StyleTable;

const BYTES_MAX: usize = 10_000;

fn read(text: &str) -> Result<ConfirmedEdit, EditReadError> {
    ConfirmedEdit::read(text, BYTES_MAX)
}

#[test]
fn an_edit_is_the_same_after_it_was_sent_and_made_elsewhere() {
    let changes = [
        r#"{"type":"shift","sheetId":"s1","insert":"5:6"}"#,
        r#"{"type":"shift","sheetId":"s1","remove":"C:C"}"#,
        r#"{"type":"shift","sheetId":"s1","move":{"from":"5:6","to":"9:10"}}"#,
        r#"{"type":"shift","sheetId":"s1","insert":"5:6","across":"B:C"}"#,
        r#"{"type":"shift","sheetId":"s1","remove":"B:B","across":"2:1048576"}"#,
        r#"{"type":"cut","sheetId":"s1","source":"A1:B2","first":"D5"}"#,
        r#"{"type":"cut","sheetId":"s1","source":"A1:B2","targetSheetId":"s2","first":"D5"}"#,
        r#"{"type":"sort","sheetId":"s1","rows":"2:4","columns":["A:C","E:E"],"order":[2,0,1]}"#,
        r#"{"type":"cells","sheetId":"s1","first":"A5","rowCount":3,"columns":[{"values":[1,"x",{"formula":"=Prices!B2*2"}],"styles":[[2,0],[1,1]]},{"values":[[3,null]],"styles":[[3,1]]}]}"#,
        r#"{"type":"cells","sheetId":"s1","first":"A1","rowCount":2,"columns":[{"styles":[[2,2]]}]}"#,
        r##"{"type":"scatteredCells","sheetId":"s1","places":["A1","C7","D9"],"values":[[2,true],{"error":"#N/A"}]}"##,
        r#"{"type":"followedFormulas","sheetId":"s1","places":["D1"],"values":[{"formula":"=A7"}]}"#,
        r#"{"type":"clearCells","sheetId":"s1","area":"A1:B3"}"#,
        r#"{"type":"styles","sheetId":"s1","area":"A1:B3","styles":[[2,0],[4,null]]}"#,
        r#"{"type":"document","changes":[{"type":"note","sheetId":"s1","remove":"n1"}]}"#,
    ]
    .join(",");
    let text = format!(
        r#"{{"format":1,"changes":[{changes}],"styles":[{{"font":{{"bold":true}}}},null,{{}}]}}"#
    );

    // Its numbers of styles are others than the places in the edit.
    let mut styles = StyleTable::default();
    styles.add(from_json(r#"{"font":{"italic":true}}"#).unwrap());
    let allowed = read(&text).unwrap().into_allowed(&mut styles);
    let made: Vec<Change> = allowed
        .into_iter()
        .map(AllowedChange::into_change)
        .collect();

    assert_eq!(write_edit(&made, &styles).unwrap(), text);
}

#[test]
fn a_refusal_names_the_place_in_the_edit() {
    let cells = |columns: &str| {
        format!(
            r#"{{"type":"cells","sheetId":"s1","first":"A1","rowCount":2,"columns":{columns}}}"#
        )
    };
    let cases = [
        (
            r#"{"type":"paint","sheetId":"s1"}"#.to_owned(),
            "changes[0]",
        ),
        (
            r#"{"type":"clearCells","sheetId":"s1","area":"A1","all":true}"#.to_owned(),
            "changes[0].all",
        ),
        (
            r#"{"type":"shift","sheetId":"s1","insert":"B2:C5"}"#.to_owned(),
            "changes[0].insert",
        ),
        (
            r#"{"type":"shift","sheetId":"s1","insert":"5:6","remove":"5:6"}"#.to_owned(),
            "changes[0]",
        ),
        (
            r#"{"type":"followedFormulas","sheetId":"s1","places":["A1"],"values":[7]}"#.to_owned(),
            "changes[0].values[0]",
        ),
        (cells(r#"[{"values":[1]}]"#), "changes[0].columns[0].values"),
        (
            cells(r#"[{"values":[1,[2,5]]}]"#),
            "changes[0].columns[0].values[1][1]",
        ),
        (
            cells(r#"[{"values":[[2,1]]},{"styles":[[2,0]]}]"#),
            "changes[0].columns[1]",
        ),
        (
            cells(r#"[{"styles":[[2,1]]}]"#),
            "changes[0].columns[0].styles[0][1]",
        ),
        // A short text that asks for 42 million cells.
        (
            format!(
                r#"{{"type":"cells","sheetId":"s1","first":"A1","rowCount":1048576,"columns":[{}]}}"#,
                vec![r#"{"values":[[1048576,1]]}"#; 40].join(",")
            ),
            "changes[0].columns",
        ),
    ];

    for (change, place) in cases {
        let text = format!(r#"{{"format":1,"changes":[{change}],"styles":[{{}}]}}"#);
        let Err(EditReadError::Invalid(error)) = read(&text) else {
            panic!("{change} was read");
        };
        assert_eq!(error.field(), Some(place), "{change}: {error:?}");
    }
}

#[test]
fn an_edit_of_a_newer_version_is_told_from_a_broken_one() {
    let newer = r#"{"format":2,"changes":[{"type":"paint"}],"styles":[],"author":"x"}"#;

    assert_eq!(read(newer).unwrap_err(), EditReadError::NewerFormat(2));
    assert_eq!(
        ConfirmedEdit::read(newer, 10).unwrap_err(),
        EditReadError::TooLong { bytes_max: 10 }
    );
}

#[test]
fn cells_that_were_never_loaded_are_not_sent_as_blank() {
    let size = BlockSize::new(1, 1).unwrap();
    let mut block = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    block
        .set_content(CellOffset { row: 0, column: 0 }, CellSource::NotLoaded)
        .unwrap();
    let change = Change::Cells {
        sheet: SheetId::new("s1").unwrap(),
        first: from_json(r#""A1""#).unwrap(),
        block: Box::new(block.finish()),
    };

    let written = write_edit(&[change], &StyleTable::default());
    assert_eq!(written.unwrap_err(), NotWritable::NotLoaded);
}
