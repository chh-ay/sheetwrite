//! Binding only the names a change reaches leaves every name as binding all of
//! them does.

use super::{DefinedName, NameTable};
use crate::calc::NameId;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::tests::support::shown;

const NAMES: usize = 8;
const SHEETS: u32 = 3;

/// A small generator, so a failing seed can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let limit_wide = u64::try_from(limit).expect("a small limit");
        usize::try_from(self.0 % limit_wide).expect("below the limit")
    }

    /// A name in any case, defined or not.
    fn name(&mut self) -> String {
        let name = format!("Rate_{}", self.below(NAMES));
        match self.below(3) {
            0 => name.to_uppercase(),
            1 => name.to_lowercase(),
            _ => name,
        }
    }

    fn formula(&mut self) -> String {
        let (first, second) = (self.name(), self.name());
        match self.below(12) {
            0 => format!("={first}+{second}"),
            1 => format!("={first}"),
            2 => format!("=LAMBDA(x,x+{first})"),
            3 => format!("={first}(2)+1"),
            4 => format!("=LET({first},3,{first}+{second})"),
            5 => format!("=Sheet{}!{first}*2", self.below(4)),
            6 => format!("=SEQUENCE(2)+{first}"),
            7 => format!("=SUM({first},Sheet1!$A$1:$A$3)"),
            8 => "=Sheet1!A1+1".to_owned(),
            9 => format!("=RAND()*0+{first}"),
            10 => format!("=IF({first}>1,{second},4)"),
            _ => format!("={}", self.below(9)),
        }
    }

    /// The workbook, or one of its sheets.
    fn scope(&mut self) -> i32 {
        match self.below(6) {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => -1,
        }
    }
}

/// Whether the formula of `id` uses `id`, directly or through other names.
fn in_loop(table: &NameTable, id: NameId) -> bool {
    let links = table.entry(id).and_then(|entry| entry.links.as_ref());
    let users: Vec<_> = links.map_or_else(Vec::new, |own| own.users.iter().copied().collect());
    table.reached_from(&users).contains(&id)
}

/// What binding works out for every name, as each sheet reads it. A formula
/// that reads a loop goes without its size, which depends on where the count
/// begins.
fn bound(table: &NameTable) -> Vec<String> {
    let ids = table.entries_with_ids().map(|(id, _)| id);
    let loops: Vec<_> = ids.filter(|&id| in_loop(table, id)).collect();
    let reads_loop = table.reached_from(&loops);

    table
        .entries_with_ids()
        .flat_map(|(id, entry)| {
            let has_size = !reads_loop.contains(&id);
            entry.definitions.iter().map(move |(scope, definition)| {
                let DefinedName::Formula(formula) = definition else {
                    return format!("{} {scope:?} range", entry.spelling);
                };
                let facts: Vec<_> = (0..SHEETS)
                    .map(|sheet| formula.facts_on(SheetHandle::from_raw(sheet)))
                    .collect();
                format!(
                    "{} {scope:?} {:?} {facts:?} {:?} {} {} {} {:?} {}",
                    entry.spelling,
                    formula.expression,
                    has_size.then_some(formula.nodes),
                    formula.levels,
                    formula.follows_names,
                    formula.plain,
                    formula.reach,
                    formula.sheet_shapes(),
                )
            })
        })
        .collect()
}

fn workbook() -> CellStore {
    let mut store = CellStore::new();
    for index in 0..SHEETS {
        let sheet = store.add_sheet(30, 4);
        store.set_sheet_name(sheet, &format!("s{index}"), &format!("Sheet{index}"));
        store.set_number(sheet, 0, 0, 5.0, 0);
        for name in 0..NAMES {
            store.set_formula(sheet, 5 + name, 1, &format!("=Rate_{name}"), 0);
            store.set_formula(sheet, 5 + name, 2, &format!("=SUM(rate_{name})+1"), 0);
        }
        store.set_formula(sheet, 20, 1, "=RATE_1(3)", 0);
        store.set_formula(sheet, 21, 1, "=INDIRECT(\"Rate_2\")", 0);
    }
    store.commit_sources();
    store
}

fn cells(store: &CellStore) -> Vec<String> {
    (0..SHEETS)
        .filter(|&sheet| store.is_live(SheetHandle::from_raw(sheet)))
        .flat_map(|sheet| {
            (5..22).flat_map(move |row| (1..3).map(move |column| (sheet, row, column)))
        })
        .map(|(sheet, row, column)| shown(store, sheet, row, column))
        .collect()
}

fn differences(before: Vec<String>, after: Vec<String>) -> Vec<String> {
    assert_eq!(before.len(), after.len());
    let pairs = before.into_iter().zip(after).enumerate();
    pairs
        .filter(|(_, (one, other))| one != other)
        .map(|(index, (one, other))| format!("{index}: {one} became {other}"))
        .collect()
}

#[test]
fn a_change_binds_every_name_it_reaches() {
    for seed in 1..=400_u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut store = workbook();
        let mut steps = Vec::new();
        for _ in 0..25 {
            let (name, scope) = (random.name(), random.scope());
            match random.below(20) {
                0..=2 => {
                    steps.push(format!("remove {name} {scope}"));
                    store.remove_named_range(&name, scope);
                }
                3 | 4 => {
                    let last = random.below(3);
                    steps.push(format!("{name} {scope} = Sheet1!A1:A{}", last + 1));
                    store.set_named_range(&name, scope, 1, 0, 0, last, 0);
                }
                5 => {
                    steps.push("remove row 3, insert column A".to_owned());
                    let _ = store.remove_rows(1, 2, 1);
                    let _ = store.insert_cols(1, 0, 1);
                }
                6 if seed % 5 == 0 => {
                    steps.push("remove sheet 2".to_owned());
                    store.remove_sheet(2);
                }
                7 => {
                    // Formulas also use Sheet3, which isn't there at first.
                    let name = format!("Sheet{}", [0, 3, 7][random.below(3)]);
                    steps.push(format!("rename sheet 0 to {name}"));
                    store.rename_sheet(0, "s0", &name);
                }
                8 if seed % 3 == 0 => {
                    steps.push("add Sheet3".to_owned());
                    let sheet = store.add_sheet(5, 5);
                    store.set_sheet_name(sheet, &format!("s{sheet}"), "Sheet3");
                }
                _ => {
                    let formula = random.formula();
                    steps.push(format!("{name} {scope} {formula}"));
                    store.set_named_formula(&name, scope, &formula);
                }
            }

            let (names, values) = (bound(&store.bindings.names), cells(&store));
            store.bind_all_names();
            let differ = differences(names, bound(&store.bindings.names));
            assert!(differ.is_empty(), "seed {seed}: {steps:#?} {differ:#?}");

            // Every formula bound and calculated again gives what the cells show.
            let every: Vec<_> = store
                .bindings
                .names
                .entries_with_ids()
                .map(|(id, _)| id)
                .collect();
            store.rebind_name_users(&every);
            store.recompute_all_sheets();
            let differ = differences(values, cells(&store));
            assert!(differ.is_empty(), "seed {seed}: {steps:#?} {differ:#?}");
        }
    }
}
