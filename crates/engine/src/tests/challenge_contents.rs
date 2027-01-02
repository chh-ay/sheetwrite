//! Throwaway: a name for a chosen cell must read like the cell itself, whatever the cell holds.
//! An array with one element must stay an array.

use crate::store::CellStore;

const CONTENTS: [&str; 8] = ["empty", "zero", "five", "nothing", "digits", "letter", "true", "error"];

/// A1:C9 hold numbers, E1 is 2, and Z1 holds `content`.
fn store(content: &str) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(60, 40);
    for row in 0..9 {
        for column in 0..3 {
            store.set_number(sheet, row, column, (row * 10 + column) as f64 + 1.0, 0);
        }
    }
    store.set_number(sheet, 0, 4, 2.0, 0);
    match content {
        "zero" => _ = store.set_number(sheet, 0, 25, 0.0, 0),
        "five" => _ = store.set_number(sheet, 0, 25, 5.0, 0),
        "nothing" => _ = store.set_string(sheet, 0, 25, "", 0),
        "digits" => _ = store.set_string(sheet, 0, 25, "7", 0),
        "letter" => _ = store.set_string(sheet, 0, 25, "a", 0),
        "true" => _ = store.set_bool(sheet, 0, 25, true, 0),
        "error" => _ = store.set_formula(sheet, 0, 25, "=NA()", 0),
        _ => {}
    }
    (store, sheet)
}

/// Every cell of the result, with its kind.
fn shown(content: &str, text: &str) -> String {
    let (mut store, sheet) = store(content);
    store.set_formula(sheet, 20, 10, text, 0);
    store.commit_sources();
    let mut all = String::new();
    for row in 20..34 {
        for column in 10..18 {
            let cell = store.get_cell(sheet, row, column);
            if cell.kind() != 0 || (row, column) == (20, 10) {
                let value = cell.string().map_or_else(|| cell.num().to_string(), |one| format!("\"{one}\""));
                all.push_str(&format!("{},{}={}:{value} ", row - 20, column - 10, cell.kind()));
            }
        }
    }
    all
}

const USES: [&str; 52] = [
    "@", "@&\"\"", "@+1", "@=\"\"", "@=0", "@={1,0}", "@&{\"x\",\"y\"}", "-@", "LEN(@)", "ISBLANK(@)", "ISTEXT(@)", "TYPE(@)", "COUNTA(@)", "COUNT(@)", "SUM(@)", "SUM(@,1)", "AVERAGE(5,@)", "MAX(@,-1)", "AND(@,TRUE)", "SUMPRODUCT(@,1)", "COUNTBLANK(@)", "N(@)", "T(@)", "ROWS(@)",
    "COUNTIF(@,5)", "SUMIF(@,5)", "MATCH(5,@,0)", "XLOOKUP(@,A1:A9,B1:B9,\"none\")", "XLOOKUP(5,@,@,\"none\")", "CHOOSEROWS(A1:B9,@)", "INDEX(A1:A9,@)", "TAKE(@,1)", "TRIMRANGE(@)", "VSTACK(@,1)", "HSTACK(1,@)", "UNIQUE(@)", "SORT(@)", "TOCOL(@)", "TOCOL(@,1)", "TEXTJOIN(\"|\",FALSE,@,1)", "TEXTJOIN(\"|\",TRUE,@,1)", "CONCAT(@,1)",
    "IFERROR(@,\"E\")&\"|\"", "IFERROR(IF(FALSE,FILTER(A1:A9,A1:A9>4),@),\"E\")&\"|\"", "IF(FALSE,SEQUENCE(3),@)&\"|\"", "IF({TRUE,FALSE},@,3)&\"|\"", "LEN(IF(ISERROR(@),UNIQUE(A1:A3),@))", "SUM(IF(FALSE,SEQUENCE(3),@),1)", "COUNT(IF(FALSE,SEQUENCE(3),@))", "AVERAGE(IFERROR(IF(FALSE,SEQUENCE(3),@),1),4)", "SWITCH(1,1,@,SEQUENCE(3))&\"|\"", "MAP(@,LAMBDA(one,one&\"|\"))",
];

fn compare(heading: &str, givens: &[&str], judge: Option<&str>) {
    let (mut all, mut differ, mut written_differs) = (0, 0, 0);
    for given in givens {
        for used in USES {
            for content in CONTENTS {
                let right = shown(content, &format!("={}", used.replace('@', judge.unwrap_or(given))));
                let written = shown(content, &format!("={}", used.replace('@', given)));
                let forms = [
                    ("name", format!("=LET(x,{given},{})", used.replace('@', "x"))),
                    ("beside", format!("=LET(data,A1:A9,x,{given},{})", used.replace('@', "x"))),
                    ("two names", format!("=LET(x,{given},y,x,{})", used.replace('@', "y"))),
                    ("lambda", format!("=LAMBDA(x,{})({given})", used.replace('@', "x"))),
                ];
                if written != right {
                    written_differs += 1;
                }
                for (form, text) in forms {
                    all += 1;
                    let got = shown(content, &text);
                    if got != right {
                        differ += 1;
                        println!("%% {heading} | {form} | {given} | {used} | {content} | got {got}| right {right}| written {written}");
                    }
                }
            }
        }
    }
    println!("## {heading}: {differ} of {all} differ; written out differs {written_differs} times");
}

#[test]
fn challenge_chosen_cell_reads_like_the_cell() {
    compare(
        "cell",
        &["IF(E1=2,Z1,A1:A3)", "IF(E1=2,Z1,1)", "CHOOSE(1,Z1,A1:A3)", "INDEX(Z1:Z3,1)", "OFFSET(Z1,0,0)", "XLOOKUP(2,E1:E1,Z1:Z1)", "INDIRECT(\"Z1\")", "IFS(E1=2,Z1,TRUE,A1:A3)", "SWITCH(E1,2,Z1,A1:A3)", "Z1:Z1"],
        Some("Z1"),
    );
}

#[test]
fn challenge_one_element_stays_an_array() {
    compare("array", &["FILTER(Z1:Z3,A1:A3=1)", "TAKE(Z1:Z3,1)", "SORT(Z1:Z1)", "VSTACK(Z1)", "{5}", "SEQUENCE(1)", "UNIQUE(Z1:Z1)"], None);
}
