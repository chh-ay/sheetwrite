//! Throwaway: a size is given back after a refusal. Does anything stay in the room?

use super::challenge::{again, differences, env, in_pages, seen, sheets, Rng};
use super::{apply, check, put};
use crate::store::CellStore;

const LOCK: &str = r#"{"id":"r9","areas":["H1:H3"],"label":"L","lockedWhen":"=$H1=\"\""}"#;
const REFUSED: &str = r#"{"action":"writeCells","target":"Data!H1","values":1}"#;

fn part(r: &mut Rng) -> String {
    let sheet = r.of(&["Data", "Data", "Other"]);
    let row = [13, 60, 76, 77, 90, 400, 3000][r.next(7)] + r.next(3);
    let column = ["A", "C", "G", "J", "Z"][r.next(5)];
    match r.next(12) {
        0 | 1 => format!(r#"{{"action":"writeCells","target":"{sheet}!{column}{row}","values":[[5,"far"],[true,7]]}}"#),
        2 => format!(r#"{{"action":"setCellStyle","target":"{sheet}!{column}{row}","style":{{"font":{{"bold":true}}}}}}"#),
        3 => format!(r#"{{"action":"writeCells","target":"{sheet}!{column}{row}","values":[[{{"formula":"=SUM(A:A)+A2"}}]]}}"#),
        4 => format!(r#"{{"action":"writeCells","target":"{sheet}!{column}9","values":[[{{"formula":"=SEQUENCE({row},3)"}}]]}}"#),
        5 => format!(r#"{{"action":"writeCells","target":"{sheet}!B3","values":[[{{"formula":"=SEQUENCE(1,{row})"}}]]}}"#),
        6 => format!(r#"{{"action":"insertCells","target":"{sheet}!{row}:{row}"}}"#),
        7 => format!(r#"{{"action":"insertCells","target":"{sheet}!A2:A{row}","shift":"down"}}"#),
        8 => format!(r#"{{"action":"moveCells","source":"{sheet}!A1:C9","startCell":"{sheet}!{column}{row}"}}"#),
        9 => format!(r#"{{"action":"deleteCells","target":"{sheet}!5:{row}"}}"#),
        10 => format!(r#"{{"action":"deleteCells","target":"{sheet}!A:A"}}"#),
        _ => format!(r#"{{"action":"writeCells","target":"{sheet}!A4","values":[[{{"formula":"=A1:A{row}*1"}}]]}}"#),
    }
}

fn first_content(store: &mut CellStore) {
    put(store, &[("protectedRange", LOCK)]);
    let text = r#"[{"action":"writeCells","target":"Data!A1","values":[[1,{"formula":"=SUM(A:A)"}],[2,{"formula":"=COUNTA(A:G)"}],[3,{"formula":"=SEQUENCE(4)"}]]},
        {"action":"writeCells","target":"Other!A1","values":[[{"formula":"=SUM(Data!A:C)"},{"formula":"=MAX(Data!1:500)"}],[4,5]]}]"#;
    let (result, _) = apply(store, text);
    assert_eq!(result.problems.as_slice().len(), 0, "{:?}", result.problems.as_slice());
}

#[test]
fn challenge_nothing_stays_after_a_refusal() {
    let count = env("CH_COUNT", 100) * 5;
    let (mut refused, mut wrong) = (0, 0);
    let mut told = |kind: &str, seed: usize, more: String| {
        wrong += 1;
        if wrong <= 6 {
            println!("== {kind}, seed {seed}\n{more}");
        }
    };
    for seed in 1..=count {
        let mut r = Rng((seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            r.next(2);
        }
        let mut tried = sheets(12, 9);
        let mut never = sheets(12, 9);
        for store in [&mut tried, &mut never] {
            if seed % 4 == 0 {
                in_pages(store);
            }
            first_content(store);
        }
        for round in 0..6 {
            let parts: Vec<_> = (0..1 + r.next(3)).map(|_| part(&mut r)).collect();
            let size = |s: &CellStore| {
                [0, 1].map(|sheet| {
                    let handle = crate::sheet_handle::SheetHandle::from_raw(sheet);
                    (s.row_count(sheet), s.col_count(sheet), s.sheets[handle].cells.is_paged())
                })
            };
            let (before, cells) = (size(&tried), seen(&tried));
            let list = format!("[{},{REFUSED}]", parts.join(","));
            if round % 2 == 0 {
                check(&mut tried, &format!("[{}]", parts.join(",")));
            }
            let is_made = apply(&mut tried, &list).1.is_some();
            if is_made {
                apply(&mut never, &list);
            } else {
                refused += 1;
                if size(&tried) != before {
                    told("size", seed, format!("{list}\n{before:?} {:?}", size(&tried)));
                }
                if seen(&tried) != cells {
                    told("cells", seed, format!("{list}\n{}", differences(&cells, &seen(&tried))));
                    break;
                }
            }
            // The next edit uses the room again.
            let next = format!("[{}]", part(&mut r));
            let made = [&mut tried, &mut never].map(|s| {
                let (result, made) = apply(s, &next);
                let back = made.map(|m| m.changes.undo);
                (format!("{:?} {:?}", result.status, result.problems), back)
            });
            if made[0].0 != made[1].0 || seen(&tried) != seen(&never) {
                told("the next edit", seed, format!("after {list}\nthen {next}\n{} {}\n{}", made[0].0, made[1].0, differences(&seen(&tried), &seen(&never))));
                break;
            }
            if r.next(2) == 0 {
                if let [(_, Some(a)), (_, Some(b))] = &made {
                    tried.make_undo(a).unwrap();
                    never.make_undo(b).unwrap();
                }
            }
            let kept = seen(&tried);
            if kept != seen(&never) {
                told("the undo", seed, differences(&kept, &seen(&never)));
                break;
            }
            again(&mut tried);
            again(&mut never);
            if kept != seen(&tried) {
                told("calculated again", seed, format!("after {list}\nthen {next}\n{}", differences(&kept, &seen(&tried))));
                break;
            }
        }
    }
    println!("## after a refusal: {count} stories, {refused} refused edits, {wrong} faults");
}
