//! Throwaway: does a name get its area back when the edit that cut it is undone?

use super::apply;
use super::challenge::sheets;

#[test]
fn challenge_names_come_back() {
    for (what, edit) in [
        ("part of Far's columns", r#"[{"action":"deleteCells","target":"Data!C:E"}]"#),
        ("Far's last column", r#"[{"action":"deleteCells","target":"Data!D:D"}]"#),
        ("Far's first column", r#"[{"action":"deleteCells","target":"Data!A:A"}]"#),
        ("a column inside Far", r#"[{"action":"deleteCells","target":"Data!B:B"}]"#),
        ("Far's first rows", r#"[{"action":"deleteCells","target":"Data!3:7"}]"#),
        ("Far's last rows", r#"[{"action":"deleteCells","target":"Data!80:90"}]"#),
        ("all of Far", r#"[{"action":"deleteCells","target":"Data!A:F"}]"#),
        ("a row above", r#"[{"action":"deleteCells","target":"Data!1:1"}]"#),
        ("rows put in", r#"[{"action":"insertCells","target":"Data!10:12"}]"#),
    ] {
        let mut store = sheets(120, 12);
        let is_set = store.set_named_range("Far", -1, 0, 4, 0, 85, 3) && store.set_named_range("Column", -1, 0, 0, 2, 1_048_575, 2);
        assert!(is_set);
        for (row, column, formula) in [(0, 0, "=ROW(Far)&\",\"&COLUMN(Far)&\" \"&ROWS(Far)&\"x\"&COLUMNS(Far)"), (1, 0, "=COLUMN(Column)&\" \"&ROWS(Column)&\"x\"&COLUMNS(Column)")] {
            store.set_formula(1, row, column, formula, 0);
        }
        store.commit_sources();
        let shown = |store: &crate::store::CellStore| [0, 1].map(|row| store.get_cell(1, row, 0).string().unwrap_or_default());
        let before = shown(&store);
        let (answer, made) = apply(&mut store, edit);
        store.recompute_all_sheets();
        let after = shown(&store);
        let Some(made) = made else {
            println!("## {what}: not made, {:?}", answer.status);
            continue;
        };
        store.make_undo(&made.changes.undo).unwrap();
        store.recompute_all_sheets();
        let undone = shown(&store);
        println!("## {} {what}: before {before:?} after {after:?} undone {undone:?}", if undone == before { "right" } else { "WRONG" });
    }
}
