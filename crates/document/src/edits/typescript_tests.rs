//! What TypeScript knows of an edit's call is what these records read and write.

use std::{env, fs};

use sheetwrite_base::{Area, CellPos};

use super::apply::{EditOptions, OnRefusedCell};
use super::apply_undo::UndoOptions;
use super::edit::{edits_with_blocks, options_from_json};
use super::received_block::blocks_from_bytes;
use super::result::{EditResult, EditStatus, NewPlace};
use crate::address::A1Reference;
use crate::cell_block::builder::{BlockParts, CellBlockBuilder};
use crate::cell_block::BlockSize;
use crate::ids::SheetId;
use crate::object::change::ObjectChanges;
use crate::open_result::{OpenResult, OpenStatus, OpenedSheet};
use crate::problem::{Problem, ProblemCode};
use crate::record::{from_json, write_list, Field, ObjectWriter, Record, TypeScript};
use crate::style::Style;
use crate::version::{Opening, Version};

const TYPES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../packages/sheetwrite/src/workbook/types.ts"
);
const SAMPLES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../packages/sheetwrite/test/edit-samples.ts"
);

fn list_field<T: Record>(name: &'static str, _items: &[T], types: &mut TypeScript) -> Field {
    Field {
        name,
        can_be_left_out: false,
        type_text: format!("readonly {}[]", T::typescript(types)),
    }
}

fn json_of_list<T: Record>(items: &[T]) -> String {
    let mut json = String::new();
    write_list(&mut json, items);
    json
}

/// `EditResult` always writes its lists, which no macro does. So its names stand here again,
/// and an answer with something in each list shows that they are right.
fn declare_result(types: &mut TypeScript) {
    let cells = A1Reference::new(Some("Data"), Area::new(CellPos::A1, CellPos::A1));
    let answer = EditResult {
        status: EditStatus::Changed,
        version: Version::first(Opening::new(7)),
        written_cells: vec![cells.clone()],
        moved_cells: vec![NewPlace {
            source: cells.clone(),
            target: cells,
        }],
        changed_objects: ObjectChanges::default(),
        changed_settings: vec![SheetId::new("data").unwrap()],
        moves: Vec::new(),
        tabs_before: None,
        problems: vec![Problem::new(ProblemCode::NoChange, "Nothing changed.")],
    };

    types.interface("EditResult", |own| {
        let fields = vec![
            Field::of::<EditStatus>("status", own),
            Field::of::<Version>("version", own),
            list_field("writtenCells", &answer.written_cells, own),
            list_field("movedCells", &answer.moved_cells, own),
            list_field("changedSettings", &answer.changed_settings, own),
            list_field("problems", &answer.problems, own),
        ];

        let values = [
            r#""changed""#.to_owned(),
            r#""0000000000000007-0""#.to_owned(),
            json_of_list(&answer.written_cells),
            json_of_list(&answer.moved_cells),
            json_of_list(&answer.changed_settings),
            json_of_list(&answer.problems),
        ];
        let mut json = String::new();
        let mut object = ObjectWriter::open(&mut json);
        for (field, value) in fields.iter().zip(&values) {
            object.json(field.name, value);
        }
        object.close();
        assert_eq!(json, answer.to_json(None));
        fields
    });
}

/// As [`declare_result`], for the answer of each step of an opening.
fn declare_open_result(types: &mut TypeScript) {
    let sheets: Vec<OpenedSheet> =
        vec![
            from_json(r#"{"sheetId":"s1","name":"Data","sheet":0,"usedRows":2,"usedColumns":1}"#)
                .unwrap(),
        ];
    let answer = OpenResult {
        status: OpenStatus::Opened,
        version: Some(Version::first(Opening::new(7))),
        saved_results_hold: true,
        sheets,
        problems: vec![Problem::new(ProblemCode::NoChange, "Nothing changed.")],
    };

    types.interface("OpenResult", |own| {
        let fields = vec![
            Field::of::<OpenStatus>("status", own),
            Field::of::<Option<Version>>("version", own),
            Field {
                can_be_left_out: false,
                ..Field::of::<bool>("savedResultsHold", own)
            },
            list_field("sheets", &answer.sheets, own),
            list_field("problems", &answer.problems, own),
        ];
        let values = [
            r#""opened""#.to_owned(),
            r#""0000000000000007-0""#.to_owned(),
            "true".to_owned(),
            json_of_list(&answer.sheets),
            json_of_list(&answer.problems),
        ];
        let mut json = String::new();
        let mut object = ObjectWriter::open(&mut json);
        for (field, value) in fields.iter().zip(&values) {
            object.json(field.name, value);
        }
        object.close();
        assert_eq!(json, answer.to_json());
        fields
    });
}

#[test]
fn typescript_has_the_types_of_the_records() {
    let mut types = TypeScript::default();
    EditOptions::typescript(&mut types);
    UndoOptions::typescript(&mut types);
    Style::typescript(&mut types);
    declare_result(&mut types);
    declare_open_result(&mut types);
    let text = format!(
        "// Written by a test of crates/document from its records.\n\n{}",
        types.into_text()
    );

    if env::var_os("WRITE_TYPESCRIPT").is_some() {
        fs::write(TYPES, &text).unwrap();
    }
    assert!(
        fs::read_to_string(TYPES).unwrap() == text,
        "the records have changed: WRITE_TYPESCRIPT=1 cargo test --manifest-path \
         crates/document/Cargo.toml typescript_has"
    );
}

#[test]
fn options_that_are_left_out_have_their_usual_values() {
    let read = |text: &str| options_from_json::<EditOptions>(text).unwrap();
    assert_eq!(read("{}"), EditOptions::default());

    let skips = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };
    assert_eq!(read(r#"{"onRefusedCell":"skip"}"#), skips);
    assert_eq!(
        options_from_json::<UndoOptions>("{}").unwrap(),
        UndoOptions::default()
    );
}

/// The type `Edit` of TypeScript is written by hand. These samples are checked against it there.
#[test]
fn the_sample_edits_of_typescript_can_be_read() {
    let file = fs::read_to_string(SAMPLES).unwrap();
    let (_, list) = file.split_once("= ").unwrap();
    let (samples, _) = list.split_once(" satisfies").unwrap();

    let block = CellBlockBuilder::new(BlockSize::ONE_CELL, BlockParts::Content).unwrap();
    let blocks = blocks_from_bytes([block.finish().to_bytes()]).unwrap();
    let edits = edits_with_blocks(samples, blocks).unwrap();

    assert!(!edits.is_empty());
}
