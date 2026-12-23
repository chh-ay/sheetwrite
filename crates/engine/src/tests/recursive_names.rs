//! Names whose LAMBDA calls itself, directly or through other names.

use crate::store::CellStore;
use crate::tests::support::shown;

struct Case {
    what: &'static str,
    names: &'static [(&'static str, &'static str)],
    formula: &'static str,
    shows: &'static str,
}

const SUM_DOWN: (&str, &str) = (
    "Down",
    "=LAMBDA(n,IF(n=0,0,OFFSET(Data!$A$1,n-1,0)+Down(n-1)))",
);
const FACTORIAL: (&str, &str) = ("Down", "=LAMBDA(n,IF(n<2,1,n*Down(n-1)))");

/// A1:A4 of Data hold 1 to 4, and C1 spills 1 to 3.
const CASES: [Case; 13] = [
    Case {
        what: "OFFSET in the body",
        names: &[SUM_DOWN],
        formula: "=Down(4)",
        shows: "10",
    },
    Case {
        what: "INDIRECT in the body",
        names: &[(
            "Down",
            "=LAMBDA(n,IF(n=0,0,INDIRECT(\"Data!A\"&n)+Down(n-1)))",
        )],
        formula: "=Down(4)",
        shows: "10",
    },
    Case {
        what: "OFFSET in the argument",
        names: &[FACTORIAL],
        formula: "=Down(OFFSET(Data!$A$1,3,0))",
        shows: "24",
    },
    Case {
        what: "OFFSET beside the call",
        names: &[FACTORIAL],
        formula: "=Down(4)+OFFSET(Data!$A$1,0,0)",
        shows: "25",
    },
    Case {
        what: "two names in turn",
        names: &[
            (
                "Here",
                "=LAMBDA(n,IF(n=0,OFFSET(Data!$A$1,0,0),There(n-1)))",
            ),
            ("There", "=LAMBDA(n,IF(n=0,0,Here(n-1)))"),
        ],
        formula: "=Here(6)",
        shows: "1",
    },
    Case {
        what: "through a plain name",
        names: &[("Total", "=Down(4)+1"), SUM_DOWN],
        formula: "=Total",
        shows: "11",
    },
    Case {
        what: "a range name in the body",
        names: &[
            ("List", "=OFFSET(Data!$A$1,0,0,4,1)"),
            ("Down", "=LAMBDA(n,IF(n=0,0,INDEX(List,n)+Down(n-1)))"),
        ],
        formula: "=Down(4)",
        shows: "10",
    },
    Case {
        what: "a returned range",
        names: &[(
            "Reach",
            "=LAMBDA(n,IF(n=4,OFFSET(Data!$A$1,0,0,n,1),Reach(n+1)))",
        )],
        formula: "=SUM(Reach(1))",
        shows: "10",
    },
    Case {
        what: "in MAP",
        names: &[SUM_DOWN],
        formula: "=SUM(MAP({1,2,3},LAMBDA(k,Down(k))))",
        shows: "10",
    },
    Case {
        what: "in the text of INDIRECT",
        names: &[FACTORIAL],
        formula: "=SUM(INDIRECT(\"Data!A\"&Down(2)))",
        shows: "2",
    },
    Case {
        what: "two calls of itself",
        names: &[(
            "Fib",
            "=LAMBDA(n,IF(n<3,1,Fib(n-1)+Fib(n-2)+0*OFFSET(Data!$A$1,0,0)))",
        )],
        formula: "=Fib(10)",
        shows: "55",
    },
    Case {
        what: "100 deep",
        names: &[("Down", "=LAMBDA(n,IF(n=0,0,1+Down(n-1)))")],
        formula: "=Down(100)+OFFSET(Data!$A$1,0,0)",
        shows: "101",
    },
    Case {
        what: "a spill by its name",
        names: &[
            ("Spill", "=Data!$C$1#"),
            ("Down", "=LAMBDA(n,IF(n=0,0,SUM(Spill)+Down(n-1)))"),
        ],
        formula: "=Down(2)+OFFSET(Data!$A$1,0,0)",
        shows: "13",
    },
];

/// A LAMBDA that calls its own name is no loop, also where OFFSET or INDIRECT
/// makes the engine write the names of the formula out first.
#[test]
fn a_recursive_name_ends_beside_offset_and_indirect() {
    for case in CASES {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 12);
        store.set_sheet_name(sheet, "s0", "Data");
        for (row, value) in [1.0, 2.0, 3.0, 4.0].into_iter().enumerate() {
            store.set_number(sheet, row, 0, value, 0);
        }
        store.set_formula(sheet, 0, 2, "=SEQUENCE(3)", 0);

        for (name, source) in case.names {
            assert!(store.set_named_formula(name, -1, source), "{name}");
        }
        store.set_formula(sheet, 5, 3, case.formula, 0);
        store.commit_sources();
        assert_eq!(shown(&store, sheet, 5, 3), case.shows, "{}", case.what);
    }
}
