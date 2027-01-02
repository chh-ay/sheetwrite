//! Throwaway: a name for an IF with an empty argument, and for an INDEX with a 0 in a cell beside a
//! longer array. Each with a name, by the long way, and written out.

use crate::store::CellStore;

fn store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(60, 40);
    for row in 0..9 {
        for column in 0..3 {
            store.set_number(sheet, row, column, (row * 10 + column) as f64 + 1.0, 0);
        }
    }
    // E1 is 2, E2 is 0, E3 is empty.
    store.set_number(sheet, 0, 4, 2.0, 0);
    store.set_number(sheet, 1, 4, 0.0, 0);
    (store, sheet)
}

fn shown(text: &str) -> String {
    let (mut store, sheet) = store();
    store.set_formula(sheet, 20, 10, text, 0);
    store.commit_sources();
    let (mut rows, mut columns) = (0, 0);
    for row in 20..60 {
        for column in 10..40 {
            if store.get_cell(sheet, row, column).kind() != 0 {
                rows = rows.max(row - 19);
                columns = columns.max(column - 9);
            }
        }
    }
    let cell = store.get_cell(sheet, 20, 10);
    let value = cell.string().map_or_else(|| cell.num().to_string(), |one| format!("\"{one}\""));
    if rows * columns > 1 { format!("{}:{value} {rows}x{columns}", cell.kind()) } else { format!("{}:{value}", cell.kind()) }
}

#[test]
fn challenge_empty_arguments() {
    let mut differ = 0;
    for given in ["IF(E1:E1=5,1,)", "IF(E1:E1=5,A1,)", "IF(E1:E1=5,A1:A1,)", "IF(E1:E1=5,IFS(E3:E3,A4:A4,TRUE,A2:A2),)", "IF(E1:E1=5,A1:A3,)", "IF({FALSE},1,)", "IF(E1:E1=2,,A1)", "IF(E1:E1=2,,A1:A1)", "IF(E1=2,,A1:A1)", "IFS(E1:E1=2,,TRUE,A1)", "CHOOSE(E1:E1,A1,,3)", "SWITCH(E1:E1,2,,A1)", "IF(E1:E1=5,\"\",)", "IF(E1:E1=2,Z1,1)", "IF(E1:E1=2,Z1:Z1,1)", "IF(FALSE,1,)", "IF(TRUE,,1)", "IF(TRUE,)", "IFS(TRUE,)", "CHOOSE(1,,2)", "SWITCH(1,1,,2)", "IF(E1=5,A1,)", "IF(E1=5,A1:A3,)", "IF(E1=5,IFS(E3,A4,TRUE,A2),)", "IFERROR(,1)", "IF(FALSE,1)", "XLOOKUP(99,A1:A3,B1:B3,)"] {
        for used in [
            "@", "@&\"\"", "TEXTJOIN(\"|\",FALSE,@)", "TEXTJOIN(\"|\",FALSE,@,1)", "CONCAT(@)", "LEN(@)", "ISBLANK(@)", "TYPE(@)", "COUNTA(@)", "COUNT(@)", "AVERAGE(5,@)", "@=\"\"", "@=0", "ISNUMBER(@)", "TEXTJOIN(\"|\",FALSE,IFERROR(@,\"E\"))",
            "TEXTJOIN(\"|\",FALSE,IFERROR(IF(ISERROR(@),FILTER(A1:A9,A1:A9>4,0),@),\"E\"))", "IF(ISERROR(@),1,@)&\"\"", "TEXTJOIN(\"|\",FALSE,IF(ISERROR(@),A1:A3,@))", "TEXTJOIN(\"|\",FALSE,IF(ISERROR(@),1,@))", "SUM(@,1)", "TEXTJOIN(\"|\",FALSE,VSTACK(@,1))", "ROWS(@)", "N(@)", "T(@)", "COUNTBLANK(@)", "TEXTJOIN(\"|\",FALSE,IF({1,1},@,2))",
        ] {
            let name = shown(&format!("=LET(x,{given},{})", used.replace('@', "x")));
            let long = shown(&format!("=LET(r,A1:A3,x,{given},{})", used.replace('@', "x")));
            let written = shown(&format!("={}", used.replace('@', given)));
            let is_equal = name == written && long == written;
            differ += u32::from(!is_equal);
            println!("%% {} {given} | {used} | name {name} | long {long} | written {written}", if is_equal { "same" } else { "DIFFERS" });
        }
    }
    println!("## empty arguments: {differ} differ");
}

/// The shortest forms in which an empty cell behind a name becomes 0. Z1 and B20 are empty.
#[test]
fn challenge_shortest_empty() {
    for given in ["IF(E1=2,Z1,1)", "IF(E1=2,,1)", "IF(E1=2,Z1,A1:A3)", "XLOOKUP(2,E1:E1,Z1:Z1)", "CHOOSE(1,Z1,2)", "INDEX(Z1:Z3,1)", "OFFSET(Z1,0,0)", "Z1"] {
        for used in [
            "IFERROR(@,\"E\")&\"\"", "IFERROR(IF(FALSE,SEQUENCE(3),@),\"E\")&\"\"", "IF(FALSE,SEQUENCE(3),@)&\"\"", "IF(FALSE,FILTER(A1:A9,A1:A9>4),@)&\"\"", "IF(ISERROR(@),FILTER(A1:A9,A1:A9>4),@)&\"\"", "IF(ISERROR(@),FILTER(A1:A9,A1:A9>4),@)=\"\"",
            "LEN(IF(ISERROR(@),FILTER(A1:A9,A1:A9>4),@))", "LEN(IFERROR(IF(ISERROR(@),FILTER(A1:A9,A1:A9>4),@),\"E\"))", "LEN(IFERROR(IF(ISERROR(@),UNIQUE(A1:A3),@),\"E\"))", "LEN(IFERROR(IF(ISERROR(@),A1:A3,@),\"E\"))", "TEXTJOIN(\"|\",FALSE,IFERROR(IF(FALSE,FILTER(A1:A9,A1:A9>4),@),\"E\"))",
            "TEXTJOIN(\"|\",FALSE,IFNA(IF(FALSE,FILTER(A1:A9,A1:A9>4),@),\"E\"))", "IF(@=\"\",\"empty\",@)", "IF(IFERROR(IF(FALSE,SEQUENCE(3),@),\"E\")=\"\",\"empty\",\"full\")", "AVERAGE(IFERROR(IF(FALSE,SEQUENCE(3),@),1),4)", "COUNT(IFERROR(IF(FALSE,SEQUENCE(3),@),1))", "SWITCH(1,1,@,SEQUENCE(3))&\"\"", "CHOOSE(2,SEQUENCE(3),@)&\"\"",
        ] {
            let plain = shown(&format!("=LET(x,{given},{})", used.replace('@', "x")));
            let beside = shown(&format!("=LET(data,A1:A9,x,{given},{})", used.replace('@', "x")));
            let written = shown(&format!("={}", used.replace('@', given)));
            if plain != written || beside != written {
                println!("%% SHORT {given} | {used} | name {plain} | beside a range name {beside} | written {written}");
            }
        }
    }
    println!("## shortest empty: done");
}

#[test]
fn challenge_longer_branch() {
    for index in ["INDEX(A1:C9,E1,E2)", "INDEX(A1:C9,E1,E3)", "INDEX(A1:C9,2,0)", "A2:C2", "{1,2,3}"] {
        for body in ["IF(ISERROR(@),A1:A9,@)", "IF(ISERROR(@),SORTBY(A1:A9,B1:B9),@)", "IF(ISERROR(@),SEQUENCE(9),@)", "A1:E1-IF(ISERROR(@),SORTBY(A1:A9,B1:B9),@)", "ROWS(IF(ISERROR(@),SORTBY(A1:A9,B1:B9),@))", "SUM(IF(ISERROR(@),SORTBY(A1:A9,B1:B9),@))"] {
            let name = shown(&format!("=LET(x,{index},{})", body.replace('@', "x")));
            let written = shown(&format!("={}", body.replace('@', index)));
            let two = shown(&format!("=LET(x,{index},y,SORTBY(A1:A9,B1:B9),{})", body.replace("SORTBY(A1:A9,B1:B9)", "y").replace('@', "x")));
            println!("%% longer {index} | {body} | name {name} | two names {two} | written {written}");
        }
    }
}
