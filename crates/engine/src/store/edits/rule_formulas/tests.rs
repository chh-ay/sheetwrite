use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;
use sheetwrite_base::value::CellError;
use sheetwrite_document::cells::Formula;
use sheetwrite_document::cells::FormulaReference;
use sheetwrite_document::cells::FormulaReferences;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::LockState;

use crate::sheet::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::{translate_formula, KIND_BOOL, KIND_EMPTY, KIND_FORMULA};

fn store() -> CellStore {
    let mut store = CellStore::new();
    let data = store.add_sheet(12, 12);
    let other = store.add_sheet(12, 12);
    store.set_sheet_name(data, "s1", "Data");
    store.set_sheet_name(other, "s2", "Q1 Sales");
    store
}

fn formula(text: &str) -> Formula {
    Formula::new(text).unwrap()
}

fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    let at = |(row, column)| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    Area::new(at(first), at(last))
}

/// Every reference one row further down.
fn a_row_down(mut reference: FormulaReference) -> Option<FormulaReference> {
    reference.rows.first.line += 1;
    reference.rows.last.line += 1;
    Some(reference)
}

#[test]
fn references_are_replaced_and_the_rest_keeps_its_text() {
    let store = store();

    for (text, expected) in [
        ("=$H2 = \"Done\"", "=$H3 = \"Done\""),
        ("=and( A1>1,B$2:$C4=0)", "=and( A2>1,B$3:$C5=0)"),
        ("='Q1 Sales'!A1+Data!$B$2", "='Q1 Sales'!A2+Data!$B$3"),
        ("=\"A1\"&A1", "=\"A1\"&A2"),
        ("=[Book.xlsx]Data!A1+Gone!A1", "=[Book.xlsx]Data!A1+Gone!A1"),
        ("=A1+(", "=A2+("),
    ] {
        assert_eq!(
            store
                .object_formulas()
                .with_references(text, &mut a_row_down),
            expected
        );
        assert_eq!(
            store.object_formulas().with_references(text, &mut Some),
            text
        );
    }

    let gone = store
        .object_formulas()
        .with_references("=A1+Data!B2:C3", &mut |_| None);
    assert_eq!(gone, "=#REF!+#REF!");
    let elsewhere = store
        .object_formulas()
        .with_references("=$A1", &mut |reference| {
            Some(FormulaReference {
                sheet_id: SheetId::new("s2"),
                ..reference
            })
        });
    assert_eq!(elsewhere, "='Q1 Sales'!$A1");
}

#[test]
fn references_come_in_the_order_of_the_text() {
    let mut seen = Vec::new();
    store().object_formulas().with_references(
        "=IF($B2>Data!C$3,A1:D4,'Q1 Sales'!E5,C:C)",
        &mut |reference| {
            seen.push((
                reference.sheet_id.as_ref().map(|id| id.as_str().to_owned()),
                reference.rows.first.line,
                reference.rows.first.is_relative,
                reference.columns.last.line,
                reference.columns.last.is_relative,
            ));
            Some(reference)
        },
    );

    let id = |text: &str| Some(text.to_owned());
    assert_eq!(
        seen,
        [
            (None, 1, true, 1, false),
            (id("s1"), 2, false, 2, true),
            (None, 0, true, 3, true),
            (id("s2"), 4, true, 4, true),
            // All rows are the same ones from every cell.
            (None, 0, false, 2, true),
        ]
    );
}

#[test]
fn only_a_formula_that_names_all_it_reads_may_lock_single_rows() {
    let mut store = store();
    assert!(store.set_named_range("Limit", -1, 0, 1, 1, 1, 1));

    for text in [
        "=$H2=\"Done\"",
        "=OR($H2={\"Done\",\"Closed\"})",
        "=AND($H2>0,NOT(ISBLANK($G2)))",
        "=COUNTIF($A$1:$A$9,$H2)>1",
        "=$H2<TODAY()",
        "=-$H2%+1-2+3",
    ] {
        assert!(store.names_all_it_reads(&formula(text)), "{text}");
    }
    for text in [
        "=[@Status]=\"Done\"",
        "=Limit>1",
        "=INDIRECT(\"H2\")=1",
        "=OFFSET($H2,1,0)=1",
        "=INDEX($H:$H,ROW())=1",
        "=ROW()=2",
        "=COLUMN()=2",
        "=CELL(\"contents\")=1",
        "=RAND()>0.5",
        // One cell of the range, by the row of the formula.
        "=$H$2:$H$9=\"Done\"",
        "=IF($H$2:$H$9,1,0)",
        "=@$H$2:$H$9=1",
        // Adds up nine cells and names one.
        "=SUMIF($A$1:$A$9,1,$B$1)>0",
        "=Data:'Q1 Sales'!A1=1",
        "=[Book.xlsx]Data!A1=1",
        "=Gone!A1=1",
        "=LET(x,$H2,x=1)",
        "=MYFUNCTION($H2)",
        "=$H2=(",
    ] {
        assert!(!store.names_all_it_reads(&formula(text)), "{text}");
    }
}

/// The state that a cell with the same formula shows.
fn state_of_cell(store: &CellStore, at: (usize, usize)) -> LockState {
    let cell = store.get_cell(0, at.0, at.1);
    match cell.kind() {
        KIND_EMPTY => LockState::Open,
        KIND_BOOL | KIND_FORMULA if cell.num() == 0.0 => LockState::Open,
        KIND_BOOL | KIND_FORMULA => LockState::Locked,
        _ => match cell.string().as_deref() {
            Some("#N/A") => LockState::Error(CellError::Na),
            Some("#DIV/0!") => LockState::Error(CellError::DivZero),
            Some("#REF!") => LockState::Error(CellError::Ref),
            Some("#VALUE!") => LockState::Error(CellError::Value),
            _ => LockState::Text,
        },
    }
}

/// Excel fills a formula like this from the first cell of the range to the others.
#[test]
fn a_lock_says_what_its_formula_shows_in_each_cell() {
    let mut store = store();
    for (row, status) in ["Done", "", "open", "DONE"].into_iter().enumerate() {
        store.set_string(0, row + 2, 7, status, 0);
        store.set_number(0, row + 2, 6, f64::from(u32::try_from(row).unwrap()), 0);
    }
    store.set_formula(0, 6, 7, "=NA()", 0);
    store.set_number(1, 0, 0, 1.0, 0);
    store.recompute(0);

    let asked = area((1, 1), (8, 3));
    let mut seen = Vec::new();
    for lock in [
        "=$H4=\"Done\"",
        "=$G4",
        "=1/$G4",
        "=$H4",
        "=B$3",
        "=G4>H4",
        "='Q1 Sales'!$A$1=1",
        "=AND($G4>0,$H4<>\"open\")",
        "=COUNTIF($G$3:$G$6,$G4)",
    ] {
        // Written for a cell inside the area, so that some are above it.
        let states = store.lock_states(SheetHandle::from_raw(0), &formula(lock), (3, 1), asked);
        let mut cells = Vec::new();
        for column in 1..=3_u32 {
            for row in 1..=8_u32 {
                let rows = i32::try_from(row).unwrap() - 3;
                let columns = i32::try_from(column).unwrap() - 1;
                let shown = translate_formula(lock, rows, columns);
                store.set_formula(0, 10, 10, &shown, 0);
                store.recompute(0);
                cells.push(state_of_cell(&store, (10, 10)));
            }
        }

        assert_eq!(states, cells, "{lock}");
        seen.extend(states);
    }

    for state in [
        LockState::Open,
        LockState::Locked,
        LockState::Text,
        LockState::Error(CellError::Na),
        LockState::Error(CellError::DivZero),
    ] {
        assert!(seen.contains(&state), "{state:?}");
    }
}

#[test]
fn a_lock_waits_for_cells_that_are_not_loaded() {
    let mut store = store();
    let paged = store.new_paged_sheet(12, 1_000, 0, 1 << 20, 0).unwrap();
    store.set_sheet_name(paged, "s3", "Orders");

    let states = |lock: &str| {
        let sheet = SheetHandle::from_raw(paged);
        store.lock_states(sheet, &formula(lock), (0, 0), area((0, 0), (1, 0)))
    };
    assert_eq!(states("=$H1=1"), [LockState::NotLoaded; 2]);
    // Also when the formula hides the error.
    assert_eq!(states("=IFERROR($H1=1,FALSE)"), [LockState::NotLoaded; 2]);
    assert_eq!(states("=1=2"), [LockState::Open; 2]);
    assert!(
        states("=$H1=(").is_empty(),
        "the plan locks what has no answer"
    );
}
